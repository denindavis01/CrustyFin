//! Downloaded titles: they play and open without their server, and it hears of that later.

use super::play::caps;
use super::*;
use crate::downloads::tests::finished;
use crate::downloads::{Account, Download, EpisodeAfter, Extras, SavedSubtitle, Wanted};
use crate::models::{CopyState, SourceKey};
use crate::normalizer::normalize_jellyfin_item;
use crate::reporter::PlayMethod;
use crate::store::{Asked, Leaving, PlayRequest, TrackPick};

/// A folder with the database and the downloads, gone with the test.
struct Place(std::path::PathBuf);

impl Place {
    fn new(name: &str) -> Self {
        let name = format!("crustyfin-offline-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// The app as it starts.
    fn open(&self) -> (LibraryStore, Seen, Downloads) {
        let secrets = Arc::new(crate::secrets::PlainStore);
        let cache = Arc::new(CacheManager::with_secrets(&self.0, secrets).unwrap());
        let (store, events) = store_with(cache.clone());
        let free = Arc::new(|_: &std::path::Path| None);
        let downloads = Downloads::open(cache, self.0.join("downloads"), free).unwrap();
        store.set_downloads(downloads.clone());
        (store, events, downloads)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn keep(store: &LibraryStore, downloads: &Downloads, raw: &Value, after: Option<&str>) -> Download {
    let account = store.download_accounts().remove(0);
    keep_of(account, downloads, raw, after)
}

fn keep_of(account: Account, downloads: &Downloads, raw: &Value, after: Option<&str>) -> Download {
    let item = normalize_jellyfin_item(raw, "");
    let source = item.media_sources.as_ref().unwrap()[0].clone();
    let extras = Extras {
        subtitles: vec![SavedSubtitle {
            index: 0,
            file: "0.srt".into(),
        }],
        after: after.map(|id| EpisodeAfter {
            item_id: id.into(),
            season: Some(1),
            episode: Some(2),
        }),
        ..Extras::default()
    };
    let wanted = Wanted {
        account,
        copies: crate::federation::item_origins(&item),
        item,
        source,
    };
    finished(downloads, wanted, extras)
}

fn item(server: &str, id: &str) -> ItemRef {
    ItemRef {
        server_id: server.into(),
        user_id: "u-a".into(),
        item_id: id.into(),
        series_id: None,
        season_id: None,
    }
}

fn request(store: &LibraryStore, item: ItemRef) -> PlayRequest {
    PlayRequest {
        item,
        source: None,
        generation: store.generation(),
        from_start: false,
    }
}

fn goes_online(store: &LibraryStore) -> bool {
    store.members().iter().all(|m| m.health == Health::Online) && loaded(store)
}

#[tokio::test(flavor = "multi_thread")]
async fn downloads_open_and_play_without_a_server_and_it_hears_later() {
    let a = Fake::start("a", "", 0).await;
    let place = Place::new("away");
    let server = {
        let (store, mut events, downloads) = place.open();
        let server = sign_in(&store, &a, false).await;
        until_store(&store, &mut events, loaded).await;
        keep(&store, &downloads, &a.movies[0], None);
        let (first, third) = (episode("a", 1, 1), episode("a", 1, 3));
        keep(&store, &downloads, &first, Some("a-s1e2"));
        keep(&store, &downloads, &third, None);
        server
    };
    a.set(&[("", Rule::Drop)]);
    let (store, mut events, _downloads) = place.open();
    store.start();

    // At once, before it is known that the server is away.
    let film = item(&server, "a-arrival");
    let begun = std::time::Instant::now();
    let playing = store.play(&request(&store, film.clone()), caps()).await;
    let playing = playing.unwrap();
    assert!(begun.elapsed() < Duration::from_secs(1));
    assert!(playing.is_local());
    let stream = playing.stream();
    assert!(stream.url.starts_with("file:///"), "{}", stream.url);
    assert_eq!(stream.method, PlayMethod::DirectPlay);
    let ways: Vec<_> = stream.subtitles.iter().map(|(i, _)| *i).collect();
    assert_eq!(ways, [0, 3]);
    playing.started(0.0, false);
    playing.progress(1000.0, false, "timeupdate");
    // The player has all of the file's tracks, so nobody is asked.
    let pick = TrackPick {
        audio: Some(2),
        subtitle: Some(3),
        burn_in: false,
    };
    let picked = playing.pick(pick, 1000.0).await.unwrap();
    assert_eq!(picked.url, stream.url);
    assert_eq!((picked.audio, picked.subtitle), (Some(2), Some(3)));
    // Only a server could draw them, or convert the file.
    let drawn = TrackPick {
        burn_in: true,
        ..pick
    };
    assert!(playing.pick(drawn, 1000.0).await.is_err());
    assert!(playing.convert(1000.0).await.is_err());
    assert_eq!(playing.stream(), picked);
    playing.stop(1800.0, 7200.0, false, false).await;

    until_store(&store, &mut events, |s| {
        s.members()[0].health == Health::Offline
    })
    .await;
    let page = store.known_details(&film).unwrap();
    assert_eq!(page.item.title, "Arrival");
    assert_eq!(page.item.playback_position_seconds, Some(1800));
    let page = store.details(&film, None, false).await.unwrap();
    assert_eq!(page.source.unwrap().source_id, "src-a-arrival");
    let again = store.play(&request(&store, film.clone()), caps()).await;
    assert_eq!(again.unwrap().start_secs(), 1800.0);

    // Of a show there is what was downloaded.
    let show = item(&server, "a-show");
    let page = store.details(&show, None, false).await.unwrap();
    assert_eq!(page.item.title, "The Show");
    let ids = |page: &DetailsPage| -> Vec<String> {
        page.episodes.iter().map(|e| e.id.clone()).collect()
    };
    assert_eq!(ids(&page), ["a-s1e1", "a-s1e3"]);
    let season = page.season.clone().unwrap();
    let page = store.select_season(&show, &season).await.unwrap();
    assert_eq!(ids(&page), ["a-s1e1", "a-s1e3"]);
    let playing = store.play(&request(&store, show.clone()), caps()).await;
    let playing = playing.unwrap();
    assert_eq!(playing.item().id, "a-s1e1");
    playing.load_extras().await;
    assert!(playing.next().is_none());
    let missing = playing.missing_next().unwrap();
    assert!(missing.contains("S01E02"), "{missing}");

    // Marked, the show goes on after it.
    let first = item(&server, "a-s1e1");
    store.set_watched(&first, true).await;
    let page = store.known_details(&first).unwrap();
    assert_eq!(page.item.is_played, Some(true));
    let playing = store.play(&request(&store, show), caps()).await.unwrap();
    assert_eq!(playing.item().id, "a-s1e3");
    // What isn't here still needs the server.
    let other = item(&server, "a-s1e2");
    assert!(store.play(&request(&store, other), caps()).await.is_err());

    a.set(&[]);
    store.refresh();
    until_store(&store, &mut events, goes_online).await;
    let told = async {
        while a.saw("POST /UserItems/a-arrival") == 0 || a.saw("PlayedItems/a-s1e1") == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let told = tokio::time::timeout(Duration::from_secs(10), told).await;
    assert!(told.is_ok(), "{:?}", a.seen.lock().unwrap());
    assert_eq!(a.left_at.lock().unwrap().get("a-arrival"), Some(&1800));
}

#[tokio::test(flavor = "multi_thread")]
async fn with_its_server_there_a_download_plays_from_here_and_reports_live() {
    let a = Fake::start("a", "", 0).await;
    let place = Place::new("there");
    let (store, mut events, downloads) = place.open();
    let server = sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    keep(&store, &downloads, &a.movies[0], None);
    keep(&store, &downloads, &episode("a", 1, 2), None);

    let film = item(&server, "a-arrival");
    let playing = store.play(&request(&store, film), caps()).await;
    let playing = playing.unwrap();
    assert!(playing.is_local());
    assert_eq!(a.saw("/PlaybackInfo"), 0);
    playing.started(0.0, false);
    playing.progress(700.0, false, "timeupdate");
    // The device can't decode it after all. Its server can still convert it.
    let stream = playing.convert(700.0).await.unwrap().unwrap();
    assert_eq!(stream.method, PlayMethod::Transcode);
    assert!(!playing.is_local());
    assert!(playing.convert(700.0).await.unwrap().is_none());
    playing.stop(720.0, 7200.0, false, false).await;
    assert_eq!(a.saw("/Sessions/Playing/Stopped"), 1);
    assert_eq!(a.left_at.lock().unwrap().get("a-arrival"), Some(&720));

    // The server knows which episode is next, and it plays from here.
    let show = item(&server, "a-show");
    let playing = store.play(&request(&store, show), caps()).await.unwrap();
    assert_eq!(playing.item().id, "a-s1e2");
    assert!(playing.is_local());
    playing.load_extras().await;
    assert_eq!(playing.next().unwrap().id, "a-s2e1");
    // That one isn't here, so it streams.
    let next = playing.play_next().await.unwrap();
    assert!(!next.is_local());

    // Nothing of the sign-in is in what the player gets.
    assert!(!playing.stream().url.contains("tok-"));
}

#[tokio::test(flavor = "multi_thread")]
async fn downloads_belong_to_who_is_signed_in() {
    let (a, b) = (Fake::start("a", "", 0).await, Fake::start("b", "", 0).await);
    let place = Place::new("whose");
    let (store, mut events, downloads) = place.open();
    let first = sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    keep(&store, &downloads, &a.movies[0], None);
    assert!(
        store
            .download_for(&request(&store, item(&first, "a-arrival")))
            .is_some()
    );
    let second = sign_in(&store, &b, false).await;
    until_store(&store, &mut events, loaded).await;
    let whose = store.download_accounts();
    assert_eq!(whose.len(), 1);
    assert_eq!(
        (&*whose[0].server_id, &*whose[0].user_id),
        (&*second, "u-b")
    );
    assert!(
        store
            .download_for(&request(&store, item(&first, "a-arrival")))
            .is_none()
    );

    // A server that turns the sign-in down leaves the downloads playable.
    store.switch_profile(&first, "u-a").unwrap();
    until_store(&store, &mut events, loaded).await;
    a.set(&[
        ("/Users/Me", Rule::Status("401 Unauthorized")),
        ("/Items", Rule::Status("401 Unauthorized")),
    ]);
    store.refresh();
    until_store(&store, &mut events, LibraryStore::session_expired).await;
    let film = request(&store, item(&first, "a-arrival"));
    let playing = store.play(&film, caps()).await.unwrap();
    assert!(playing.is_local());
}

#[tokio::test(flavor = "multi_thread")]
async fn only_what_may_be_downloaded_and_plays_here_goes_on_the_list() {
    let a = Fake::start("a", "", 1).await;
    let place = Place::new("asked");
    let (store, mut events, downloads) = place.open();
    downloads.set_gate(crate::downloads::Gate::Closed);
    let server = sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let show = item(&server, "a-show");
    store.details(&show, None, false).await.unwrap();
    let now = store.generation();
    let titles = [item(&server, "a-arrival"), item(&server, "a-s1e1")];
    let count = || downloads.of_server(&server).len();

    // The server would have to convert them.
    a.convert.store(true, Ordering::Relaxed);
    let asked = store.download(&titles, None, now, Some(&caps())).await;
    assert_eq!(asked.unwrap(), Asked::CantPlay { count: 2 });
    assert_eq!(count(), 0);
    // Nothing is known of a server that doesn't say, and that's no reason to refuse.
    a.set(&[("/PlaybackInfo", Rule::Status("500 Internal Server Error"))]);
    let film = &titles[..1];
    let asked = store.download(film, None, now, Some(&caps())).await;
    assert!(matches!(asked.unwrap(), Asked::Added { count: 1, title, .. } if title == "Arrival"));
    a.set(&[]);
    // Someone wants it anyway. What is on the list already isn't added twice.
    let asked = store.download(&titles, None, now, None).await;
    assert!(matches!(asked.unwrap(), Asked::Added { count: 1, .. }));
    let asked = store.download(&titles, None, now, None).await;
    assert_eq!(asked.unwrap(), Asked::Known);
    assert_eq!(count(), 2);

    // The chosen storage isn't there. Nothing goes to another one instead.
    let card = place.0.join("card");
    std::fs::create_dir_all(&card).unwrap();
    store.set_download_folder(&card).unwrap();
    std::fs::remove_dir_all(&card).unwrap();
    let other = [item(&server, "a-s1e2")];
    let refused = store.download(&other, None, now, None).await.unwrap_err();
    assert!(refused.to_string().contains("storage"), "{refused}");
    assert_eq!(count(), 2);
    std::fs::create_dir_all(&card).unwrap();
    store.download(&other, None, now, None).await.unwrap();
    let added = downloads.of_server(&server).pop().unwrap();
    assert!(added.folder().starts_with(&card));

    // A newer file goes there too, also when nothing was added since the app began.
    let film = keep(&store, &downloads, &a.movies[1], None);
    let updates = || {
        let all = downloads.of_server(&server).into_iter();
        all.filter(|d| d.source_id == film.source_id && d.id != film.id && d.finished.is_none())
            .collect::<Vec<_>>()
    };
    let before = updates().len();
    downloads.set_root(place.0.clone()).unwrap();
    std::fs::rename(&card, place.0.join("away")).unwrap();
    let refused = store.update_download(&film.id).unwrap_err();
    assert!(refused.to_string().contains("storage"), "{refused}");
    assert_eq!(updates().len(), before);
    std::fs::rename(place.0.join("away"), &card).unwrap();
    store.update_download(&film.id).unwrap();
    assert!(updates().iter().any(|d| d.folder().starts_with(&card)));

    a.no_downloads.store(true, Ordering::Relaxed);
    store.refresh();
    let refuses = |s: &LibraryStore| s.members()[0].can_download == Some(false);
    until_store(&store, &mut events, refuses).await;
    let other = [item(&server, "a-s1e4")];
    let refused = store.download(&other, None, store.generation(), None).await;
    let refused = refused.unwrap_err().to_string();
    assert!(refused.contains("doesn't let your account"), "{refused}");
    assert_eq!(count(), 5);
}

#[tokio::test(flavor = "multi_thread")]
async fn who_leaves_keeps_or_deletes_what_is_left() {
    let a = Fake::start("a", "", 0).await;
    let place = Place::new("leaves");
    let (store, mut events, downloads) = place.open();
    let server = sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    keep(&store, &downloads, &a.movies[0], None);
    let film = item(&server, "a-arrival");
    let id = downloads.of_server(&server)[0].id.clone();
    let folder = downloads.get(&id).unwrap().folder();

    // Not while it plays.
    a.set(&[("", Rule::Drop)]);
    let playing = store.play(&request(&store, film.clone()), caps()).await;
    let playing = playing.unwrap();
    assert!(store.remove_download(&id).await.is_err());
    assert!(store.leave(&Leaving::SignOut, false).await.is_err());
    assert_eq!(store.download_accounts().len(), 1);
    playing.started(0.0, false);
    playing.stop(1800.0, 7200.0, false, false).await;
    let left = store.left_behind(&Leaving::SignOut);
    assert_eq!((left.downloads.len(), left.unsent), (1, 1));

    // Without knowing which server it was, no sign-in goes to whoever answers there.
    a.set(&[]);
    let (saved, jf) = (store.server(&server).unwrap(), &store.0.jf);
    let sql = "UPDATE saved_servers SET jellyfin_server_id = ?1";
    let id = store.0.cache.jellyfin_id(&saved).unwrap();
    assert!(
        super::verified_address(&store.0.cache, jf, &saved)
            .await
            .is_some()
    );
    store.0.cache.db_lock().execute(sql, [""]).unwrap();
    assert!(
        super::verified_address(&store.0.cache, jf, &saved)
            .await
            .is_none()
    );
    store.0.cache.db_lock().execute(sql, [id]).unwrap();
    a.set(&[("", Rule::Drop)]);

    // Kept, both are there for the same user, and for nobody else.
    store.leave(&Leaving::SignOut, true).await.unwrap();
    assert!(store.download_accounts().is_empty());
    assert_eq!(store.unsent_titles(), 0);
    assert!(folder.is_dir());
    a.set(&[]);
    assert_eq!(sign_in(&store, &a, false).await, server);
    assert_eq!(store.download_accounts().len(), 1);
    // The server hears of it before anyone leaves for good.
    store.catch_up_before(&Leaving::SignOut).await;
    let unsent = async {
        while store.unsent_titles() > 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), unsent)
        .await
        .unwrap();
    assert_eq!(a.left_at.lock().unwrap().get("a-arrival"), Some(&1800));

    store.set_watched(&film, true).await;
    store.leave(&Leaving::SignOut, false).await.unwrap();
    assert!(downloads.of_server(&server).is_empty());
    assert!(!folder.exists());

    // With the server go everyone's.
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    keep(&store, &downloads, &a.movies[0], None);
    let whole = Leaving::RemoveServer {
        server_id: server.clone(),
    };
    store.leave(&whole, true).await.unwrap();
    assert!(downloads.of_server(&server).is_empty());
    assert!(store.servers().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_other_copies_of_what_was_watched_away_hear_of_it_too() {
    for sync in [true, false] {
        let (a, b) = (Fake::start("a", "", 1).await, Fake::start("b", "", 1).await);
        let place = Place::new(if sync { "in-step" } else { "each-alone" });
        let server = {
            let (store, mut events, downloads) = place.open();
            let first = sign_in(&store, &a, false).await;
            sign_in(&store, &b, true).await;
            store.set_unified_library(true).unwrap();
            store.set_sync(sync, false).unwrap();
            until_store(&store, &mut events, loaded).await;
            let film = ItemRef {
                server_id: first.clone(),
                ..copy_on(&shared(&store), &first)
            };
            let request = request(&store, film);
            let mut wanted = store.wanted(&request).await.unwrap();
            assert_eq!(wanted.copies.len(), 2);
            wanted.item.origin_server_id = None;
            finished(&downloads, wanted, Extras::default());
            first
        };
        a.set(&[("", Rule::Drop)]);
        b.set(&[("", Rule::Drop)]);
        let (store, mut events, _downloads) = place.open();
        store.start();
        let film = request(&store, item(&server, "a-arrival"));
        let playing = store.play(&film, caps());
        let playing = playing.await.unwrap();
        playing.started(0.0, false);
        playing.progress(7000.0, false, "timeupdate");
        playing.stop(7100.0, 7200.0, false, false).await;
        assert_eq!(store.unsent_titles(), 1 + usize::from(sync));

        // The other server comes back first.
        b.set(&[]);
        store.refresh();
        until_store(&store, &mut events, |s| s.unsent_titles() == 1).await;
        assert_eq!(
            b.saw("POST /Users/u-b/PlayedItems/b-arrival"),
            usize::from(sync)
        );
        a.set(&[]);
        store.refresh();
        until_store(&store, &mut events, |s| s.unsent_titles() == 0).await;
        assert_eq!(a.saw("PlayedItems/a-arrival"), 1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_from_another_server_still_has_the_downloaded_copy() {
    let (a, b) = (Fake::start("a", "", 1).await, Fake::start("b", "", 1).await);
    let place = Place::new("other-page");
    let (store, mut events, downloads) = place.open();
    let first = sign_in(&store, &a, false).await;
    let second = sign_in(&store, &b, true).await;
    store.set_unified_library(true).unwrap();
    until_store(&store, &mut events, loaded).await;
    let film = copy_on(&shared(&store), &first);
    let wanted = store.wanted(&request(&store, film.clone())).await.unwrap();
    finished(&downloads, wanted, Extras::default());

    a.set(&[("", Rule::Drop)]);
    store.check_servers(true);
    let away = |s: &LibraryStore| s.members()[0].health == Health::Offline;
    until_store(&store, &mut events, away).await;
    let other = copy_on(&shared(&store), &second);
    let page = store.details(&other, None, false).await.unwrap();
    let source = page.source.clone().unwrap();
    assert_eq!(source.server_id.as_deref(), Some(&*first));
    assert_eq!(page.item.media_sources.as_ref().unwrap().len(), 2);
    let request = PlayRequest {
        source: Some(source),
        ..request(&store, film)
    };
    assert!(store.play(&request, caps()).await.unwrap().is_local());
}

/// Film "Arrival" on two servers, with a download from the second one.
struct OnTwo {
    a: Arc<Fake>,
    b: Arc<Fake>,
    store: LibraryStore,
    events: Seen,
    first: String,
    second: String,
    _place: Place,
}

impl OnTwo {
    async fn new(name: &str) -> Self {
        let (a, b) = (Fake::start("a", "", 1).await, Fake::start("b", "", 1).await);
        let place = Place::new(name);
        let (store, mut events, downloads) = place.open();
        let first = sign_in(&store, &a, false).await;
        let second = sign_in(&store, &b, true).await;
        store.set_unified_library(true).unwrap();
        until_store(&store, &mut events, loaded).await;
        let mut accounts = store.download_accounts().into_iter();
        let account = accounts.find(|a| a.server_id == second).unwrap();
        let film = b.movies.iter().find(|m| m["Id"] == "b-arrival").unwrap();
        keep_of(account, &downloads, film, None);
        Self {
            a,
            b,
            store,
            events,
            first,
            second,
            _place: place,
        }
    }

    /// Each copy with its played mark, its place and when that was.
    fn set(&self, on_a: (bool, i64, Option<i64>), on_b: (bool, i64, Option<i64>)) {
        let to = |(played, secs, at): (bool, i64, Option<i64>)| {
            move |state: &mut CopyState| {
                (state.played, state.progress, state.last_played) = (Some(played), Some(secs), at);
            }
        };
        self.store.update(|st, _| {
            let films = st.lib.movies.iter_mut();
            for film in films.chain(&mut st.lib.continue_watching) {
                film.update_copy(&self.first, "a-arrival", to(on_a));
                film.update_copy(&self.second, "b-arrival", to(on_b));
            }
        });
    }

    fn on(&self, server: &str) -> ItemRef {
        copy_on(&shared(&self.store), server)
    }

    /// What the page shows, and what plays then: the server, from the disk or not, and where.
    async fn plays(&self) -> (Option<String>, Option<i64>, String, bool, f64) {
        let film = self.on(&self.first);
        let page = self.store.known_details(&film).unwrap();
        let playing = self.store.play(&request(&self.store, film), caps()).await;
        let playing = playing.unwrap();
        let (server, id) = (playing.item().origin_server_id.clone(), &playing.item().id);
        assert_eq!(server.as_deref() == Some(&*self.first), id == "a-arrival");
        let source = page.source.and_then(|s| s.server_id);
        assert_eq!(source, server, "the page names the version that plays");
        (
            source,
            page.item.playback_position_seconds,
            server.unwrap(),
            playing.is_local(),
            playing.start_secs(),
        )
    }

    async fn goes(&mut self, server: &str) {
        let fake = if server == self.first {
            &self.a
        } else {
            &self.b
        };
        fake.set(&[("", Rule::Drop)]);
        self.store.check_servers(true);
        until_store(&self.store, &mut self.events, |s| {
            let members = s.members();
            let member = members.iter().find(|m| m.tag.server_id == server);
            member.unwrap().health == Health::Offline
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_page_shows_plays_also_when_another_copy_is_downloaded() {
    let mut two = OnTwo::new("shown").await;
    let (first, second) = (two.first.clone(), two.second.clone());
    let on = |server: &str, secs: i64, is_local: bool| {
        let server = server.to_owned();
        (
            Some(server.clone()),
            Some(secs),
            server,
            is_local,
            secs as f64,
        )
    };
    let begun = (false, 600, Some(2000));
    // It was watched before, or never.
    for of_download in [(true, 0, Some(1000)), (true, 0, None), (false, 0, None)] {
        two.set(begun, of_download);
        assert_eq!(two.plays().await, on(&first, 600, false), "{of_download:?}");
    }
    // The download is what was watched or begun last.
    two.set(begun, (true, 0, Some(3000)));
    assert_eq!(two.plays().await, on(&second, 0, true));
    two.set(begun, (false, 900, Some(3000)));
    assert_eq!(two.plays().await, on(&second, 900, true));
    // Nothing was begun, so what is here goes first.
    two.set((false, 0, None), (false, 0, None));
    assert_eq!(two.plays().await, on(&second, 0, true));

    // A version picked by hand is the one that plays.
    two.set(begun, (true, 0, Some(1000)));
    let film = shared(&two.store);
    let of = |server: &str| -> Option<SourceKey> {
        let mut sources = film.media_sources.iter().flatten();
        let source = sources.find(|s| s.origin_server_id.as_deref() == Some(server));
        source.map(|s| s.key())
    };
    let picked = PlayRequest {
        source: of(&second),
        ..request(&two.store, two.on(&first))
    };
    assert!(two.store.play(&picked, caps()).await.unwrap().is_local());

    // The server of the other copy fails, and then it is known to be away.
    two.a
        .set(&[("/PlaybackInfo", Rule::Status("500 Internal Server Error"))]);
    let film = request(&two.store, two.on(&first));
    let playing = two.store.play(&film, caps()).await.unwrap();
    assert!(playing.is_local());
    assert_eq!(playing.take_news(), Some(downloaded_one_plays()));
    let picked = PlayRequest {
        source: of(&first),
        ..request(&two.store, two.on(&first))
    };
    assert!(two.store.play(&picked, caps()).await.is_err());
    two.goes(&first).await;
    two.set(begun, (true, 0, Some(1000)));
    let film = request(&two.store, two.on(&first));
    let playing = two.store.play(&film, caps()).await.unwrap();
    assert!(playing.is_local());
    assert_eq!(playing.take_news(), None, "the page shows this one");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_that_was_left_does_not_play_the_download() {
    let two = OnTwo::new("left").await;
    two.set((false, 600, Some(2000)), (false, 0, None));
    let gate = Arc::new(Notify::new());
    two.a.set(&[("/PlaybackInfo", Rule::Hold(gate.clone()))]);
    let (store, film) = (two.store.clone(), request(&two.store, two.on(&two.first)));
    let start = tokio::spawn(async move { store.play(&film, caps()).await.is_err() });
    while two.a.saw("/PlaybackInfo") == 0 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    two.store.set_unified_library(false).unwrap();
    gate.notify_one();
    assert!(start.await.unwrap());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_download_is_unmarked_while_its_server_is_away() {
    let mut two = OnTwo::new("unmark").await;
    let second = two.second.clone();
    two.goes(&second).await;
    two.set((false, 600, Some(1000)), (true, 0, Some(2000)));
    let film = two.on(&two.first);
    two.store.set_watched(&film, false).await;
    let card = shared(&two.store);
    // What is left is the place on the other server, which wasn't touched.
    assert!(!card.is_watched());
    assert_eq!(card.playback_position_seconds, Some(600));
    assert_eq!(two.a.saw("PlayedItems"), 0);
}

#[tokio::test]
async fn a_season_is_not_watched_while_one_of_its_episodes_is_begun_again() {
    let mut item = normalize_jellyfin_item(&episode("a", 1, 1), "");
    let season = |item: &MediaItem| crate::downloads::season_of(item).is_played;
    item.is_played = None;
    assert_eq!(season(&item), None);
    item.is_played = Some(true);
    assert_eq!(season(&item), Some(true));
    item.playback_position_seconds = Some(600);
    assert_eq!(season(&item), Some(false));
}

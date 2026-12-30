//! Downloaded titles: they play and open without their server, and it hears of that later.

use super::play::caps;
use super::*;
use crate::downloads::tests::finished;
use crate::downloads::{EpisodeAfter, Extras, SavedSubtitle, Wanted};
use crate::normalizer::normalize_jellyfin_item;
use crate::reporter::PlayMethod;
use crate::store::{PlayRequest, TrackPick};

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

fn keep(store: &LibraryStore, downloads: &Downloads, raw: &Value, after: Option<&str>) {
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
    let account = store.download_accounts().remove(0);
    let wanted = Wanted {
        account,
        item,
        source,
    };
    finished(downloads, wanted, extras);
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

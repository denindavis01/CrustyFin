//! Playing titles: which copy, what the servers are told, and what the store shows afterwards.

use super::*;
use crate::cues::Cue;
use crate::jellyfin::JellyfinService;
use crate::playback::VideoDecoder;
use crate::reporter::{PlayMethod, PlaybackReportMeta, PlaybackSessionReporter, ReporterPolicy};
use crate::store::{PlayRequest, Playback, TrackPick};

pub(super) fn caps() -> DeviceCaps {
    DeviceCaps {
        video: vec![VideoDecoder {
            codec: "h264".into(),
            bit_depth: 8,
            max_level: None,
            max_side: None,
        }],
        audio: vec!["aac".into()],
        dolby_vision: false,
    }
}

fn request(store: &LibraryStore, item: ItemRef, source: Option<SourceKey>) -> PlayRequest {
    PlayRequest {
        item,
        source,
        generation: store.generation(),
        from_start: false,
    }
}

async fn play(store: &LibraryStore, item: ItemRef) -> Playback {
    store
        .play(&request(store, item, None), caps())
        .await
        .unwrap()
}

impl Fake {
    /// What was sent to paths containing `text`.
    pub(super) fn sent(&self, text: &str) -> Vec<Value> {
        let bodies = self.bodies.lock().unwrap();
        let wanted = bodies.iter().filter(|(line, _)| line.contains(text));
        wanted.map(|(_, body)| body.clone()).collect()
    }

    /// The playback reports so far, in order.
    fn reports(&self) -> Vec<String> {
        let seen = self.seen.lock().unwrap();
        let reports = seen
            .iter()
            .filter_map(|l| l.strip_prefix("POST /Sessions/"));
        reports.map(str::to_owned).collect()
    }
}

fn progress(store: &LibraryStore, id: &str) -> Option<i64> {
    let film = shared(store);
    let copies = crate::federation::item_origins(&film);
    copies
        .into_iter()
        .find(|o| o.item_id == id)
        .unwrap()
        .state
        .progress
}

#[tokio::test]
async fn a_film_started_again_is_in_progress_while_its_server_has_it_as_watched() {
    let a = Fake::start("a", "", 1).await;
    let (store, mut events) = new_store();
    let server = sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    store.update(|st, events| {
        for change in [UserChange::Watched(true), UserChange::Progress(600)] {
            st.apply(&server, "a-arrival", change, events);
        }
    });
    let film = shared(&store);
    assert_eq!((film.is_watched(), film.is_played), (false, Some(true)));

    let playing = play(&store, ItemRef::of(&film)).await;
    assert_eq!(playing.start_secs(), 600.0);
    playing.started(600.0, false);
    playing.progress(700.0, true, "pause");
    // Otherwise the mark would look like news from elsewhere, and what is watched here be dropped.
    let saved = || {
        let db = store.0.cache.db_lock();
        db.query_row("SELECT note FROM progress", [], |row| {
            row.get::<_, String>(0)
        })
        .ok()
    };
    // It is written in the background.
    let note = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match saved() {
                Some(note) => break note,
                None => tokio::time::sleep(Duration::from_millis(10)).await,
            }
        }
    });
    let note = note.await.unwrap();
    let note: Value = serde_json::from_str(&note).unwrap();
    assert_eq!(note["left"]["was_played"], true);
}

/// The film on both servers: watched on the first, left at 600 s on the second.
async fn watched_and_begun(
    first_is_newer: bool,
) -> (Arc<Fake>, Arc<Fake>, LibraryStore, [String; 2]) {
    let (a, b) = (
        Fake::start("a", "", 1).await,
        Fake::start("b", "/jf", 1).await,
    );
    let (store, _events, [first, second]) = unified(&a, &b).await;
    store.update(|st, _| {
        let mut films: Vec<_> = st
            .lib
            .movies
            .iter_mut()
            .chain(&mut st.lib.continue_watching)
            .collect();
        for film in films.iter_mut().filter(|m| m.merged_origins.len() == 2) {
            film.update_copy(&first, "a-arrival", |s| {
                (s.played, s.progress) = (Some(true), Some(0));
                s.last_played = Some(if first_is_newer { 3000 } else { 1000 });
            });
            film.update_copy(&second, "b-arrival", |s| {
                (s.played, s.progress, s.last_played) = (Some(false), Some(600), Some(2000));
            });
        }
    });
    (a, b, store, [first, second])
}

#[tokio::test]
async fn what_happened_last_says_where_a_film_starts_and_what_is_marked() {
    let (_a, _b, store, [_, second]) = watched_and_begun(true).await;
    let film = shared(&store);
    assert!(film.is_watched());
    assert_eq!(play(&store, ItemRef::of(&film)).await.start_secs(), 0.0);
    // The version picked by hand keeps its own place.
    let sources = film.media_sources.iter().flatten();
    let picked = sources
        .clone()
        .find(|s| s.origin_server_id.as_ref() == Some(&second));
    let picked = request(&store, ItemRef::of(&film), picked.map(|s| s.key()));
    assert_eq!(
        store.play(&picked, caps()).await.unwrap().start_secs(),
        600.0
    );

    let (_a, _b, store, [first, second]) = watched_and_begun(false).await;
    let film = shared(&store);
    assert!(!film.is_watched());
    // Also when the card is of the copy that was watched.
    let playing = play(&store, copy_on(&film, &first)).await;
    assert_eq!(
        (playing.start_secs(), playing.item().id.as_str()),
        (600.0, "b-arrival")
    );

    store.set_watched(&copy_on(&film, &first), true).await;
    let film = shared(&store);
    assert!(film.is_watched());
    assert_eq!(
        film.state_for(Some(&second), "b-arrival").played,
        Some(true)
    );
}

#[tokio::test]
async fn a_title_is_not_unmarked_on_another_server_than_the_one_that_has_it_watched() {
    let (a, b) = (Fake::start("a", "", 1).await, Fake::start("b", "", 1).await);
    let (store, mut events, [first, second]) = unified(&a, &b).await;
    let set = |on_a: (bool, i64, i64), on_b: (bool, i64, i64)| {
        store.update(|st, _| {
            for film in &mut st.lib.movies {
                for (server, id, (played, secs, at)) in
                    [(&first, "a-arrival", on_a), (&second, "b-arrival", on_b)]
                {
                    film.update_copy(server, id, |s| {
                        (s.played, s.progress, s.last_played) =
                            (Some(played), Some(secs), Some(at));
                    });
                }
            }
        });
    };
    b.set(&[("", Rule::Drop)]);
    store.check_servers(true);
    toast(&mut events).await;
    set((false, 600, 1000), (true, 0, 2000));
    let film = shared(&store);
    while events.try_recv().is_ok() {}
    store.set_watched(&copy_on(&film, &first), false).await;
    let (said, _) = toast(&mut events).await;
    assert_eq!(said, "This version's server is offline");
    assert_eq!(a.saw("PlayedItems"), 0);
    let card = shared(&store);
    assert!(card.is_watched());
    let left = card.state_for(Some(&first), "a-arrival");
    assert_eq!((left.progress, left.last_played), (Some(600), Some(1000)));

    // The copy that has it watched is there, though the one the card is of isn't.
    set((true, 0, 2000), (false, 0, 1000));
    store.set_watched(&copy_on(&film, &second), false).await;
    assert_eq!(a.saw("DELETE /Users/u-a/PlayedItems/a-arrival"), 1);
    assert!(!shared(&store).is_watched());
}

#[tokio::test]
async fn a_watched_film_that_is_only_looked_into_stays_watched() {
    let a = Fake::start("a", "", 1).await;
    let (store, mut events) = new_store();
    let server = sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    // The server drops the first 5 %, but it is told again of what is worth coming back to.
    for (left_at, shown) in [(30.0, 0), (200.0, 200), (400.0, 400)] {
        store
            .set_watched(&copy_on(&shared(&store), &server), true)
            .await;
        let playing = play(&store, ItemRef::of(&shared(&store))).await;
        playing.started(0.0, false);
        playing.stop(left_at, 7200.0, false, false).await;
        let film = shared(&store);
        assert_eq!(film.playback_position_seconds, Some(shown), "{left_at}");
        assert_eq!(film.is_watched(), shown == 0);
        // The server hears where it was, whatever is shown.
        let told = a.sent("/Stopped").pop().unwrap();
        assert_eq!(told["PositionTicks"], left_at as i64 * 10_000_000);
    }
}

#[tokio::test]
async fn a_film_resumes_and_its_server_hears_of_it() {
    let (a, b) = (
        Fake::start("a", "", 1).await,
        Fake::start("b", "/jf", 1).await,
    );
    let (store, _events, [first, _]) = unified(&a, &b).await;
    let film = shared(&store);
    store.reload_until_resumable(&first).await;

    let playing = play(&store, copy_on(&film, &first)).await;
    let stream = playing.stream();
    assert_eq!(stream.method, PlayMethod::DirectPlay);
    assert_eq!(
        stream.url,
        format!(
            "{}/Videos/a-arrival/stream?Static=true&MediaSourceId=src-a-arrival",
            a.url
        )
    );
    assert_eq!(playing.start_secs(), 600.0);
    let asked = &a.sent("/PlaybackInfo")[0];
    assert_eq!(asked["AudioStreamIndex"], 1);
    assert_eq!(asked["SubtitleStreamIndex"], -1);
    assert_eq!(asked["StartTimeTicks"], 6_000_000_000_i64);

    playing.started(600.0, false);
    playing.progress(700.0, true, "pause");
    let resumes = a.saw("/Items/Resume");
    playing.stop(720.0, 7200.0, false, false).await;
    assert_eq!(
        a.reports(),
        ["Playing", "Playing/Progress", "Playing/Stopped"]
    );
    assert_eq!(a.sent("/Stopped")[0]["PositionTicks"], 7_200_000_000_i64);
    assert_eq!(a.sent("/Stopped")[0]["PlaySessionId"], "session-1");
    assert!(b.reports().is_empty());
    assert_eq!(
        a.saw("/Items/Resume"),
        resumes + 1,
        "Continue Watching is asked for again"
    );
    assert_eq!(progress(&store, "a-arrival"), Some(720));
    playing.stop(800.0, 7200.0, false, false).await;
    assert_eq!(a.reports().len(), 3, "it stops once");

    let mut from_start = request(&store, copy_on(&film, &first), None);
    from_start.from_start = true;
    assert_eq!(
        store.play(&from_start, caps()).await.unwrap().start_secs(),
        0.0
    );
}

#[tokio::test]
async fn what_would_play_is_what_is_downloaded() {
    let (a, b) = (Fake::start("a", "", 1).await, Fake::start("b", "", 1).await);
    let (store, mut events, [first, second]) = unified(&a, &b).await;
    let film = shared(&store);
    let of_b = film.media_sources.iter().flatten();
    let of_b = of_b
        .map(|s| s.key())
        .find(|k| k.server_id.as_ref() == Some(&second));
    let on_a = request(&store, copy_on(&film, &first), None);
    let on_b = request(&store, copy_on(&film, &first), of_b);
    let found = store.wanted(&on_a).await.unwrap();
    assert_eq!(
        (found.account.server_id, found.item.id),
        (first, "a-arrival".into())
    );
    assert_eq!(found.source.id, "src-a-arrival");
    let found = store.wanted(&on_b).await.unwrap();
    assert_eq!(
        (&found.account.server_id, &*found.item.id),
        (&second, "b-arrival")
    );
    let member = store
        .members()
        .into_iter()
        .find(|m| m.tag.server_id == second);
    assert_eq!(found.account.user_id, member.unwrap().session.user_id);
    assert!(
        a.sent("/PlaybackInfo").is_empty(),
        "nothing is played for it"
    );

    a.set(&[("", Rule::Drop)]);
    store.check_servers(true);
    toast(&mut events).await;
    assert_eq!(store.wanted(&on_a).await.unwrap().item.id, "b-arrival");
}

#[tokio::test]
async fn the_opened_copy_plays_unless_its_server_is_down() {
    let (a, b) = (Fake::start("a", "", 1).await, Fake::start("b", "", 1).await);
    let (store, mut events, [first, second]) = unified(&a, &b).await;
    let film = shared(&store);
    let (on_a, on_b) = (copy_on(&film, &first), copy_on(&film, &second));
    let id = |p: Playback| p.item().id.clone();
    assert_eq!(id(play(&store, on_a.clone()).await), "a-arrival");
    assert_eq!(id(play(&store, on_b).await), "b-arrival");

    a.set(&[("", Rule::Drop)]);
    store.check_servers(true);
    toast(&mut events).await;
    assert_eq!(id(play(&store, on_a.clone()).await), "b-arrival");
    // Another server's file isn't played instead of the one that was picked.
    let sources = film.media_sources.unwrap();
    let picked = request(&store, on_a, Some(sources[0].key()));
    assert!(store.play(&picked, caps()).await.is_err());
}

#[tokio::test]
async fn watching_to_the_end_marks_the_other_copies_when_they_are_kept_in_step() {
    for (sync, ended, position) in [
        (true, false, 6600.0),
        (true, true, 7190.0),
        (false, true, 7190.0),
    ] {
        let (a, b) = (
            Fake::start("a", "", 1).await,
            Fake::start("b", "/jf", 1).await,
        );
        let (store, _events, [first, _]) = unified(&a, &b).await;
        store.set_sync(sync, false).unwrap();
        let playing = play(&store, copy_on(&shared(&store), &first)).await;
        playing.started(0.0, false);
        playing.stop(position, 7200.0, ended, false).await;
        let marked = b.saw("POST /Users/u-b/PlayedItems/b-arrival");
        assert_eq!(marked, usize::from(sync), "sync: {sync}");
        assert_eq!(
            a.saw("PlayedItems"),
            0,
            "its own server knows from the report"
        );
        let expected = if ended { 7200 } else { 6600 };
        assert_eq!(
            a.sent("/Stopped")[0]["PositionTicks"],
            expected * 10_000_000_i64
        );
        assert_eq!(shared(&store).is_played, Some(true));
    }
}

#[tokio::test]
async fn leaving_before_the_first_picture_leaves_no_trace() {
    let (a, b) = (Fake::start("a", "", 1).await, Fake::start("b", "", 1).await);
    let (store, _events, [first, _]) = unified(&a, &b).await;
    store.reload_until_resumable(&first).await;
    let playing = play(&store, copy_on(&shared(&store), &first)).await;
    playing.progress(0.0, true, "pause");
    playing.stop(0.0, 0.0, false, false).await;
    assert!(a.reports().is_empty());
    assert_eq!(progress(&store, "a-arrival"), Some(600));

    // A stream the server was making is ended.
    a.convert.store(true, Ordering::Relaxed);
    let playing = play(&store, copy_on(&shared(&store), &first)).await;
    assert_eq!(playing.stream().method, PlayMethod::Transcode);
    playing.stop(0.0, 0.0, false, false).await;
    assert!(a.reports().is_empty());
    assert_eq!(a.saw("DELETE /Videos/ActiveEncodings"), 1);
}

#[tokio::test]
async fn tracks_change_in_the_player_when_it_can_and_on_the_server_otherwise() {
    let a = Fake::start("a", "/jf", 1).await;
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let playing = play(&store, ItemRef::of(&shared(&store))).await;
    playing.started(0.0, false);
    let first = playing.stream();
    let pick = |audio, subtitle, burn_in| TrackPick {
        audio: Some(audio),
        subtitle,
        burn_in,
    };
    let asked = || a.saw("/PlaybackInfo");

    // The subtitle inside the file, one next to it, and none.
    for subtitle in [Some(3), Some(0), None] {
        let stream = playing.pick(pick(1, subtitle, false), 50.0).await.unwrap();
        assert_eq!(
            (stream.url.as_str(), stream.subtitle),
            (first.url.as_str(), subtitle)
        );
    }
    assert_eq!(asked(), 1);

    // Another sound: the server decides, and says the file will do.
    let stream = playing.pick(pick(2, Some(3), false), 60.0).await.unwrap();
    assert_eq!(
        (stream.url.as_str(), stream.audio, asked()),
        (first.url.as_str(), Some(2), 2)
    );
    assert_eq!(a.saw("ActiveEncodings"), 0);

    // Subtitles drawn into the picture, then back to the player's own.
    let burned = playing.pick(pick(2, Some(3), true), 70.0).await.unwrap();
    assert_eq!((burned.method, asked()), (PlayMethod::Transcode, 3));
    assert!(
        burned.url.starts_with(&format!("{}/videos/", a.url)),
        "{}",
        burned.url
    );
    assert!(!burned.url.contains("ApiKey"));
    let body = a.sent("/PlaybackInfo").pop().unwrap();
    assert_eq!(body["DeviceProfile"]["SubtitleProfiles"], json!([]));
    assert_eq!(body["StartTimeTicks"], 700_000_000);
    let stream = playing.pick(pick(2, Some(3), false), 80.0).await.unwrap();
    assert_eq!((stream.method, asked()), (PlayMethod::DirectPlay, 4));

    // The file doesn't play after all. From then on it is always converted.
    let stream = playing.convert(90.0).await.unwrap().unwrap();
    assert_eq!(stream.method, PlayMethod::Transcode);
    assert!(
        playing.convert(90.0).await.unwrap().is_none(),
        "there is nothing left to try"
    );
    playing.pick(pick(1, None, false), 95.0).await.unwrap();
    assert_eq!(
        a.sent("/PlaybackInfo").pop().unwrap()["EnableDirectPlay"],
        false
    );

    playing.progress(96.0, false, "timeupdate");
    playing.stop(97.0, 7200.0, false, false).await;
    let said = a.sent("/Progress").pop().unwrap();
    assert_eq!(said["PlaySessionId"], format!("session-{}", asked()));
    assert_eq!(
        (
            &said["PlayMethod"],
            &said["AudioStreamIndex"],
            &said["SubtitleStreamIndex"]
        ),
        (&json!("Transcode"), &json!(1), &json!(-1))
    );
    assert_eq!(a.saw("ActiveEncodings"), 2, "each stream that was replaced");
}

#[tokio::test]
async fn a_film_plays_without_subtitles_that_nobody_can_draw() {
    let a = Fake::start("a", "", 1).await;
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let mut prefs = store.media_prefs();
    prefs.default_subtitle_mode = "always".into();
    prefs.preferred_subtitle_language = "eng".into();
    store.set_media_prefs(&prefs).unwrap();
    let film = ItemRef::of(&shared(&store));

    let playing = play(&store, film.clone()).await;
    assert_eq!(playing.stream().subtitle, Some(0));
    assert!(!playing.without_subtitle());

    a.no_drawing.store(true, Ordering::Relaxed);
    let playing = play(&store, film.clone()).await;
    assert_eq!(playing.stream().method, PlayMethod::DirectPlay);
    assert_eq!(playing.stream().subtitle, None);
    assert!(playing.without_subtitle());

    // Other trouble isn't the subtitles' fault.
    a.set(&[("/PlaybackInfo", Rule::Status("500 Internal Server Error"))]);
    let asked = a.saw("/PlaybackInfo");
    assert!(
        store
            .play(&request(&store, film, None), caps())
            .await
            .is_err()
    );
    assert_eq!(a.saw("/PlaybackInfo"), asked + 1);
}

#[tokio::test]
async fn a_dub_file_plays_joined_by_the_server_or_else_the_sound_inside() {
    let a = Fake::start("a", "", 1).await;
    a.dub.store(true, Ordering::Relaxed);
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let mut prefs = store.media_prefs();
    prefs.preferred_audio_language = "ukr".into();
    store.set_media_prefs(&prefs).unwrap();
    let film = ItemRef::of(&shared(&store));

    let playing = play(&store, film.clone()).await;
    assert_eq!(playing.stream().method, PlayMethod::Transcode);
    assert_eq!(playing.stream().audio, Some(5));
    assert!(!playing.without_audio_file());

    // The server won't for this account, which still gets the film.
    a.no_converting.store(true, Ordering::Relaxed);
    let asked = a.saw("/PlaybackInfo");
    let playing = play(&store, film).await;
    assert_eq!(playing.stream().method, PlayMethod::DirectPlay);
    assert_eq!(playing.stream().audio, Some(1));
    assert!(playing.without_audio_file());
    assert!(!playing.without_subtitle());
    let tried: Vec<_> = a.sent("/PlaybackInfo")[asked..]
        .iter()
        .map(|body| body["AudioStreamIndex"].clone())
        .collect();
    assert_eq!(tried, [json!(5), json!(1)]);
}

#[tokio::test]
async fn an_episode_leads_to_the_next_one_across_seasons() {
    let a = Fake::start("a", "", 0).await;
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let show = store.with_library(|lib| ItemRef::of(&lib.shows[0]));

    // A show plays the episode its server recommends.
    let playing = play(&store, show).await;
    assert_eq!(playing.item().id, "a-s1e2");
    assert!(playing.next().is_none());
    playing.load_chapters().await;
    let pictures = playing.load_extras().await.unwrap();
    let sheet = format!(
        "{}/Videos/a-s1e2/Trickplay/320/2.jpg?MediaSourceId=src-a-s1e2",
        a.url
    );
    assert_eq!(playing.picture_sheet_url(&pictures, 2), sheet);
    // The server's own mark counts, not the chapter from 0:00.
    assert_eq!(playing.moment(5.0, 1400.0, true).cue, None);
    let skip = playing.moment(20.0, 1400.0, true).cue;
    assert!(
        matches!(
            skip,
            Some(Cue::Skip {
                to_secs: 90.0,
                fresh: true,
                ..
            })
        ),
        "{skip:?}"
    );
    assert_eq!(playing.chapters()[2].name, "Ending Credits");
    assert_eq!(playing.next().unwrap().id, "a-s2e1");
    // The server knows only of the intro. The credits come from the chapters.
    assert_eq!(playing.moment(6499.0, 7200.0, true).cue, None);
    let end = playing.moment(6501.0, 7200.0, true).cue;
    assert!(
        matches!(end, Some(Cue::UpNext { starts_in: Some(_) })),
        "{end:?}"
    );
    assert!(playing.goes_on());

    let after = playing.play_next().await.unwrap();
    assert_eq!(after.item().id, "a-s2e1");
    after.load_extras().await;
    assert!(after.next().is_none(), "the last one");
    assert!(!after.goes_on());
    playing.stay();
    assert!(!playing.goes_on());
}

#[tokio::test]
async fn the_rows_can_still_be_played_from_after_a_film() {
    let a = Fake::start("a", "", 0).await;
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let (film, episode) = store.with_library(|l| {
        let first = |row: &[MediaItem]| ItemRef::of(&row[0]);
        (first(&l.continue_watching), first(&l.next_up))
    });

    let playing = play(&store, film.clone()).await;
    playing.started(600.0, false);
    let asked = a.saw("/Shows/NextUp");
    playing.stop(700.0, 7200.0, false, false).await;
    until_store(&store, &mut events, |_| a.saw("/Shows/NextUp") > asked).await;

    // Only this row has the episode, and it was loaded again.
    assert_eq!(
        store.with_library(|l| ItemRef::of(&l.next_up[0])).server_id,
        episode.server_id
    );
    play(&store, episode).await;
    play(&store, film).await;
}

#[tokio::test]
async fn a_sign_in_that_expires_when_playing_is_noticed() {
    let a = Fake::start("a", "", 1).await;
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    a.set(&[("/PlaybackInfo", REFUSED), ("/Users/Me", REFUSED)]);
    let request = request(&store, ItemRef::of(&shared(&store)), None);
    assert!(store.play(&request, caps()).await.is_err());
    until(&mut events, |e| {
        (*e == StoreEvent::SessionExpired).then_some(())
    })
    .await;
}

impl LibraryStore {
    /// The fake lists the film on Continue Watching at ten minutes, but its library entry doesn't
    /// say so. Real servers agree with themselves.
    async fn reload_until_resumable(&self, server_id: &str) {
        self.update(|st, events| {
            let resume = UserChange::Progress(600);
            st.apply(server_id, "a-arrival", resume, events);
        });
    }
}

/// Where the server has the film, in seconds.
fn left_at(server: &Fake) -> Option<i64> {
    server.left_at.lock().unwrap().get("a-arrival").copied()
}

#[tokio::test]
async fn a_film_left_in_its_first_minutes_goes_on_from_there() {
    let a = Fake::start("a", "", 0).await;
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let playing = play(&store, ItemRef::of(&shared(&store))).await;
    playing.started(0.0, false);
    playing.stop(300.0, 7200.0, false, false).await;
    assert_eq!(left_at(&a), Some(300));

    // Less than a minute isn't worth coming back to.
    let playing = play(&store, ItemRef::of(&shared(&store))).await;
    playing.started(0.0, false);
    playing.stop(40.0, 7200.0, false, false).await;
    assert_eq!(left_at(&a), Some(0));
}

#[tokio::test]
async fn a_film_that_played_when_the_app_was_ended_is_not_lost() {
    let a = Fake::start("a", "", 0).await;
    let cache = Arc::new(memory_cache());
    let saved = || {
        let conn = cache.db_lock();
        let all = "SELECT COALESCE(GROUP_CONCAT(note), 'nothing') FROM progress";
        conn.query_row(all, [], |row| row.get::<_, String>(0))
            .unwrap()
    };
    let wait_for = async |what: &str| {
        for _ in 0..200 {
            if saved().contains(what) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("{what} isn't in {}", saved());
    };
    {
        let (store, mut events) = store_with(cache.clone());
        sign_in(&store, &a, false).await;
        until_store(&store, &mut events, loaded).await;
        let playing = play(&store, ItemRef::of(&shared(&store))).await;
        playing.started(0.0, false);
        playing.progress(300.0, false, "timeupdate");
        wait_for("300").await;
    }
    assert_eq!(a.saw("Playing/Stopped"), 0);
    let resumes = a.saw("/Items/Resume");
    let (store, mut events) = store_with(cache.clone());
    store.refresh();
    until_store(&store, &mut events, loaded).await;
    assert_eq!((left_at(&a), a.saw("Playing/Stopped")), (Some(300), 1));
    assert_eq!(a.sent("/Stopped")[0]["PlaySessionId"], "session-1");
    let seen = a.seen.lock().unwrap().clone();
    let told = seen.iter().position(|l| l.contains("/Stopped")).unwrap();
    let listed = seen.iter().rposition(|l| l.contains("/Items/Resume"));
    assert!(a.saw("/Items/Resume") > resumes && listed.unwrap() > told);
    wait_for("nothing").await;
}

/// Waits until `count` conversions were ended. Those nobody took over are ended in the background.
async fn ended(server: &Fake, count: usize) {
    for _ in 0..200 {
        if server.saw("DELETE /Videos/ActiveEncodings") >= count {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(server.saw("DELETE /Videos/ActiveEncodings"), count);
}

/// The desktop drops a playback that never loaded when it plays the download instead.
#[tokio::test]
async fn a_playback_that_is_dropped_unstarted_only_ends_its_stream() {
    let a = Fake::start("a", "", 1).await;
    let meta = PlaybackReportMeta {
        play_method: PlayMethod::Transcode,
        ..PlaybackReportMeta::new("a-arrival", None)
    };
    assert_eq!(meta.policy, ReporterPolicy::DesktopLegacy);
    let jf = Arc::new(JellyfinService::new());
    let handle = tokio::runtime::Handle::current();
    let url = a.url.clone();
    let reporter =
        PlaybackSessionReporter::spawn_with_handle(jf, url, "tok-a".into(), meta, 300.0, handle);
    drop(reporter);
    ended(&a, 1).await;
    assert_eq!(a.saw("Sessions/Playing"), 0);
}

const FIVE: Option<u32> = Some(5_000_000);

#[tokio::test]
async fn a_limit_is_kept_until_the_original_is_wanted_again() {
    let a = Fake::start("a", "/jf", 0).await;
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let show = store.with_library(|lib| ItemRef::of(&lib.shows[0]));
    let playing = play(&store, show).await;
    playing.load_extras().await;
    assert_eq!(playing.stream().method, PlayMethod::DirectPlay);
    assert_eq!((playing.limited(), a.saw(".ts")), (None, 0));
    playing.started(0.0, false);

    let stream = playing.set_quality(FIVE, 50.0).await.unwrap();
    assert_eq!(stream.method, PlayMethod::Transcode);
    assert_eq!((playing.limited(), playing.take_news()), (FIVE, None));
    let asked = a.sent("/PlaybackInfo").pop().unwrap();
    assert_eq!(asked["DeviceProfile"]["MaxStreamingBitrate"], 5_000_000);
    assert_eq!(a.saw("1.ts"), 1, "it was seen to work from there");
    assert_eq!(a.saw("ApiKey"), 0, "the sign-in is in no address");

    // Another sound within the limit replaces the conversion.
    let pick = TrackPick {
        audio: Some(2),
        ..playing.tracks()
    };
    playing.pick(pick, 60.0).await.unwrap();
    assert_eq!((playing.limited(), playing.tracks().audio), (FIVE, Some(2)));
    ended(&a, 1).await;

    // The episode after it is limited too, and the settings stay as they are.
    let next = playing.play_next().await.unwrap();
    assert_eq!(next.limited(), FIVE);
    next.stop(0.0, 0.0, false, false).await;
    assert_eq!(store.media_prefs().max_bitrate, None);
    ended(&a, 2).await;

    let stream = playing.set_quality(None, 70.0).await.unwrap();
    assert_eq!(
        (stream.method, playing.limited()),
        (PlayMethod::DirectPlay, None)
    );
    ended(&a, 3).await;
    playing.stop(80.0, 7200.0, false, false).await;
    let stopped = a.sent("/Stopped").pop().unwrap();
    assert_eq!(stopped["PlaySessionId"], stream.play_session_id.as_str());
}

#[tokio::test]
async fn whatever_becomes_of_the_limit_the_film_plays() {
    type Case = (&'static str, fn(&Fake), &'static str, usize);
    let cases: [Case; 4] = [
        // It would get the full size from the server while being told otherwise.
        (
            "not allowed",
            |a| a.no_video_converting.store(true, Ordering::Relaxed),
            "doesn't let your account",
            0,
        ),
        (
            "no address",
            |a| a.no_converting.store(true, Ordering::Relaxed),
            "couldn't convert",
            0,
        ),
        (
            "no video",
            |a| a.set(&[(".ts", Rule::Status("500 Internal Server Error"))]),
            "couldn't convert",
            1,
        ),
        (
            "no playlist",
            |a| a.set(&[("master.m3u8", Rule::Drop)]),
            "couldn't convert",
            1,
        ),
    ];
    for (name, prepare, told, conversions) in cases {
        let a = Fake::start("a", "", 1).await;
        let (store, mut events) = new_store();
        sign_in(&store, &a, false).await;
        until_store(&store, &mut events, loaded).await;
        let mut prefs = store.media_prefs();
        prefs.max_bitrate = FIVE;
        store.set_media_prefs(&prefs).unwrap();
        prepare(&a);
        let playing = play(&store, ItemRef::of(&shared(&store))).await;
        assert_eq!(playing.stream().method, PlayMethod::DirectPlay, "{name}");
        assert_eq!(playing.limited(), None, "{name}");
        let news = playing.take_news().unwrap_or_default();
        assert!(news.contains(told), "{name}: {news}");
        assert_eq!(playing.take_news(), None, "{name}: said once");
        ended(&a, conversions).await;
        // It isn't tried again with each change of track.
        let asked = a.saw("/PlaybackInfo");
        let pick = TrackPick {
            audio: Some(2),
            ..playing.tracks()
        };
        playing.pick(pick, 60.0).await.unwrap();
        assert_eq!(a.saw("/PlaybackInfo"), asked + 1, "{name}");
    }
}

#[tokio::test]
async fn a_limited_stream_that_breaks_off_goes_on_as_the_original() {
    let a = Fake::start("a", "", 1).await;
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let playing = play(&store, ItemRef::of(&shared(&store))).await;
    playing.started(0.0, false);
    assert!(
        playing.give_up_limit(1.0).await.unwrap().is_none(),
        "nothing to give up"
    );

    for error in [false, true] {
        playing.set_quality(FIVE, 50.0).await.unwrap();
        let other = match error {
            true => playing.convert(60.0).await,
            false => playing.give_up_limit(60.0).await,
        };
        assert_eq!(other.unwrap().unwrap().method, PlayMethod::DirectPlay);
        assert!(playing.take_news().is_some() && playing.limited().is_none());
    }
    ended(&a, 2).await;

    // Playback stops while the server is asked: the answer's conversion is ended.
    let gate = Arc::new(tokio::sync::Notify::new());
    a.set(&[("1.ts", Rule::Hold(gate.clone()))]);
    let change = playing.set_quality(FIVE, 70.0);
    let stop = async {
        while a.saw("1.ts") < 3 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        playing.stop(70.0, 7200.0, false, false).await;
        gate.notify_one();
    };
    let before = playing.stream().play_session_id;
    let _ = tokio::join!(change, stop);
    ended(&a, 3).await;
    let stopped = a.sent("/Stopped").pop().unwrap();
    assert_eq!(stopped["PlaySessionId"], before.as_str());
}

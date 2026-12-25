//! Remote control as the store sees it: being controlled, and finding devices and sending to them.

use super::*;
use crate::remote::RemoteCapabilities;
use crate::store::{PlayRequest, Refusal, RemoteDevice, TitleAt, TrackPick};

const HOME: &str = "Your phone can now control CrustyFin here. You can turn this off in Settings.";

fn controllable(store: &LibraryStore) {
    let capabilities = RemoteCapabilities {
        plays_video: true,
        ..Default::default()
    };
    store.start_remote(capabilities, |_| {}, |_| {});
}

async fn until_true(what: &str, ready: impl Fn() -> bool) {
    for _ in 0..500 {
        if ready() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{what} never happened");
}

fn sessions_on(fake: &Fake, sessions: Value) {
    *fake.sessions.lock().unwrap() = sessions;
}

/// What a server says about the PC.
fn pc(key: &str, playing: Option<&str>) -> Value {
    let client = &crate::platform().identity.client;
    json!({
        "Id": format!("session-{key}"), "UserId": format!("u-{key}"), "Client": client,
        "DeviceId": "pc", "DeviceName": "Büro", "PlayableMediaTypes": ["Video"],
        "SupportedCommands": ["PlayState", "SetVolume"],
        "NowPlayingItem": playing.map(|id| json!({ "Id": id, "Name": "Arrival", "Type": "Movie", "MediaType": "Video" })),
        "PlayState": { "PositionTicks": 50_000_000, "CanSeek": true },
    })
}

fn request(store: &LibraryStore, item: ItemRef, source: Option<SourceKey>) -> PlayRequest {
    PlayRequest {
        item,
        source,
        generation: store.generation(),
        from_start: false,
    }
}

async fn the_pc(store: &LibraryStore) -> RemoteDevice {
    let mut found = store.remote_devices().await;
    assert_eq!(found.devices.len(), 1);
    found.devices.remove(0)
}

#[tokio::test]
async fn a_link_that_is_refused_asks_for_a_new_sign_in() {
    let a = Fake::start("a", "", 1).await;
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    a.set(&[
        ("/socket", Rule::Status("403 Forbidden")),
        ("/Users/Me", REFUSED),
    ]);
    controllable(&store);
    until(&mut events, |e| {
        (*e == StoreEvent::SessionExpired).then_some(())
    })
    .await;
}

#[tokio::test]
async fn it_can_only_be_controlled_on_screen_and_with_the_setting_on() {
    // This server answers the socket with something else, as a proxy might.
    let a = Fake::start("a", "", 1).await;
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    assert!(store.remote_control(), "on until someone turns it off");
    controllable(&store);
    let blocked = |s: &LibraryStore| s.remote_blocked() == ["Server a"];
    until_store(&store, &mut events, blocked).await;

    let told = || a.sent("/Sessions/Capabilities/Full").len();
    let before = told();
    store.set_foreground(false);
    assert!(store.remote_blocked().is_empty());
    store.set_foreground(true);
    until_true("a new link", || a.saw("/socket") == 2).await;
    assert_eq!(told(), before + 1);

    store.set_remote_control(false).unwrap();
    until_true("saying goodbye", || told() == before + 2).await;
    let last = a.sent("/Sessions/Capabilities/Full").pop().unwrap();
    assert_eq!(last["SupportsMediaControl"], false);
    store.set_foreground(true);
    store.check_servers(true);
    assert!(!store.remote_control() && store.remote_blocked().is_empty());
    assert_eq!(a.saw("/socket"), 2);
    let said = std::iter::from_fn(|| events.try_recv().ok());
    let introduced =
        |e: StoreEvent| matches!(e, StoreEvent::Toast { message, .. } if message == HOME);
    assert!(!said.into_iter().any(introduced), "nobody could control it");
}

/// Let the devices `fake` lists do what they are told, as CrustyFin does. `starts` says whether
/// one starts the title it is sent.
fn devices_obey(fake: &Fake, starts: impl Fn(&str) -> bool + Send + 'static) {
    let mut reports = 0;
    let react = move |path: &str, sessions: &mut Value| {
        let sessions = sessions.as_array_mut().unwrap();
        let Some(session) = sessions
            .iter_mut()
            .find(|s| path.starts_with(&format!("/Sessions/{}/", s["Id"].as_str().unwrap())))
        else {
            return;
        };
        let (route, query) = path.split_once('?').unwrap_or((path, ""));
        let asked = |name: &str| {
            let mut pairs = query.split('&').filter_map(|p| p.split_once('='));
            pairs.find(|(key, _)| *key == name).map(|(_, value)| value)
        };
        match route.rsplit('/').next().unwrap() {
            "Playing" if starts(session["DeviceId"].as_str().unwrap()) => {
                let at: i64 = asked("startPositionTicks").unwrap().parse().unwrap();
                session["NowPlayingItem"] = json!({
                    "Id": asked("itemIds"), "Name": "Arrival", "Type": "Movie", "MediaType": "Video",
                });
                session["PlayState"] = json!({ "PositionTicks": at, "CanSeek": true });
            }
            "Pause" => session["PlayState"]["IsPaused"] = true.into(),
            // This one doesn't change when it last reported.
            "Stop" => return session["NowPlayingItem"] = Value::Null,
            _ => return,
        }
        reports += 1;
        session["LastPlaybackCheckIn"] = format!("2026-12-25T10:00:{reports:02}Z").into();
    };
    *fake.reacts.lock().unwrap() = Some(Box::new(react));
}

/// The same device or another one, under its own session.
fn device(id: &str, mut session: Value) -> Value {
    session["Id"] = format!("session-{id}").into();
    session["DeviceId"] = id.into();
    session["DeviceName"] = id.to_uppercase().into();
    session
}

fn playing_on(fake: &Fake, id: &str) -> Option<String> {
    let sessions = fake.sessions.lock().unwrap();
    let mut sessions = sessions.as_array().unwrap().iter();
    let session = sessions.find(|s| s["DeviceId"] == id)?;
    session["NowPlayingItem"]["Id"].as_str().map(str::to_owned)
}

#[tokio::test]
async fn a_title_is_sent_from_a_server_the_device_is_on() {
    let (a, b) = (
        Fake::start("a", "", 1).await,
        Fake::start("b", "/jf", 1).await,
    );
    let (store, _events, [first, second]) = unified(&a, &b).await;
    sessions_on(&b, json!([pc("b", None)]));
    devices_obey(&b, |_| true);
    let device = the_pc(&store).await;
    assert_eq!((device.name.as_str(), device.sessions.len()), ("Büro", 1));

    // Opened on the first server, in its version. The PC knows only the second.
    let film = shared(&store);
    let on_a = film.media_sources.as_ref().unwrap()[0].key();
    assert_eq!(on_a.server_id.as_ref(), Some(&first));
    let wanted = request(&store, copy_on(&film, &first), Some(on_a));
    assert_eq!(store.remote_refusal(&device, &wanted.item), None);
    assert!(store.remote_play(&wanted, "pc").await.unwrap());
    let play = "POST /Sessions/session-b/Playing?playCommand=PlayNow&itemIds=b-arrival&startPositionTicks=0&mediaSourceId=src-b-arrival";
    assert_eq!(b.saw(play), 1);

    // "Best quality only" left the file on the second server out of the list.
    store.update(|st, _| {
        for film in &mut st.lib.movies {
            let files = film.media_sources.iter_mut();
            files.for_each(|all| all.retain(|s| s.origin_server_id.as_ref() == Some(&first)));
        }
    });
    assert!(store.remote_play(&wanted, "pc").await.unwrap());
    assert_eq!(b.saw(play), 2);
    // The one found there goes on where the title was left, and still knows the first.
    let mut left = shared(&store);
    left.playback_position_seconds = Some(300);
    let pool = store.pool().0.only(|server| server == second);
    let found = store.with_file(left, &pool).await.unwrap();
    assert_eq!(found.merged_origins.len(), 2);
    let choice = store.choose_file(found, None, &pool).unwrap();
    assert_eq!(
        (choice.item.id.as_str(), choice.start_secs),
        ("b-arrival", 300.0)
    );

    // A show goes on with an episode that is there.
    let show = store.with_library(|lib| ItemRef::of(&lib.shows[0]));
    let show = request(&store, show, None);
    assert!(store.remote_play(&show, "pc").await.unwrap());
    assert_eq!(playing_on(&b, "pc").as_deref(), Some("b-s1e2"));

    // A film only the first server has.
    let film = store.with_library(|lib| {
        let own = |m: &&MediaItem| m.id == "a-0";
        ItemRef::of(lib.movies.iter().find(own).unwrap())
    });
    assert_eq!(
        store.remote_refusal(&device, &film),
        Some(Refusal::NotOnItsServers)
    );
    let only_a = request(&store, film, None);
    assert!(store.remote_play(&only_a, "pc").await.is_err());
    assert_eq!(a.saw("/Playing"), 0);

    // While another player is open there, nothing is sent.
    let mut busy = pc("b", None);
    busy["PlayableMediaTypes"] = json!([]);
    sessions_on(&b, json!([busy]));
    let device = the_pc(&store).await;
    assert_eq!(
        store.remote_refusal(&device, &wanted.item),
        Some(Refusal::CantPlayNow)
    );
    let sent = b.saw("/Playing?");
    let refused = store.remote_play(&wanted, "pc").await.unwrap_err();
    assert_eq!(refused.to_string(), "Büro can't play it right now");
    assert_eq!(b.saw("/Playing?"), sent);
    assert!(store.remote_play(&wanted, "gone").await.is_err());
}

#[tokio::test]
async fn how_far_a_title_got_elsewhere_shows_here() {
    let a = Fake::start("a", "", 1).await;
    let (store, mut events) = new_store();
    let server = sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let place = || shared(&store).playback_position_seconds;
    store.update(|st, events| {
        let old = crate::library::UserChange::Progress(300);
        st.apply(&server, "a-arrival", old, events);
    });
    assert_eq!(place(), Some(300));
    let rows = a.saw("/Items/Resume");
    store.remote_ended(&copy_on(&shared(&store), &server)).await;
    assert_eq!((place(), a.saw("/Items/Resume")), (Some(0), rows + 1));
}

#[tokio::test]
async fn a_sent_title_starts_or_is_called_off() {
    let a = Fake::start("a", "", 2).await;
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let film = |id: &str| {
        let find = |lib: &MergedLibrary| {
            let mut movies = lib.movies.iter();
            ItemRef::of(movies.find(|m| m.id == id).unwrap())
        };
        request(&store, store.with_library(find), None)
    };
    let stops = || a.saw("/sessions/tv/playing/stop") + a.saw("/Sessions/session-tv/Playing/Stop");
    sessions_on(&a, json!([device("tv", pc("a", Some("a-1")))]));
    devices_obey(&a, |_| false);

    // It only reports what it had open. That one is left alone.
    let late = store.remote_play(&film("a-0"), "tv").await.unwrap_err();
    assert_eq!(late.to_string(), "TV didn't start it");
    assert_eq!((stops(), playing_on(&a, "tv").as_deref()), (0, Some("a-1")));

    // The same film again, from the start: that it still plays elsewhere in it says nothing.
    let mut elsewhere = device("tv", pc("a", Some("a-1")));
    elsewhere["PlayState"]["PositionTicks"] = json!(40_000_000_000_i64);
    sessions_on(&a, json!([elsewhere]));
    assert!(store.remote_play(&film("a-1"), "tv").await.is_err());
    assert_eq!((stops(), playing_on(&a, "tv").as_deref()), (0, Some("a-1")));

    // Nothing is open there. It isn't to start later, when nobody waits for it any more.
    sessions_on(&a, json!([device("tv", pc("a", None))]));
    assert!(store.remote_play(&film("a-0"), "tv").await.is_err());
    assert_eq!(stops(), 1);

    // Called off by hand.
    let (waiting, calls) = (store.clone(), a.saw("/Playing?"));
    let first = film("a-0");
    let task = tokio::spawn(async move { waiting.remote_play(&first, "tv").await });
    until_true("sending it", || a.saw("/Playing?") == calls + 1).await;
    store.call_off_hand_over();
    assert!(!task.await.unwrap().unwrap());
    assert_eq!(stops(), 2);

    // Called off by a newer one, which starts after the stop.
    let (waiting, first) = (store.clone(), film("a-0"));
    let task = tokio::spawn(async move { waiting.remote_play(&first, "tv").await });
    until_true("sending it", || a.saw("/Playing?") == calls + 2).await;
    devices_obey(&a, |_| true);
    assert!(store.remote_play(&film("a-1"), "tv").await.unwrap());
    assert!(!task.await.unwrap().unwrap());
    assert_eq!((stops(), playing_on(&a, "tv").as_deref()), (3, Some("a-1")));
}

#[tokio::test]
async fn what_plays_moves_from_one_device_to_another() {
    let a = Fake::start("a", "", 2).await;
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let start = |tv: Option<&str>| {
        let mut playing = pc("a", Some("a-arrival"));
        playing["PlayState"] = json!({
            "PositionTicks": 12_000_000_000_i64, "MediaSourceId": "src-a-arrival",
            "AudioStreamIndex": 2, "SubtitleStreamIndex": -1,
        });
        let playing = json!([device("pc", playing), device("tv", pc("a", tv))]);
        sessions_on(&a, playing);
    };
    let paused = || a.sessions.lock().unwrap()[0]["PlayState"]["IsPaused"] == true;
    let now = |id| playing_on(&a, id);

    // With its version and tracks. The old one stops at the end.
    start(None);
    devices_obey(&a, |_| true);
    assert!(store.remote_move("pc", "tv").await.unwrap());
    let play = "/session-tv/Playing?playCommand=PlayNow&itemIds=a-arrival&startPositionTicks=12000000000&mediaSourceId=src-a-arrival&audioStreamIndex=2&subtitleStreamIndex=-1";
    assert_eq!(a.saw(play), 1);
    assert_eq!((now("pc"), now("tv").as_deref()), (None, Some("a-arrival")));

    // The new one doesn't start it: the old one keeps it, paused. What the new one had is left alone.
    start(Some("a-0"));
    devices_obey(&a, |_| false);
    let failed = store.remote_move("pc", "tv").await.unwrap_err();
    assert_eq!(failed.to_string(), "TV didn't start it");
    assert_eq!((now("pc").as_deref(), paused()), (Some("a-arrival"), true));
    assert_eq!(now("tv").as_deref(), Some("a-0"));
    // It has nothing open, so it is told to forget the title.
    start(None);
    let stops = a.saw("/session-tv/Playing/Stop");
    assert!(store.remote_move("pc", "tv").await.is_err());
    assert_eq!(a.saw("/session-tv/Playing/Stop"), stops + 1);

    // Called off while the new one is starting it.
    start(None);
    let (moving, sent) = (store.clone(), a.saw("/session-tv/Playing?"));
    let task = tokio::spawn(async move { moving.remote_move("pc", "tv").await });
    until_true("sending it", || a.saw("/session-tv/Playing?") == sent + 1).await;
    store.call_off_hand_over();
    assert!(!task.await.unwrap().unwrap());
    assert_eq!(a.saw("/session-tv/Playing/Stop"), stops + 2);
    assert_eq!((now("pc").as_deref(), paused()), (Some("a-arrival"), true));

    // The old one doesn't pause, or has something else open by then: nothing is sent.
    let sent = a.saw("/session-tv/Playing?");
    start(None);
    *a.reacts.lock().unwrap() = None;
    let failed = store.remote_move("pc", "tv").await.unwrap_err();
    assert_eq!(failed.to_string(), "PC didn't respond");
    *a.reacts.lock().unwrap() = Some(Box::new(|_, sessions| {
        sessions[0]["NowPlayingItem"]["Id"] = "a-1".into();
    }));
    let failed = store.remote_move("pc", "tv").await.unwrap_err();
    assert_eq!(failed.to_string(), "Something else is playing there by now");
    assert_eq!(a.saw("/session-tv/Playing?"), sent);

    // Someone goes on with it on the old one meanwhile, or it can't be asked any more.
    start(None);
    let stops = a.saw("/session-pc/Playing/Stop");
    let mut obey = {
        devices_obey(&a, |_| true);
        a.reacts.lock().unwrap().take().unwrap()
    };
    *a.reacts.lock().unwrap() = Some(Box::new(move |path, sessions| {
        obey(path, sessions);
        if path.contains("/session-tv/Playing?") {
            sessions[0]["PlayState"]["IsPaused"] = false.into();
        }
    }));
    assert!(store.remote_move("pc", "tv").await.unwrap());
    assert_eq!(a.saw("/session-pc/Playing/Stop"), stops);
    assert_eq!(now("pc").as_deref(), Some("a-arrival"));

    // The old one is gone by then, which is as good as stopped.
    start(None);
    while events.try_recv().is_ok() {}
    let mut obey = {
        devices_obey(&a, |_| true);
        a.reacts.lock().unwrap().take().unwrap()
    };
    *a.reacts.lock().unwrap() = Some(Box::new(move |path, sessions| {
        obey(path, sessions);
        if path.contains("/session-tv/Playing?") {
            sessions.as_array_mut().unwrap().remove(0);
        }
    }));
    assert!(store.remote_move("pc", "tv").await.unwrap());
    assert_eq!(a.saw("/session-pc/Playing/Stop"), stops);
    let toasts = std::iter::from_fn(|| events.try_recv().ok());
    assert_eq!(
        toasts
            .filter(|e| matches!(e, StoreEvent::Toast { .. }))
            .count(),
        0
    );

    // The old one doesn't stop. The new one plays all the same, and that is said.
    start(None);
    devices_obey(&a, |_| true);
    while events.try_recv().is_ok() {}
    a.set(&[(
        "/session-pc/Playing/Stop",
        Rule::Status("500 Internal Server Error"),
    )]);
    assert!(store.remote_move("pc", "tv").await.unwrap());
    assert_eq!(toast(&mut events).await.0, "PC didn't respond");
}

#[tokio::test]
async fn a_device_on_two_servers_is_one() {
    let (a, b) = (Fake::start("a", "", 1).await, Fake::start("b", "", 1).await);
    let (store, _events, [_, second]) = unified(&a, &b).await;
    let mut stranger = pc("a", None);
    stranger["UserId"] = "ffeeddccbbaa99887766554433221100".into();
    stranger["DeviceId"] = "theirs".into();
    sessions_on(&a, json!([pc("a", None), stranger]));
    sessions_on(&b, json!([pc("b", Some("b-arrival"))]));
    let device = the_pc(&store).await;
    assert_eq!(device.sessions.len(), 2);
    let playing = device.playing().unwrap();
    assert_eq!(playing.server_id, second);
    let film = &playing.playing.as_ref().unwrap().item;
    assert_eq!(ItemRef::of(film).server_id, second, "its pictures load");

    let asked = a.saw("GET /Sessions?");
    let one = store.remote_device("pc", Some(&second)).await;
    assert_eq!(one.devices[0].sessions.len(), 1);
    assert_eq!(a.saw("GET /Sessions?"), asked);
    a.set(&[("/Sessions", Rule::Status("500 Internal Server Error"))]);
    let all = store.remote_device("pc", None).await;
    assert!(all.incomplete, "it may still be there");
}

#[tokio::test]
async fn playback_moves_to_a_device_and_back() {
    let (a, b) = (Fake::start("a", "", 1).await, Fake::start("b", "", 1).await);
    let (store, _events, [first, _]) = unified(&a, &b).await;
    let film = shared(&store);
    let playing = store
        .play(&request(&store, copy_on(&film, &first), None), play::caps())
        .await
        .unwrap();
    let pick = TrackPick {
        audio: Some(1),
        subtitle: Some(3),
        burn_in: false,
    };
    playing.pick(pick, 0.0).await.unwrap();

    // The same server: the same file and tracks.
    sessions_on(&a, json!([pc("a", None)]));
    devices_obey(&a, |_| true);
    assert!(playing.hand_over("pc", 754.5).await.unwrap());
    let play = "itemIds=a-arrival&startPositionTicks=7545000000&mediaSourceId=src-a-arrival&audioStreamIndex=1&subtitleStreamIndex=3";
    assert_eq!(a.saw(play), 1);

    // Another server: only the position is worth anything there.
    sessions_on(&a, json!([]));
    sessions_on(&b, json!([pc("b", None)]));
    devices_obey(&b, |_| true);
    assert!(playing.hand_over("pc", 754.5).await.unwrap());
    let play = "itemIds=b-arrival&startPositionTicks=7545000000&mediaSourceId=src-b-arrival";
    assert_eq!(b.saw(play), 1);
    assert_eq!(b.saw("StreamIndex"), 0);

    // And back here, though no screen opened it. The device stops.
    let here = store
        .remote_take("pc", play::caps())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (here.start_secs(), here.item().id.as_str()),
        (754.5, "b-arrival")
    );
    assert_eq!(playing_on(&b, "pc"), None);
    assert!(store.remote_take("pc", play::caps()).await.is_err());
}

#[tokio::test]
async fn a_title_that_no_screen_opened_plays_as_it_was_asked_for() {
    let (a, b) = (Fake::start("a", "", 1).await, Fake::start("b", "", 1).await);
    let (store, _events, [_, second]) = unified(&a, &b).await;
    let title = TitleAt {
        server_id: second,
        item_id: "b-arrival".into(),
        start_secs: 1200.0,
        source_id: Some("src-b-arrival".into()),
        audio: Some(2),
        subtitle: Some(Some(3)),
    };
    let here = store.play_by_id(&title, play::caps()).await.unwrap();
    assert_eq!(
        (here.start_secs(), here.item().id.as_str()),
        (1200.0, "b-arrival")
    );
    let tracks = here.tracks();
    assert_eq!((tracks.audio, tracks.subtitle), (Some(2), Some(3)));
    here.started(1200.0, false);
    here.stop(7100.0, 7200.0, true, false).await;
    assert_eq!(
        a.saw("POST /Users/u-a/PlayedItems/a-arrival"),
        1,
        "both copies"
    );

    // Tracks of a version that isn't there, or that aren't in it, are left to the settings.
    for (source, audio) in [("gone", 2), ("src-b-arrival", 9)] {
        let title = TitleAt {
            source_id: Some(source.into()),
            audio: Some(audio),
            subtitle: None,
            ..title.clone()
        };
        let here = store.play_by_id(&title, play::caps()).await.unwrap();
        assert_eq!(here.tracks().audio, Some(1), "{source}");
    }
    let show = TitleAt {
        item_id: "b-ana".into(),
        ..title
    };
    assert!(
        store.play_by_id(&show, play::caps()).await.is_err(),
        "a person"
    );
}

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

#[tokio::test]
async fn a_title_is_sent_from_a_server_the_device_is_on() {
    let (a, b) = (
        Fake::start("a", "", 1).await,
        Fake::start("b", "/jf", 1).await,
    );
    let (store, _events, [first, second]) = unified(&a, &b).await;
    sessions_on(&b, json!([pc("b", None)]));
    let device = the_pc(&store).await;
    assert_eq!((device.name.as_str(), device.sessions.len()), ("Büro", 1));

    // Opened on the first server, in its version. The PC knows only the second.
    let film = shared(&store);
    let on_a = film.media_sources.as_ref().unwrap()[0].key();
    assert_eq!(on_a.server_id.as_ref(), Some(&first));
    let wanted = request(&store, copy_on(&film, &first), Some(on_a));
    assert_eq!(store.remote_refusal(&device, &wanted.item), None);
    let sent = store.remote_play(&wanted, &device).await.unwrap();
    assert_eq!(
        (&sent.server_id, sent.item.id.as_str()),
        (&second, "b-arrival")
    );
    let play = "POST /Sessions/session-b/Playing?playCommand=PlayNow&itemIds=b-arrival&startPositionTicks=0&mediaSourceId=src-b-arrival";
    assert_eq!(b.saw(play), 1);

    // A show goes on with an episode that is there.
    let show = store.with_library(|lib| ItemRef::of(&lib.shows[0]));
    let sent = store
        .remote_play(&request(&store, show, None), &device)
        .await
        .unwrap();
    assert_eq!(sent.item.id, "b-s1e2");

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
    assert!(store.remote_play(&only_a, &device).await.is_err());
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
    assert!(store.remote_play(&wanted, &device).await.is_err());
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
    let (store, _events, [first, second]) = unified(&a, &b).await;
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
    let device = the_pc(&store).await;
    playing.play_on(&device, 754.5).await.unwrap();
    let play = "itemIds=a-arrival&startPositionTicks=7545000000&mediaSourceId=src-a-arrival&audioStreamIndex=1&subtitleStreamIndex=3";
    assert_eq!(a.saw(play), 1);

    // Another server: only the position is worth anything there.
    sessions_on(&a, json!([]));
    sessions_on(&b, json!([pc("b", None)]));
    let device = the_pc(&store).await;
    let sent = playing.play_on(&device, 754.5).await.unwrap();
    assert_eq!((&sent.server_id, sent.start_secs), (&second, 754.5));
    let play = "itemIds=b-arrival&startPositionTicks=7545000000&mediaSourceId=src-b-arrival ";
    assert_eq!(b.saw(play.trim()), 1);
    assert_eq!(b.saw("StreamIndex"), 0);

    // And back, though no screen opened it.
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

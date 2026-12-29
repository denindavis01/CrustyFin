//! What each playback session tells the server, seen from the server's side.

use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::jellyfin::JellyfinService;
use crate::library::{MemberErrorSink, goldens};
use crate::live_channel::{ChannelHold, TunedChannel};
use crate::models::LiveStreamInfo;
use crate::reporter::{
    PlayMethod, PlaybackReportMeta, PlaybackSessionReporter, Rebind, ReporterPolicy,
};

/// Notes every request. Those listed in `failing` get a 500, each once.
struct Server {
    url: String,
    seen: Arc<Mutex<Vec<(String, Value)>>>,
}

impl Server {
    async fn start(failing: &[&str]) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mut failing: Vec<String> = failing.iter().map(|s| s.to_string()).collect();
        let log = seen.clone();
        tokio::spawn(async move {
            // One at a time, so the log is in the order the requests were sent.
            while let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = Vec::new();
                let (line, body) = loop {
                    if let Some(request) = whole(&buf) {
                        break request;
                    }
                    if sock.read_buf(&mut buf).await.unwrap_or(0) == 0 {
                        break Default::default();
                    }
                };
                let status = match failing.iter().position(|f| line.ends_with(f.as_str())) {
                    Some(i) => {
                        failing.remove(i);
                        "500 Internal Server Error"
                    }
                    None => "204 No Content",
                };
                log.lock().unwrap().push((line, body));
                let head =
                    format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                let _ = sock.write_all(head.as_bytes()).await;
            }
        });
        Self { url, seen }
    }

    fn reporter(&self, meta: PlaybackReportMeta) -> PlaybackSessionReporter {
        PlaybackSessionReporter::spawn_with_handle(
            Arc::new(JellyfinService::new()),
            self.url.clone(),
            "tok".into(),
            meta,
            0.0,
            tokio::runtime::Handle::current(),
        )
    }

    /// A channel tuned on this server.
    fn channel(&self) -> PlaybackReportMeta {
        let stream = LiveStreamInfo {
            media_source_id: "tuner".into(),
            live_stream_id: Some("live".into()),
            play_session_id: Some("opened".into()),
            url: String::new(),
        };
        let hold = ChannelHold::new(&JellyfinService::new(), &self.url, "tok", Some("live"));
        PlaybackReportMeta::for_live_stream("channel", &TunedChannel { stream, hold })
    }

    /// The requests as they came, without what they say.
    fn lines(&self) -> Vec<String> {
        let seen = self.seen.lock().unwrap();
        seen.iter().map(|(line, _)| line.clone()).collect()
    }

    /// Wait until `n` requests came in, and a moment longer in case there are more.
    async fn settled(&self, n: usize) -> Vec<String> {
        for _ in 0..200 {
            if self.lines().len() >= n {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        self.lines()
    }

    fn log(&self) -> Value {
        let seen = self.seen.lock().unwrap();
        seen.iter()
            .map(|(line, body)| json!([line, body]))
            .collect()
    }
}

/// "METHOD path" and the body, once all of it is in.
fn whole(buf: &[u8]) -> Option<(String, Value)> {
    let text = String::from_utf8_lossy(buf);
    let (head, body) = text.split_once("\r\n\r\n")?;
    let length = head.lines().find_map(|l| {
        let (name, value) = l.split_once(':')?;
        name.eq_ignore_ascii_case("content-length")
            .then(|| value.trim().parse::<usize>().unwrap())
    });
    let length = length.unwrap_or(0);
    (body.len() >= length).then(|| {
        let line = head.lines().next().unwrap().trim_end_matches(" HTTP/1.1");
        (
            line.to_owned(),
            serde_json::from_str(body).unwrap_or(Value::Null),
        )
    })
}

fn meta() -> PlaybackReportMeta {
    let mut meta = PlaybackReportMeta::new("movie", Some("file".into()));
    meta.play_session_id = "session".into();
    meta
}

/// What the desktop has always sent. Android's reports must not change it.
#[tokio::test]
async fn the_desktop_reports_as_before() {
    let mut out = serde_json::Map::new();

    let server = Server::start(&[]).await;
    let r = server.reporter(meta());
    r.report_start(0.0, false);
    r.report_start(3.0, false);
    r.report_progress(10.5, false, "timeupdate");
    r.report_progress(20.0, true, "pause");
    r.report_progress(20.0, false, "unpause");
    r.stop_future(95.25).unwrap().await;
    r.report_progress(96.0, false, "timeupdate");
    assert!(r.stop_future(97.0).is_none());
    out.insert("watched part way".into(), server.log());

    let server = Server::start(&[]).await;
    let r = server.reporter(meta());
    r.report_progress(10.0, true, "timeupdate");
    r.stop_future(11.0).unwrap().await;
    out.insert("progress before start".into(), server.log());

    let server = Server::start(&[]).await;
    server.reporter(meta()).stop_future(12.0).unwrap().await;
    out.insert("only stopped".into(), server.log());

    let server = Server::start(&["/Playing"]).await;
    let r = server.reporter(meta());
    r.report_start(1.0, true);
    r.report_progress(2.0, false, "timeupdate");
    r.stop_future(3.0).unwrap().await;
    out.insert("start refused once".into(), server.log());

    let server = Server::start(&["/Playing", "/Playing", "/Stopped"]).await;
    let r = server.reporter(meta());
    r.report_start(1.0, false);
    r.stop_future(3.0).unwrap().await;
    out.insert("start refused twice and stop once".into(), server.log());

    let server = Server::start(&[]).await;
    let r = server.reporter(server.channel());
    r.report_start(0.0, false);
    r.report_progress(5.0, false, "timeupdate");
    r.stop_future(6.0).unwrap().await;
    // The stop and the close are sent together.
    server.seen.lock().unwrap()[2..].sort_by(|a, b| b.0.cmp(&a.0));
    out.insert("live tv".into(), server.log());

    let server = Server::start(&[]).await;
    let mut no_source = PlaybackReportMeta::new("song", Some(" ".into()));
    no_source.play_session_id = "session".into();
    let r = server.reporter(no_source);
    r.report_start(f64::NAN, false);
    r.stop_future(-4.0).unwrap().await;
    out.insert("no media source".into(), server.log());

    goldens::check("playback_reports", &Value::Object(out));
}

/// Android's reports, for a stream the server makes.
fn first_frame() -> PlaybackReportMeta {
    PlaybackReportMeta {
        play_method: PlayMethod::Transcode,
        audio_stream_index: Some(1),
        subtitle_stream_index: Some(-1),
        policy: ReporterPolicy::FirstFrame,
        ..meta()
    }
}

/// The requests, shortened: "Playing", "Progress", "Stopped" or "end <play session>".
fn steps(server: &Server) -> Vec<String> {
    let seen = server.seen.lock().unwrap();
    seen.iter()
        .map(|(line, _)| match line.split_once("playSessionId=") {
            Some((path, session)) => {
                assert!(
                    path.starts_with("DELETE /Videos/ActiveEncodings?deviceId="),
                    "{line}"
                );
                format!("end {session}")
            }
            None => line.rsplit('/').next().unwrap().to_owned(),
        })
        .collect()
}

#[tokio::test]
async fn leaving_while_it_loads_reports_nothing() {
    // Home: the app is put away, and later closed.
    let server = Server::start(&[]).await;
    let r = server.reporter(first_frame());
    r.report_progress(0.0, true, "pause");
    r.report_progress(0.0, false, "timeupdate");
    r.stop_with(0.0, false).unwrap().await;
    assert_eq!(
        steps(&server),
        ["end session"],
        "only the stream being made is ended"
    );

    // Back, when the file is played as it is: there is nothing to end either.
    let server = Server::start(&[]).await;
    let r = server.reporter(PlaybackReportMeta {
        play_method: PlayMethod::DirectPlay,
        ..first_frame()
    });
    r.stop_with(0.0, true).unwrap().await;
    assert!(steps(&server).is_empty());
}

#[tokio::test]
async fn a_start_that_fails_is_sent_again_with_the_next_progress() {
    let server = Server::start(&["/Playing", "/Playing"]).await;
    let r = server.reporter(first_frame());
    r.report_start(30.0, false);
    r.report_progress(40.0, false, "timeupdate");
    r.report_progress(50.0, false, "timeupdate");
    r.report_progress(60.0, false, "timeupdate");
    r.stop_with(65.0, false).unwrap().await;
    let expected = [
        "Playing", "Playing", "Progress", "Playing", "Progress", "Progress", "Stopped",
    ];
    assert_eq!(steps(&server), expected);
}

#[tokio::test]
async fn stopping_tries_the_start_once_more_and_each_report_only_once() {
    let server = Server::start(&["/Playing", "/Playing", "/Stopped"]).await;
    let r = server.reporter(first_frame());
    r.report_start(30.0, false);
    r.stop_with(35.0, true).unwrap().await;
    assert_eq!(steps(&server), ["Playing", "Playing", "Stopped"]);
    let seen = server.seen.lock().unwrap();
    assert_eq!(seen[2].1["Failed"], true);
    assert_eq!(seen[2].1["PositionTicks"], 350_000_000_i64);
}

#[tokio::test]
async fn going_on_with_another_stream_changes_all_it_reports() {
    let server = Server::start(&[]).await;
    let r = server.reporter(first_frame());
    r.report_start(0.0, false);
    r.rebind(Rebind {
        play_session_id: "second".into(),
        play_method: PlayMethod::DirectPlay,
        audio_stream_index: Some(2),
        subtitle_stream_index: Some(4),
        streams_sound: false,
    });
    r.report_progress(10.0, false, "timeupdate");
    r.tracks_changed(Some(3), Some(-1));
    r.report_progress(20.0, false, "timeupdate");
    // The same stream again: nothing to end.
    r.rebind(Rebind {
        play_session_id: "second".into(),
        play_method: PlayMethod::Transcode,
        audio_stream_index: Some(3),
        subtitle_stream_index: None,
        streams_sound: false,
    });
    r.stop_with(21.0, false).unwrap().await;
    assert_eq!(
        steps(&server),
        ["Playing", "end session", "Progress", "Progress", "Stopped"]
    );
    let seen = server.seen.lock().unwrap();
    let said = |i: usize| {
        let b = &seen[i].1;
        [
            &b["PlaySessionId"],
            &b["PlayMethod"],
            &b["AudioStreamIndex"],
            &b["SubtitleStreamIndex"],
        ]
        .map(|v| v.to_string().replace('"', ""))
    };
    assert_eq!(said(0), ["session", "Transcode", "1", "-1"]);
    assert_eq!(said(2), ["second", "DirectPlay", "2", "4"]);
    assert_eq!(said(3), ["second", "DirectPlay", "3", "-1"]);
}

#[tokio::test]
async fn a_report_that_fails_is_told_with_the_servers_id() {
    let server = Server::start(&["/Playing"]).await;
    let told = Arc::new(Mutex::new(Vec::new()));
    let log = told.clone();
    let sink =
        MemberErrorSink::new(move |id, err| log.lock().unwrap().push(format!("{id}: {err}")));
    let r = PlaybackSessionReporter::spawn_watched(
        Arc::new(JellyfinService::new()),
        server.url.clone(),
        "tok".into(),
        first_frame(),
        0.0,
        tokio::runtime::Handle::current(),
        Some(("server-a".into(), sink)),
        None,
    );
    r.report_start(0.0, false);
    r.stop_with(1.0, false).unwrap().await;
    let told = told.lock().unwrap();
    assert_eq!(told.len(), 1);
    assert!(
        told[0].starts_with("server-a: Report playback start failed (HTTP 500"),
        "{told:?}"
    );
}

const CLOSE: &str = "POST /LiveStreams/Close?liveStreamId=live";

#[tokio::test]
async fn a_channel_is_closed_once_however_it_ends() {
    // Nothing was ever played: libmpv is missing, say, or another profile signed in.
    let server = Server::start(&[]).await;
    let meta = server.channel();
    drop(meta.clone());
    assert!(server.lines().is_empty(), "someone still holds it");
    drop(meta);
    assert_eq!(server.settled(1).await, [CLOSE]);

    // The player failed, and its message is closed later.
    let server = Server::start(&[]).await;
    let r = server.reporter(server.channel());
    r.report_start(0.0, false);
    r.channel().close_soon();
    server.settled(2).await;
    r.stop_with(0.0, true).unwrap().await;
    drop(r);
    let lines = server.settled(3).await;
    assert_eq!(lines.iter().filter(|l| *l == CLOSE).count(), 1, "{lines:?}");

    // A server that answers with an error got the request, so it isn't asked again.
    let server = Server::start(&["/LiveStreams/Close?liveStreamId=live"]).await;
    drop(server.channel());
    assert_eq!(server.settled(1).await, [CLOSE]);

    // Playback goes on in a player nobody can follow.
    let server = Server::start(&[]).await;
    let meta = server.channel();
    meta.channel.let_go();
    drop(meta);
    assert!(server.settled(0).await.is_empty());
}

#[tokio::test]
async fn closing_a_channel_is_tried_again_when_there_was_no_connection() {
    // It hangs up before there is a secure connection, so no request can have got through.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("https://{}", listener.local_addr().unwrap());
    let hold = ChannelHold::new(&JellyfinService::new(), &url, "tok", Some("live"));
    let mut tries = 0;
    let mut closing = pin!(hold.close());
    loop {
        tokio::select! {
            _ = &mut closing => break,
            _ = listener.accept() => tries += 1,
        }
    }
    assert_eq!(tries, 2);
}

/// A server that takes its time over stops, for the order things reach it in.
async fn slow_to_stop(delay: Duration) -> (String, Arc<Mutex<Vec<(String, Instant)>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let log = log.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let (line, body) = loop {
                    if let Some(request) = whole(&buf) {
                        break request;
                    }
                    if sock.read_buf(&mut buf).await.unwrap_or(0) == 0 {
                        return;
                    }
                };
                if line.ends_with("/Stopped") {
                    tokio::time::sleep(delay).await;
                }
                let what = line.rsplit('/').next().unwrap().to_owned();
                let item = body["ItemId"].as_str().unwrap_or_default().to_owned();
                log.lock().unwrap().push((format!("{item} {what}"), Instant::now()));
                let _ = sock
                    .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                    .await;
            });
        }
    });
    (url, seen)
}

fn title(url: &str, token: &str, item: &str) -> PlaybackSessionReporter {
    PlaybackSessionReporter::spawn_with_handle(
        Arc::new(JellyfinService::new()),
        url.to_owned(),
        token.to_owned(),
        PlaybackReportMeta::new(item, None),
        0.0,
        tokio::runtime::Handle::current(),
    )
}

fn names(seen: &Mutex<Vec<(String, Instant)>>) -> Vec<String> {
    let seen = seen.lock().unwrap();
    seen.iter().map(|(name, _)| name.clone()).collect()
}

#[tokio::test]
async fn a_title_starts_after_the_stop_of_the_one_before() {
    let (url, seen) = slow_to_stop(Duration::from_millis(600)).await;
    let (first, next) = (title(&url, "order", "one"), title(&url, "order", "two"));
    first.report_start(0.0, false);
    first.report_progress(5.0, false, "timeupdate");
    // Not over yet, and not asked to be: nothing waits for it.
    let other = title(&url, "another sign-in", "three");
    drop(first.stop_future(6.0).unwrap());
    other.report_start(0.0, false);
    next.report_start(0.0, false);
    next.report_progress(1.0, false, "timeupdate");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let got = names(&seen);
    let at = |name: &str| got.iter().position(|n| n == name).unwrap_or_else(|| panic!("{name}: {got:?}"));
    assert!(at("one Stopped") < at("two Playing"), "{got:?}");
    assert!(at("three Playing") < at("one Stopped"), "{got:?}");
}

#[tokio::test]
async fn a_stop_that_hangs_holds_the_next_title_up_for_three_seconds() {
    let (url, seen) = slow_to_stop(Duration::from_secs(60)).await;
    let (first, next) = (title(&url, "hangs", "one"), title(&url, "hangs", "two"));
    first.report_start(0.0, false);
    drop(first.stop_future(6.0).unwrap());
    let since = Instant::now();
    next.report_start(0.0, false);
    tokio::time::sleep(Duration::from_millis(3600)).await;
    let at = seen.lock().unwrap().iter().find(|(n, _)| n == "two Playing").unwrap().1;
    let waited = at - since;
    assert!(waited >= Duration::from_millis(2900) && waited < Duration::from_millis(3500), "{waited:?}");
}

#[tokio::test]
async fn quitting_waits_for_no_earlier_stop() {
    let (url, seen) = slow_to_stop(Duration::from_secs(60)).await;
    let (first, next) = (title(&url, "quits", "one"), title(&url, "quits", "two"));
    first.report_start(0.0, false);
    drop(first.stop_future(6.0).unwrap());
    next.report_start(0.0, false);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let since = Instant::now();
    drop(next.stop_future(1.0).unwrap());
    while !names(&seen).contains(&"two Playing".to_owned()) {
        assert!(since.elapsed() < Duration::from_secs(1), "it still waits");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn reports_say_how_loud_it_is_once_known() {
    let server = Server::start(&[]).await;
    let r = server.reporter(meta());
    r.report_start(0.0, false);
    r.sound_changed(Some(39.6), true);
    r.report_progress(1.0, false, "timeupdate");
    r.sound_changed(None, false);
    r.report_progress(2.0, false, "timeupdate");
    r.stop_future(3.0).unwrap().await;
    let seen = server.seen.lock().unwrap();
    let said = |i: usize| (seen[i].1.get("VolumeLevel").cloned(), seen[i].1["IsMuted"].clone());
    assert_eq!(said(0), (None, json!(false)));
    assert_eq!(said(1), (Some(json!(40)), json!(true)));
    assert_eq!(said(2), (None, json!(false)));
}

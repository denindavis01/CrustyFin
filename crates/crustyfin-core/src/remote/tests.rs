//! The device's side against a small server: how it connects, stays connected, and whom it obeys.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::{SinkExt as _, StreamExt as _};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message as Frame;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::Role;

use super::link::Patience;
use super::message::{Message, read};
use super::*;
use crate::jellyfin::JellyfinService;

const ME: &str = "0a1b2c3d4e5f60718293a4b5c6d7e8f9";
const ME_DASHED: &str = "0A1B2C3D-4E5F-6071-8293-A4B5C6D7E8F9";
const FILM: &str = "ffeeddccbbaa99887766554433221100";
const EPISODE: &str = "00112233445566778899aabbccddeeff";

fn message(kind: &str, data: Value) -> String {
    json!({ "MessageId": "x", "MessageType": kind, "Data": data }).to_string()
}

#[test]
fn a_play_command_names_one_title_and_where_to_begin() {
    let play = |data: Value| {
        let mut all = json!({ "PlayCommand": "PlayNow", "ControllingUserId": ME_DASHED });
        all.as_object_mut()
            .unwrap()
            .extend(data.as_object().unwrap().clone());
        read(&message("Play", all), ME)
    };
    let action = |item: &str, start_secs, source: Option<&str>, audio, subtitle| {
        Message::Action(RemoteAction::Play {
            item_id: item.into(),
            start_secs,
            source_id: source.map(str::to_owned),
            audio,
            subtitle,
        })
    };
    assert_eq!(
        play(json!({ "ItemIds": [FILM] })),
        action(FILM, 0.0, None, None, None)
    );
    // The episodes after it come along, and tracks may be off.
    assert_eq!(
        play(json!({
            "ItemIds": [FILM, EPISODE], "StartIndex": 1, "StartPositionTicks": 12_500_000,
            "MediaSourceId": "file", "AudioStreamIndex": 1, "SubtitleStreamIndex": -1,
        })),
        action(EPISODE, 1.25, Some("file"), Some(1), Some(None))
    );
    assert_eq!(
        play(json!({ "ItemIds": [FILM], "StartPositionTicks": -5, "SubtitleStreamIndex": 3 })),
        action(FILM, 0.0, None, None, Some(Some(3)))
    );
    for refused in [
        json!({ "ItemIds": [] }),
        json!({ "ItemIds": [FILM], "StartIndex": 7 }),
        json!({ "ItemIds": ["../../System/Shutdown"] }),
        json!({ "ItemIds": [FILM], "PlayCommand": "PlayNext" }),
    ] {
        assert_eq!(play(refused.clone()), Message::Ignored, "{refused}");
    }
}

#[test]
fn numbers_come_as_text_or_as_numbers() {
    let general = |name: &str, arguments: Value| {
        read(
            &message(
                "GeneralCommand",
                json!({ "Name": name, "Arguments": arguments, "ControllingUserId": ME }),
            ),
            ME,
        )
    };
    let act = Message::Action;
    assert_eq!(
        general("SetVolume", json!({ "Volume": "40" })),
        act(RemoteAction::Volume(40.0))
    );
    assert_eq!(
        general("SetVolume", json!({ "Volume": 140 })),
        act(RemoteAction::Volume(100.0))
    );
    assert_eq!(
        general("SetSubtitleStreamIndex", json!({ "Index": "-1" })),
        act(RemoteAction::Subtitle(None))
    );
    assert_eq!(
        general("SetAudioStreamIndex", json!({ "Index": "2" })),
        act(RemoteAction::Audio(2))
    );
    // There is always sound to choose, and nothing else is done or shown.
    for (name, arguments) in [
        ("SetAudioStreamIndex", json!({ "Index": "-1" })),
        ("SetVolume", json!({ "Volume": "loud" })),
        ("DisplayMessage", json!({ "Text": "hello" })),
        ("GoHome", json!({})),
    ] {
        assert_eq!(general(name, arguments), Message::Ignored, "{name}");
    }
}

#[test]
fn only_this_account_is_obeyed() {
    let pause = |sender: Value| {
        read(
            &message(
                "Playstate",
                json!({ "Command": "Pause", "ControllingUserId": sender }),
            ),
            ME,
        )
    };
    assert_eq!(
        pause(ME_DASHED.into()),
        Message::Action(RemoteAction::Pause)
    );
    for stranger in [json!(FILM), json!(""), Value::Null, json!(7)] {
        assert_eq!(pause(stranger.clone()), Message::NotOurs, "{stranger}");
    }
    for other in [
        "{",
        "{}",
        r#"{"MessageType":"Sessions","Data":[{"UserId":1}]}"#,
    ] {
        assert_eq!(read(other, ME), Message::Ignored, "{other}");
    }
}

/// What the small server does with a socket request.
#[derive(Clone, Copy, PartialEq)]
enum Socket {
    Accept,
    Answer(u16),
}

struct Server {
    url: String,
    /// "caps on", "caps off", "socket" and "me", in the order they came.
    seen: Arc<Mutex<Vec<String>>>,
    socket: Arc<Mutex<Socket>>,
    /// The status and user id that "who am I" is answered with.
    me: Arc<Mutex<(u16, &'static str)>>,
    sockets: mpsc::UnboundedReceiver<WebSocketStream<TcpStream>>,
}

impl Server {
    async fn start(socket: Socket) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/jf", listener.local_addr().unwrap());
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let socket = Arc::new(Mutex::new(socket));
        let me = Arc::new(Mutex::new((200, ME)));
        let (opened, sockets) = mpsc::unbounded_channel();
        let (log, mode, who) = (seen.clone(), socket.clone(), me.clone());
        tokio::spawn(async move {
            while let Ok((sock, _)) = listener.accept().await {
                let (log, mode, who, opened) =
                    (log.clone(), mode.clone(), who.clone(), opened.clone());
                tokio::spawn(async move { answer(sock, &log, &mode, &who, &opened).await });
            }
        });
        Self {
            url,
            seen,
            socket,
            me,
            sockets,
        }
    }

    fn address(&self) -> LinkAddress {
        LinkAddress {
            server_id: "server".into(),
            url: self.url.clone(),
            user_id: ME.into(),
            token: "tok".into(),
        }
    }

    fn seen(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }

    async fn next_socket(&mut self) -> WebSocketStream<TcpStream> {
        soon(self.sockets.recv()).await.unwrap()
    }
}

async fn answer(
    mut sock: TcpStream,
    log: &Mutex<Vec<String>>,
    mode: &Mutex<Socket>,
    who: &Mutex<(u16, &'static str)>,
    opened: &mpsc::UnboundedSender<WebSocketStream<TcpStream>>,
) {
    let mut buf = Vec::new();
    loop {
        let (head, body) = loop {
            let text = String::from_utf8_lossy(&buf).into_owned();
            if let Some((head, body)) = text.split_once("\r\n\r\n") {
                let length = header(head, "content-length").and_then(|v| v.parse().ok());
                if body.len() >= length.unwrap_or(0) {
                    break (head.to_owned(), body.to_owned());
                }
            }
            if sock.read_buf(&mut buf).await.unwrap_or(0) == 0 {
                return;
            }
        };
        buf.clear();
        assert!(
            header(&head, "authorization")
                .unwrap()
                .contains("Token=\"tok\"")
        );
        let line = head.lines().next().unwrap();
        assert!(
            !line.contains("tok"),
            "the token is only in the header: {line}"
        );
        let (said, status, reply) = if line.starts_with("POST /jf/Sessions/Capabilities/Full") {
            let on = serde_json::from_str::<Value>(&body).unwrap()["SupportsMediaControl"] == true;
            (if on { "caps on" } else { "caps off" }, 204, String::new())
        } else if line.starts_with("GET /jf/Users/Me") {
            let (status, id) = *who.lock().unwrap();
            ("me", status, json!({ "Id": id, "Name": "me" }).to_string())
        } else {
            assert!(line.starts_with("GET /jf/socket HTTP/1.1"), "{line}");
            let mode = *mode.lock().unwrap();
            log.lock().unwrap().push("socket".into());
            if let Socket::Answer(status) = mode {
                let _ = sock.write_all(plain(status, "").as_bytes()).await;
                continue;
            }
            let accept = derive_accept_key(header(&head, "sec-websocket-key").unwrap().as_bytes());
            let head = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
            );
            sock.write_all(head.as_bytes()).await.unwrap();
            let _ = opened.send(WebSocketStream::from_raw_socket(sock, Role::Server, None).await);
            return;
        };
        log.lock().unwrap().push(said.into());
        let _ = sock.write_all(plain(status, &reply).as_bytes()).await;
    }
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

fn plain(status: u16, body: &str) -> String {
    let elsewhere = if status == 302 {
        "Location: http://127.0.0.1:9/jf/socket\r\n"
    } else {
        ""
    };
    format!(
        "HTTP/1.1 {status} X\r\n{elsewhere}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

async fn soon<T>(what: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(5), what)
        .await
        .expect("it takes too long")
}

const HURRY: Patience = Patience {
    request: Duration::from_secs(2),
    keep_alive: Duration::from_millis(200),
    silence: Duration::from_millis(300),
    first_retry: Duration::from_millis(50),
    last_retry: Duration::from_millis(200),
    good: Duration::from_secs(60),
    blocked_retry: Duration::from_millis(700),
};

fn device() -> (RemoteTarget, mpsc::UnboundedReceiver<RemoteEvent>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let capabilities = RemoteCapabilities {
        plays_video: true,
        volume: true,
        fullscreen: true,
    };
    let target = RemoteTarget::with_patience(
        Arc::new(JellyfinService::new()),
        capabilities,
        Arc::new(move |event| {
            let _ = tx.send(event);
        }),
        HURRY,
    );
    (target, rx)
}

fn pause() -> Frame {
    Frame::text(message(
        "Playstate",
        json!({ "Command": "Pause", "ControllingUserId": ME }),
    ))
}

async fn next_command(events: &mut mpsc::UnboundedReceiver<RemoteEvent>) -> RemoteCommand {
    loop {
        if let RemoteEvent::Command(command) = soon(events.recv()).await.unwrap() {
            return command;
        }
    }
}

#[tokio::test]
async fn a_device_connects_obeys_and_leaves() {
    let mut server = Server::start(Socket::Accept).await;
    let (target, mut events) = device();
    target.set_servers(vec![server.address()]);
    let mut socket = server.next_socket().await;
    assert_eq!(
        server.seen(),
        ["caps on", "socket"],
        "what it can do comes first"
    );
    let Some(RemoteEvent::Ready { server_id }) = soon(events.recv()).await else {
        panic!("not ready");
    };
    assert_eq!(server_id, "server");

    // It says that it is alive, and the same list again changes nothing.
    let sign = soon(socket.next()).await.unwrap().unwrap();
    assert_eq!(sign.to_text().unwrap(), r#"{"MessageType":"KeepAlive"}"#);
    target.set_servers(vec![server.address()]);
    socket.send(pause()).await.unwrap();
    let command = next_command(&mut events).await;
    assert_eq!(command.action, RemoteAction::Pause);
    assert!(command.is_current());

    // An external player is open now.
    target.set_capabilities(RemoteCapabilities::default());
    soon(async {
        while server.seen().len() < 3 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert_eq!(server.seen(), ["caps on", "socket", "caps on"]);

    target.turn_off();
    assert!(!command.is_current(), "what still waits is called off");
    soon(async {
        while !matches!(socket.next().await, Some(Ok(Frame::Close(_)))) {}
        while !server.seen().contains(&"caps off".to_owned()) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(target.blocked().is_empty());
}

#[tokio::test]
async fn a_link_that_goes_quiet_or_drops_comes_back_and_calls_nothing_off() {
    let mut server = Server::start(Socket::Accept).await;
    let (target, mut events) = device();
    target.set_servers(vec![server.address()]);
    let mut socket = server.next_socket().await;
    socket.send(pause()).await.unwrap();
    let command = next_command(&mut events).await;

    drop(socket);
    let quiet = server.next_socket().await;
    assert!(command.is_current());
    // This one stays open but never answers, as after a computer slept.
    let _again = server.next_socket().await;
    drop(quiet);

    // Another address for the same server is another link.
    let mut moved = server.address();
    moved.token = "tok2".into();
    target.set_servers(vec![moved]);
    assert!(!command.is_current());
}

#[tokio::test]
async fn a_refused_socket_is_only_a_refused_sign_in_when_the_server_says_so() {
    // Something in between refuses the socket. The sign-in is fine.
    let mut server = Server::start(Socket::Answer(403)).await;
    let (target, mut events) = device();
    target.set_servers(vec![server.address()]);
    assert!(matches!(
        soon(events.recv()).await,
        Some(RemoteEvent::StatusChanged)
    ));
    assert_eq!(target.blocked(), ["server"]);
    assert_eq!(server.seen(), ["caps on", "socket", "me"]);
    // It's tried again later, and then says that it's well.
    *server.socket.lock().unwrap() = Socket::Accept;
    let _socket = server.next_socket().await;
    assert!(matches!(
        soon(events.recv()).await,
        Some(RemoteEvent::StatusChanged)
    ));
    assert!(target.blocked().is_empty());

    // The sign-in itself is refused, or it's someone else's now: told once, and no more tries.
    for (status, id) in [(401, ME), (403, ME), (200, FILM)] {
        let server = Server::start(Socket::Answer(403)).await;
        *server.me.lock().unwrap() = (status, id);
        let (target, mut events) = device();
        target.set_servers(vec![server.address()]);
        match soon(events.recv()).await {
            Some(RemoteEvent::SignInRefused { server_id, token }) => {
                assert_eq!((server_id.as_str(), token.as_str()), ("server", "tok"));
            }
            _ => panic!("{status}: the refused sign-in was not told"),
        }
        target.set_servers(vec![server.address()]);
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(server.seen(), ["caps on", "socket", "me"], "{status}");
    }
}

#[tokio::test]
async fn other_answers_mean_a_proxy_and_server_errors_a_break() {
    for status in [200, 302, 404, 426] {
        let server = Server::start(Socket::Answer(status)).await;
        let (target, mut events) = device();
        target.set_servers(vec![server.address()]);
        assert!(
            matches!(soon(events.recv()).await, Some(RemoteEvent::StatusChanged)),
            "{status}"
        );
        assert_eq!(target.blocked(), ["server"], "{status}");
    }
    let server = Server::start(Socket::Answer(502)).await;
    let (target, mut events) = device();
    target.set_servers(vec![server.address()]);
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(
        server.seen().iter().filter(|s| *s == "socket").count() > 1,
        "tried again soon"
    );
    assert!(target.blocked().is_empty());
    assert!(events.try_recv().is_err());
}

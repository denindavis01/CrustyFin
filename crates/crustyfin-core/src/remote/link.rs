//! One socket to one server: connect, stay alive, connect again.

use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures::future::{Fuse, FusedFuture as _};
use futures::{FutureExt as _, SinkExt as _, StreamExt as _};
use reqwest::StatusCode;
use reqwest::header::{CONNECTION, HeaderMap, HeaderValue, UPGRADE};
use tokio::sync::watch;
use tokio::time::{Instant, timeout};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message as Frame;
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};

use super::message::{self, Message};
use super::target::{LinkAddress, RemoteCapabilities, RemoteCommand, RemoteEvent};
use crate::jellyfin::JellyfinService;

const MAX_MESSAGE: usize = 16 * 1024 * 1024;

/// How long the link waits for what. Tests are in more of a hurry.
#[derive(Debug, Clone, Copy)]
pub(super) struct Patience {
    /// For the server to answer a request.
    pub request: Duration,
    /// Between signs of life. The server gives up after 60 s without one.
    pub keep_alive: Duration,
    /// For anything to come back after one.
    pub silence: Duration,
    pub first_retry: Duration,
    pub last_retry: Duration,
    /// A link that lasted this long was a good one.
    pub good: Duration,
    /// Until trying a server again whose proxy turned the socket down.
    pub blocked_retry: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            request: Duration::from_secs(10),
            keep_alive: Duration::from_secs(30),
            silence: Duration::from_secs(10),
            first_retry: Duration::from_secs(1),
            last_retry: Duration::from_secs(60),
            good: Duration::from_secs(60),
            blocked_retry: Duration::from_secs(600),
        }
    }
}

pub(super) type OnEvent = Arc<dyn Fn(RemoteEvent) + Send + Sync>;

/// Shared by every link of a device.
#[derive(Clone)]
pub(super) struct Shared {
    pub client: reqwest::Client,
    pub jf: Arc<JellyfinService>,
    pub capabilities: watch::Receiver<RemoteCapabilities>,
    pub on_event: OnEvent,
    pub patience: Patience,
}

pub(super) struct Link {
    pub shared: Shared,
    pub address: LinkAddress,
    /// False once the device no longer wants this link.
    pub current: Arc<AtomicBool>,
    /// The server answers, but the socket doesn't get through.
    pub blocked: Arc<AtomicBool>,
    pub closing: watch::Receiver<bool>,
}

async fn asked_to_close(closing: &mut watch::Receiver<bool>) {
    let _ = closing.wait_for(|closing| *closing).await;
}

/// Why a link is over.
enum End {
    Closing,
    Dropped,
    Blocked,
    Refused,
}

impl Link {
    pub async fn run(mut self) {
        let mut closing = self.closing.clone();
        let mut retry = self.shared.patience.first_retry;
        loop {
            let connected = tokio::select! {
                _ = asked_to_close(&mut closing) => return,
                connected = self.connect() => connected,
            };
            let mut lasted = Duration::ZERO;
            let end = match connected {
                Ok(socket) => {
                    let since = Instant::now();
                    let end = self.listen(socket).await;
                    lasted = since.elapsed();
                    end
                }
                Err(end) => end,
            };
            let patience = &self.shared.patience;
            let wait = match end {
                End::Closing => return,
                End::Refused => {
                    let LinkAddress {
                        server_id, token, ..
                    } = self.address;
                    (self.shared.on_event)(RemoteEvent::SignInRefused { server_id, token });
                    return;
                }
                End::Blocked => {
                    self.set_blocked(true);
                    patience.blocked_retry
                }
                End::Dropped => {
                    if lasted >= patience.good {
                        retry = patience.first_retry;
                    }
                    let wait = retry.mul_f64(jitter());
                    retry = (retry * 2).min(patience.last_retry);
                    wait
                }
            };
            tokio::select! {
                _ = asked_to_close(&mut closing) => return,
                _ = tokio::time::sleep(wait) => {}
            }
        }
    }

    fn set_blocked(&self, blocked: bool) {
        if self.blocked.swap(blocked, Ordering::AcqRel) != blocked {
            (self.shared.on_event)(RemoteEvent::StatusChanged);
        }
    }

    async fn connect(&mut self) -> Result<WebSocketStream<reqwest::Upgraded>, End> {
        let caps = self.shared.capabilities.borrow_and_update().clone();
        match post_capabilities(&self.shared, &self.address, caps.body(true)).await {
            Ok(status) if status.is_success() => {}
            Ok(status) => return Err(self.turned_down(status).await),
            Err(err) => return Err(failed(err)),
        }
        let key = generate_key();
        let mut headers =
            JellyfinService::auth_headers(&self.address.url, Some(&self.address.token));
        headers.extend(upgrade_headers(&key));
        let request = self
            .shared
            .client
            .get(format!("{}/socket", self.address.url))
            .headers(headers);
        let Ok(answer) = timeout(self.shared.patience.request, send(request)).await else {
            return Err(End::Dropped);
        };
        let answer = answer.map_err(failed)?;
        if answer.status() != StatusCode::SWITCHING_PROTOCOLS {
            return Err(self.turned_down(answer.status()).await);
        }
        let accepted = answer
            .headers()
            .get("sec-websocket-accept")
            .is_some_and(|v| v.as_bytes() == derive_accept_key(key.as_bytes()).as_bytes());
        if !accepted {
            return Err(End::Blocked);
        }
        let io = answer.upgrade().await.map_err(failed)?;
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_MESSAGE))
            .max_frame_size(Some(MAX_MESSAGE));
        let socket = WebSocketStream::from_raw_socket(io, Role::Client, Some(config)).await;
        self.set_blocked(false);
        log::info!("Remote control is ready on {}", self.address.server_id);
        (self.shared.on_event)(RemoteEvent::Ready {
            server_id: self.address.server_id.clone(),
        });
        Ok(socket)
    }

    async fn listen(&self, mut socket: WebSocketStream<reqwest::Upgraded>) -> End {
        let patience = self.shared.patience;
        let mut closing = self.closing.clone();
        let mut capabilities = self.shared.capabilities.clone();
        // One at a time, so that the server is left with the last.
        let mut telling = pin!(Fuse::terminated());
        let mut next_sign = Instant::now();
        // When the server must have been heard from.
        let mut deadline: Option<Instant> = None;
        loop {
            let due = deadline.map_or(next_sign, |d| d.min(next_sign));
            tokio::select! {
                _ = asked_to_close(&mut closing) => {
                    let _ = timeout(Duration::from_secs(1), socket.close(None)).await;
                    return End::Closing;
                }
                changed = capabilities.changed(), if telling.is_terminated() => {
                    if changed.is_err() {
                        return End::Closing;
                    }
                    let body = capabilities.borrow_and_update().body(true);
                    telling.set(post_capabilities(&self.shared, &self.address, body).fuse());
                }
                _ = &mut telling, if !telling.is_terminated() => {}
                _ = tokio::time::sleep_until(due) => {
                    let now = Instant::now();
                    if deadline.is_some_and(|d| d <= now) {
                        return End::Dropped;
                    }
                    let sign = Frame::text(r#"{"MessageType":"KeepAlive"}"#);
                    if !matches!(timeout(patience.silence, socket.send(sign)).await, Ok(Ok(()))) {
                        return End::Dropped;
                    }
                    next_sign = now + patience.keep_alive;
                    deadline.get_or_insert(now + patience.silence);
                }
                frame = socket.next() => {
                    deadline = None;
                    match frame {
                        Some(Ok(Frame::Text(text))) => self.heard(&text),
                        Some(Ok(Frame::Close(_)) | Err(_)) | None => return End::Dropped,
                        Some(Ok(_)) => {}
                    }
                }
            }
        }
    }

    fn heard(&self, text: &str) {
        match message::read(text, &self.address.user_id) {
            Message::Action(action) => {
                (self.shared.on_event)(RemoteEvent::Command(RemoteCommand {
                    server_id: self.address.server_id.clone(),
                    action,
                    current: self.current.clone(),
                }));
            }
            Message::NotOurs => log::debug!("Ignored a remote command from another account"),
            Message::Ignored => {}
        }
    }

    /// The server, or something before it, said no.
    async fn turned_down(&self, status: StatusCode) -> End {
        if status.is_server_error() {
            return End::Dropped;
        }
        if status != StatusCode::UNAUTHORIZED && status != StatusCode::FORBIDDEN {
            return End::Blocked;
        }
        // A proxy may refuse the socket alone, so ask with a usual request.
        let (url, token) = (&self.address.url, &self.address.token);
        match self.shared.jf.validate_session(url, token).await {
            Err(_) => End::Dropped,
            Ok(Some(user)) if user.id == self.address.user_id => End::Blocked,
            Ok(_) => End::Refused,
        }
    }
}

fn failed(err: reqwest::Error) -> End {
    // A redirect that was refused: something in between sends the socket elsewhere, and the token
    // must not go along.
    let end = if err.is_redirect() {
        End::Blocked
    } else {
        End::Dropped
    };
    log::debug!("The remote control link failed: {}", err.without_url());
    end
}

fn upgrade_headers(key: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(CONNECTION, HeaderValue::from_static("Upgrade"));
    headers.insert(UPGRADE, HeaderValue::from_static("websocket"));
    headers.insert("Sec-WebSocket-Version", HeaderValue::from_static("13"));
    if let Ok(key) = HeaderValue::from_str(key) {
        headers.insert("Sec-WebSocket-Key", key);
    }
    headers
}

async fn send(request: reqwest::RequestBuilder) -> reqwest::Result<reqwest::Response> {
    crate::http::send_checked(request, crate::platform().host_policy.as_deref()).await
}

pub(super) async fn post_capabilities(
    shared: &Shared,
    address: &LinkAddress,
    body: serde_json::Value,
) -> reqwest::Result<StatusCode> {
    let request = shared
        .client
        .post(format!("{}/Sessions/Capabilities/Full", address.url))
        .timeout(shared.patience.request)
        .headers(JellyfinService::auth_headers(
            &address.url,
            Some(&address.token),
        ))
        .json(&body);
    send(request).await.map(|answer| answer.status())
}

/// Between 0.75 and 1.25, so that devices don't all come back at once after a restart.
fn jitter() -> f64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    0.75 + f64::from(nanos % 1000) / 2000.0
}

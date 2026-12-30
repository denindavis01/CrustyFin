use anyhow::Result;
use futures::{FutureExt, future::BoxFuture};
use gpui::http_client::{self, AsyncBody, HttpClient, RedirectPolicy, Response};
use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Semaphore;

pub use crustyfin_core::http::*;

use crate::image_cache::{self, ImageCache};

/// For each server address, so that one that doesn't answer holds up only its own pictures.
const MAX_CONCURRENT_IMAGE_HTTP: usize = 16;

pub struct ReqwestHttpClient {
    client: reqwest::Client,
    no_redirect_client: reqwest::Client,
    user_agent: http_client::http::HeaderValue,
    turns: Mutex<HashMap<String, Arc<Semaphore>>>,
    images: ImageCache,
}

impl ReqwestHttpClient {
    pub fn new() -> Arc<Self> {
        let client = build_reqwest_client(Some(Duration::from_secs(15)));
        let no_redirect_client = build_reqwest_client_with_redirect(Some(Duration::from_secs(15)), false);
        Arc::new(Self {
            client,
            no_redirect_client,
            user_agent: http_client::http::HeaderValue::from_static(concat!(
                "CrustyFin/",
                env!("CARGO_PKG_VERSION")
            )),
            turns: Mutex::default(),
            images: ImageCache::open(crustyfin_core::cache::default_cache_dir().join("images")),
        })
    }

    fn turns_at(&self, uri: &http_client::http::Uri) -> Arc<Semaphore> {
        let address = uri.authority().map(|a| a.to_string()).unwrap_or_default();
        let mut turns = self.turns.lock().unwrap_or_else(|e| e.into_inner());
        turns
            .entry(address)
            .or_insert_with(|| Arc::new(Semaphore::new(MAX_CONCURRENT_IMAGE_HTTP)))
            .clone()
    }
}

/// Pictures of downloaded titles are loaded like the others, from an address only this client
/// knows.
const SAVED_PICTURE: &str = "saved://picture/";

/// Stands in each such address. Nobody else knows it, so that no text from a server can name a
/// file of this computer.
static OURS: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    use std::hash::{BuildHasher, RandomState};
    // Each has keys of its own from the system's random numbers.
    let any = || RandomState::new().hash_one(0);
    format!("{:016x}{:016x}", any(), any())
});

pub fn saved_picture(file: &std::path::Path) -> String {
    format!("{SAVED_PICTURE}{}/{}", *OURS, urlencoding::encode(&file.to_string_lossy()))
}

fn saved_picture_file(address: &str) -> Option<std::path::PathBuf> {
    let path = address.strip_prefix(SAVED_PICTURE)?.strip_prefix(OURS.as_str())?.strip_prefix('/')?;
    let path = urlencoding::decode(path).ok()?;
    Some(path.into_owned().into())
}

impl HttpClient for ReqwestHttpClient {
    fn type_name(&self) -> &'static str {
        "ReqwestHttpClient"
    }

    fn user_agent(&self) -> Option<&http_client::http::HeaderValue> {
        Some(&self.user_agent)
    }

    fn send(
        &self,
        mut req: http_client::http::Request<AsyncBody>,
    ) -> BoxFuture<'static, Result<Response<AsyncBody>>> {
        if let Some(file) = saved_picture_file(&req.uri().to_string()) {
            return crate::tokio_rt::run_tokio(async move {
                let read = tokio::task::spawn_blocking(move || std::fs::read(file)).await?;
                Ok(match read {
                    Ok(bytes) => Response::builder().body(AsyncBody::from_bytes(bytes.into()))?,
                    Err(_) => Response::builder().status(404).body(AsyncBody::empty())?,
                })
            })
            .boxed();
        }
        let semaphore = self.turns_at(req.uri());
        let kept = (req.method() == http_client::http::Method::GET)
            .then(|| self.images.file_for(&req.uri().to_string()))
            .flatten();
        let follow_redirects = req
            .extensions()
            .get::<RedirectPolicy>()
            .cloned()
            .unwrap_or(RedirectPolicy::FollowAll);
        let client = match follow_redirects {
            RedirectPolicy::FollowAll | RedirectPolicy::FollowLimit(1..) => self.client.clone(),
            RedirectPolicy::NoFollow | RedirectPolicy::FollowLimit(0) => {
                self.no_redirect_client.clone()
            }
        };

        crate::tokio_rt::run_tokio(async move {
            if let Some(file) = kept.clone()
                && let Ok(Some(bytes)) =
                    tokio::task::spawn_blocking(move || image_cache::read(&file)).await
            {
                return Ok(Response::builder().body(AsyncBody::from_bytes(bytes.into()))?);
            }
            let _permit = semaphore.acquire_owned().await?;
            let method = reqwest::Method::from_bytes(req.method().as_str().as_bytes())?;
            let uri = req.uri().to_string();

            let mut builder = client.request(method, &uri);
            for (name, val) in req.headers() {
                if let Ok(rn) = reqwest::header::HeaderName::from_bytes(name.as_str().as_bytes())
                    && let Ok(rv) = reqwest::header::HeaderValue::from_bytes(val.as_bytes()) {
                        builder = builder.header(rn, rv);
                    }
            }

            let mut body_bytes = Vec::new();
            match &mut req.body_mut().0 {
                http_client::Inner::Empty => {}
                http_client::Inner::Bytes(cursor) => {
                    cursor.read_to_end(&mut body_bytes)?;
                }
                http_client::Inner::AsyncReader(reader) => {
                    use futures::AsyncReadExt;
                    reader.read_to_end(&mut body_bytes).await?;
                }
            }
            if !body_bytes.is_empty() {
                builder = builder.body(body_bytes);
            }

            let resp = match builder.send().await {
                Ok(r) => r,
                Err(err) => {
                    record_transient_image_failure(&uri);
                    note_network_trouble();
                    return Err(err.into());
                }
            };
            if is_transient_status(resp.status().as_u16()) {
                record_transient_image_failure(&uri);
            } else if resp.status().is_success() {
                note_server_reachable();
            }
            let status = http_client::StatusCode::from_u16(resp.status().as_u16())?;
            let is_picture = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|kind| kind.to_str().ok())
                .is_some_and(|kind| kind.starts_with("image/"));
            let mut resp_builder = Response::builder().status(status);
            for (k, v) in resp.headers() {
                resp_builder = resp_builder.header(k.as_str(), v.as_bytes());
            }
            let bytes = resp.bytes().await?;
            if let Some(file) = kept.filter(|_| is_picture && status == http_client::StatusCode::OK) {
                let bytes = bytes.clone();
                tokio::task::spawn_blocking(move || image_cache::write(&file, &bytes));
            }
            let out = resp_builder.body(AsyncBody::from_bytes(bytes))?;
            Ok(out)
        })
        .boxed()
    }

    fn proxy(&self) -> Option<&http_client::Url> {
        None
    }
}

#[cfg(test)]
mod saved_pictures {
    use super::*;

    #[test]
    fn a_saved_picture_has_an_address_that_leads_back_to_its_file() {
        for file in [r"D:\Films & more\ä 100%\art\poster.jpg", "/home/me/a?b#c/logo.png"] {
            let address = saved_picture(std::path::Path::new(file));
            let uri: http_client::http::Uri = address.parse().unwrap();
            assert_eq!(saved_picture_file(&uri.to_string()).as_deref(), Some(file.as_ref()));
        }
        assert!(saved_picture_file("http://server/picture/x").is_none());
        assert!(saved_picture_file("saved://picture/%2Fetc%2Fpasswd").is_none());
        assert!(saved_picture_file("saved://picture/0/%2Fetc%2Fpasswd").is_none());
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    /// Minimal one-shot HTTP server on 127.0.0.1: replies with `response` and reports the request head.
    fn one_shot_server(response: String) -> (u16, std::sync::mpsc::Receiver<String>) {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            if let Ok((mut sock, _)) = listener.accept() {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 1024];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    match sock.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    }
                }
                let _ = tx.send(String::from_utf8_lossy(&buf).into_owned());
                let _ = sock.write_all(response.as_bytes());
            }
        });
        (port, rx)
    }

    const OK_RESPONSE: &str = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";

    /// Jellyfin rewrites a signed-in device's row when any of these change.
    #[test]
    fn requests_keep_naming_this_app_version_and_device() {
        crate::platform::init_core();
        let (port, rx) = one_shot_server(OK_RESPONSE.to_string());
        let url = format!("http://127.0.0.1:{port}");
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let jf = crate::backend::jellyfin::JellyfinService::new();
        let _ = rt.block_on(jf.ping_server_with_timeout(&url, Duration::from_secs(5)));
        let head = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let header = |name: &str| {
            head.lines()
                .find_map(|l| {
                    l.split_once(": ")
                        .filter(|(k, _)| k.eq_ignore_ascii_case(name))
                })
                .map(|(_, v)| v.trim().to_string())
                .unwrap_or_default()
        };
        let version = env!("CARGO_PKG_VERSION");
        let device = if cfg!(target_os = "windows") {
            "Windows Desktop"
        } else if cfg!(target_os = "macos") {
            "macOS Desktop"
        } else {
            "Desktop"
        };
        let id = crate::backend::normalizer::client_device_id(&url);
        let expected = format!(
            "MediaBrowser Client=\"CrustyFin\", Device=\"{device}\", DeviceId=\"{id}\", Version=\"{version}\""
        );
        assert_eq!(header("Authorization"), expected);
        assert_eq!(header("X-Emby-Authorization"), expected);
        assert_eq!(header("User-Agent"), format!("CrustyFin/{version}"));
        assert!(id.starts_with("crustyfin-"));
    }
}

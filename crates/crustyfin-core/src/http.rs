//! HTTP clients for Jellyfin, and what the app knows about whether servers can be reached.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use crate::host_policy::HostPolicy;

fn sort_addrs_prefer_ipv4(addrs: &mut [SocketAddr]) {
    // Prefer IPv4 on dual-stack hosts so broken/blackholed IPv6 doesn't stall connections
    // (IPv6 addresses are retained after IPv4 as a fallback).
    addrs.sort_by_key(|a| if a.is_ipv4() { 0u8 } else { 1u8 });
}

#[derive(Debug)]
struct PreferIpv4Resolver;

impl reqwest::dns::Resolve for PreferIpv4Resolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async move {
            let mut addrs: Vec<SocketAddr> =
                tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            sort_addrs_prefer_ipv4(&mut addrs);
            let iter: reqwest::dns::Addrs = Box::new(addrs.into_iter());
            Ok(iter)
        })
    }
}

pub fn build_reqwest_client(request_timeout: Option<Duration>) -> reqwest::Client {
    build_reqwest_client_with_redirect(request_timeout, true)
}

pub fn build_reqwest_client_with_redirect(
    request_timeout: Option<Duration>,
    follow_redirects: bool,
) -> reqwest::Client {
    let policy = if follow_redirects {
        reqwest::redirect::Policy::default()
    } else {
        reqwest::redirect::Policy::none()
    };
    build_reqwest_client_with_policy(request_timeout, policy)
}

/// Client for credentialed Jellyfin API calls.
///
/// Redirects are followed only within the same origin, including scheme and port. reqwest strips the standard `Authorization` header on cross-host
/// redirects but not custom headers such as `X-Emby-Authorization`, which also carries the token,
/// so cross-host hops are refused outright.
pub fn build_api_client(request_timeout: Option<Duration>) -> reqwest::Client {
    build_api_client_with(request_timeout, crate::platform().host_policy.clone())
}

fn build_api_client_with(
    request_timeout: Option<Duration>,
    hosts: Option<Arc<HostPolicy>>,
) -> reqwest::Client {
    build_reqwest_client_with_policy(request_timeout, same_origin_only(hosts))
}

/// Client for sockets, with the same redirect rules. A socket starts as an HTTP/1.1 request, so
/// that is all it offers: with HTTP/2 on offer a server would pick that. It has no time limit,
/// because a socket stays open.
pub(crate) fn build_link_client() -> reqwest::Client {
    let policy = same_origin_only(crate::platform().host_policy.clone());
    build(client_builder(&[HTTP_1]).http1_only(), None, policy)
}

fn same_origin_only(hosts: Option<Arc<HostPolicy>>) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= 10 {
            return attempt.error("too many redirects");
        }
        let Some(prev) = attempt.previous().last() else {
            return attempt.follow();
        };
        let next = attempt.url();
        if next.origin() == prev.origin() {
            if hosts
                .as_ref()
                .is_some_and(|hosts| !hosts.allows_hop(&attempt.previous()[0], next))
            {
                return attempt.error("refusing a redirect away from the server's address");
            }
            attempt.follow()
        } else {
            attempt.error("refusing cross-origin redirect for an authenticated request")
        }
    })
}

/// The protocols a server may pick from, by their names in TLS.
const HTTP_1: &[u8] = b"http/1.1";
const HTTP_2: &[u8] = b"h2";

/// The desktop's TLS works out `protocols` from the client's own settings.
#[cfg(not(target_os = "android"))]
fn client_builder(_protocols: &[&[u8]]) -> reqwest::ClientBuilder {
    reqwest::Client::builder()
}

/// Checks certificates the way Android does, so the ones its owner installed count. The app must
/// give `rustls-platform-verifier` its Android context before the first connection.
#[cfg(target_os = "android")]
fn client_builder(protocols: &[&[u8]]) -> reqwest::ClientBuilder {
    use rustls_platform_verifier::BuilderVerifierExt;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .and_then(|builder| builder.with_platform_verifier())
        .expect("ring supports the default TLS versions")
        .with_no_client_auth();
    // reqwest leaves this list as it is, whatever protocols its own settings allow.
    config.alpn_protocols = protocols.iter().map(|p| p.to_vec()).collect();
    reqwest::Client::builder().use_preconfigured_tls(config)
}

/// Sends a request unless `hosts` rules out its address, in which case nothing is contacted.
pub(crate) async fn send_checked(
    request: reqwest::RequestBuilder,
    hosts: Option<&HostPolicy>,
) -> reqwest::Result<reqwest::Response> {
    let Some(hosts) = hosts else {
        return request.send().await;
    };
    let (client, request) = request.build_split();
    let request = request?;
    if hosts.allows(request.url()) {
        return client.execute(request).await;
    }
    log::warn!(
        "Refused to contact {}",
        request.url().origin().ascii_serialization()
    );
    // reqwest has no public way to make an error, so this one says only that nothing was sent.
    Err(client
        .get("")
        .build()
        .expect_err("an empty address is refused"))
}

/// Like [`build_reqwest_client`] but with an explicit redirect policy, e.g. one that refuses
/// cross-origin hops (API calls carrying credentials) or pins trusted hosts (updater downloads).
pub fn build_reqwest_client_with_policy(
    request_timeout: Option<Duration>,
    redirect_policy: reqwest::redirect::Policy,
) -> reqwest::Client {
    build(client_builder(&[HTTP_2, HTTP_1]), request_timeout, redirect_policy)
}

fn build(
    builder: reqwest::ClientBuilder,
    request_timeout: Option<Duration>,
    redirect_policy: reqwest::redirect::Policy,
) -> reqwest::Client {
    let mut builder = builder
        .user_agent(crate::platform().identity.user_agent())
        .pool_max_idle_per_host(16)
        .connect_timeout(Duration::from_secs(5))
        .dns_resolver(Arc::new(PreferIpv4Resolver))
        .redirect(redirect_policy);
    if let Some(t) = request_timeout {
        builder = builder.timeout(t);
    }
    builder
        .build()
        .expect("Could not construct the HTTP client with the specified redirect policy")
}

// --- Transient image failure tracking ---------------------------------------------------------
//
// The UI's image caches memoise failed loads for the life of the cache, so an image that failed
// while the server was briefly unreachable would stay blank until restart. The image client
// records URIs that failed for transient reasons (network error, 5xx, 408, 429; never 404), and
// once any request to a server succeeds again the UI evicts those entries so they reload.

const MAX_TRACKED_IMAGE_FAILURES: usize = 4096;
static TRANSIENT_IMAGE_FAILURES: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashSet<String>>,
> = std::sync::LazyLock::new(Default::default);
static IMAGE_RETRY_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn is_transient_status(code: u16) -> bool {
    code >= 500 || code == 408 || code == 429
}

pub fn record_transient_image_failure(uri: &str) {
    let mut set = TRANSIENT_IMAGE_FAILURES
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if set.len() < MAX_TRACKED_IMAGE_FAILURES {
        set.insert(uri.to_string());
    }
}

static NETWORK_TROUBLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Record that a request failed at the transport level (refused, timed out, DNS...). The UI's
/// connectivity monitor then probes the active server to decide whether it is really offline.
pub fn note_network_trouble() {
    NETWORK_TROUBLE.store(true, std::sync::atomic::Ordering::Release);
}

/// Return (and clear) whether any transport failure was seen since the last call.
pub fn take_network_trouble() -> bool {
    NETWORK_TROUBLE.swap(false, std::sync::atomic::Ordering::AcqRel)
}

/// Call after any successful server response: arms a retry of images that failed transiently.
pub fn note_server_reachable() {
    let pending = !TRANSIENT_IMAGE_FAILURES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_empty();
    if pending {
        IMAGE_RETRY_READY.store(true, std::sync::atomic::Ordering::Release);
    }
}

/// If the server has been reachable again since images failed, return (and forget) their URIs so
/// the caller can evict them from the image caches.
pub fn take_retryable_image_failures() -> Vec<String> {
    if !IMAGE_RETRY_READY.swap(false, std::sync::atomic::Ordering::AcqRel) {
        return Vec::new();
    }
    TRANSIENT_IMAGE_FAILURES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .drain()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    #[test]
    fn sort_addrs_prefer_ipv4_places_ipv4_before_ipv6() {
        let v6_a = SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 443);
        let v6_b = SocketAddr::new(
            IpAddr::V6("2606:4700:3036::ac43:a8b4".parse().unwrap()),
            443,
        );
        let v4_a = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(104, 21, 79, 22)), 443);
        let v4_b = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(172, 67, 168, 180)), 443);

        let mut addrs = vec![v6_a, v4_a, v6_b, v4_b];
        sort_addrs_prefer_ipv4(&mut addrs);

        assert_eq!(addrs, vec![v4_a, v4_b, v6_a, v6_b]);
    }

    /// Minimal one-shot HTTP server on 127.0.0.1: replies with `response` and reports the request head.
    fn one_shot_server(response: String) -> (u16, std::sync::mpsc::Receiver<String>) {
        server(vec![response])
    }

    fn two_shot_server(first: String, second: String) -> (u16, std::sync::mpsc::Receiver<String>) {
        server(vec![first, second])
    }

    fn server(responses: Vec<String>) -> (u16, std::sync::mpsc::Receiver<String>) {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for response in responses {
                let Ok((mut sock, _)) = listener.accept() else {
                    return;
                };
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

    fn redirect_to(location: &str) -> String {
        format!(
            "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
    }

    const OK_RESPONSE: &str = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";

    #[test]
    fn api_client_refuses_cross_origin_redirects() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let send = |url: String| {
            rt.block_on(async {
                build_api_client(Some(Duration::from_secs(5)))
                    .get(url)
                    .header("X-Emby-Authorization", "MediaBrowser Token=\"secret\"")
                    .send()
                    .await
            })
        };

        // Different ports on one host may belong to different servers.
        let (b_port, b_rx) = one_shot_server(OK_RESPONSE.to_string());
        let (a_port, _a_rx) =
            one_shot_server(redirect_to(&format!("http://127.0.0.1:{b_port}/next")));
        assert!(send(format!("http://127.0.0.1:{a_port}/start")).is_err());
        assert!(b_rx.recv_timeout(Duration::from_millis(500)).is_err());

        // Different host name: refused before the token header can reach the other host.
        let (c_port, c_rx) = one_shot_server(OK_RESPONSE.to_string());
        let (d_port, _d_rx) =
            one_shot_server(redirect_to(&format!("http://localhost:{c_port}/steal")));
        assert!(send(format!("http://127.0.0.1:{d_port}/start")).is_err());
        assert!(
            c_rx.recv_timeout(Duration::from_millis(500)).is_err(),
            "cross-host target was contacted"
        );
    }

    #[test]
    fn a_host_policy_is_checked_before_anything_is_contacted() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let send = |url: String, hosts: HostPolicy| {
            let hosts = Arc::new(hosts);
            rt.block_on(async {
                let client =
                    build_api_client_with(Some(Duration::from_secs(5)), Some(hosts.clone()));
                send_checked(client.get(url), Some(&hosts)).await
            })
        };
        let origin = |port: u16| reqwest::Url::parse(&format!("http://127.0.0.1:{port}")).unwrap();

        // A listed origin answers, so the refusals below are the policy's doing.
        let (port, _rx) = one_shot_server(OK_RESPONSE.to_string());
        let res = send(
            format!("http://127.0.0.1:{port}/a"),
            HostPolicy::only(vec![origin(port)]),
        );
        assert_eq!(res.unwrap().status(), 200);

        let (port, rx) = one_shot_server(OK_RESPONSE.to_string());
        assert!(
            send(
                format!("http://127.0.0.1:{port}/a"),
                HostPolicy::only(vec![origin(1)])
            )
            .is_err()
        );
        assert!(rx.recv_timeout(Duration::from_millis(500)).is_err());

        // A redirect may move within the server's own path, but not out to a neighbour's.
        for (location, followed) in [("/jf/b", true), ("/other/b", false), ("/jf/../b", false)] {
            let (port, rx) = two_shot_server(redirect_to(location), OK_RESPONSE.to_string());
            let hosts = HostPolicy::any_host();
            hosts.set_bases(vec![origin(port).join("/jf").unwrap()]);
            let res = send(format!("http://127.0.0.1:{port}/jf/a"), hosts);
            assert_eq!(res.is_ok(), followed, "{location}");
            assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok());
            assert_eq!(
                rx.recv_timeout(Duration::from_millis(500)).is_ok(),
                followed,
                "{location}"
            );
        }
    }
}

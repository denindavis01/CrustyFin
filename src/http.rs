use anyhow::Result;
use futures::{FutureExt, future::BoxFuture};
use gpui::http_client::{self, AsyncBody, HttpClient, RedirectPolicy, Response};
use std::io::Read;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;

const MAX_CONCURRENT_IMAGE_HTTP: usize = 16;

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
            let mut addrs: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .collect();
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
    let mut builder = reqwest::Client::builder()
        .user_agent(concat!("CrustyFin/", env!("CARGO_PKG_VERSION")))
        .pool_max_idle_per_host(16)
        .connect_timeout(Duration::from_secs(5))
        .dns_resolver(Arc::new(PreferIpv4Resolver));
    if !follow_redirects {
        builder = builder.redirect(reqwest::redirect::Policy::none());
    }
    if let Some(t) = request_timeout {
        builder = builder.timeout(t);
    }
    builder.build().unwrap_or_else(|err| {
        log::error!("Failed constructing hardened reqwest client ({err:#}); falling back");
        reqwest::Client::new()
    })
}

pub struct ReqwestHttpClient {
    client: reqwest::Client,
    no_redirect_client: reqwest::Client,
    user_agent: http_client::http::HeaderValue,
    semaphore: Arc<Semaphore>,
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
            semaphore: Arc::new(Semaphore::new(MAX_CONCURRENT_IMAGE_HTTP)),
        })
    }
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
        let semaphore = self.semaphore.clone();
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
            let _permit = semaphore.acquire_owned().await?;
            let method = reqwest::Method::from_bytes(req.method().as_str().as_bytes())?;
            let uri = req.uri().to_string();

            let mut builder = client.request(method, &uri);
            for (name, val) in req.headers() {
                if let Ok(rn) = reqwest::header::HeaderName::from_bytes(name.as_str().as_bytes()) {
                    if let Ok(rv) = reqwest::header::HeaderValue::from_bytes(val.as_bytes()) {
                        builder = builder.header(rn, rv);
                    }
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

            let resp = builder.send().await?;
            let status = http_client::StatusCode::from_u16(resp.status().as_u16())?;
            let mut resp_builder = Response::builder().status(status);
            for (k, v) in resp.headers() {
                resp_builder = resp_builder.header(k.as_str(), v.as_bytes());
            }
            let bytes = resp.bytes().await?;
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
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    #[test]
    fn sort_addrs_prefer_ipv4_places_ipv4_before_ipv6() {
        let v6_a = SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 443);
        let v6_b = SocketAddr::new(IpAddr::V6("2606:4700:3036::ac43:a8b4".parse().unwrap()), 443);
        let v4_a = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(104, 21, 79, 22)), 443);
        let v4_b = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(172, 67, 168, 180)), 443);

        let mut addrs = vec![v6_a, v4_a, v6_b, v4_b];
        sort_addrs_prefer_ipv4(&mut addrs);

        assert_eq!(addrs, vec![v4_a, v4_b, v6_a, v6_b]);
    }
}

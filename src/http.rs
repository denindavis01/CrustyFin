use anyhow::Result;
use futures::{FutureExt, future::BoxFuture};
use gpui::http_client::{self, AsyncBody, HttpClient, RedirectPolicy, Response};
use std::io::Read;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;

const MAX_CONCURRENT_IMAGE_HTTP: usize = 16;

pub struct ReqwestHttpClient {
    client: reqwest::Client,
    user_agent: http_client::http::HeaderValue,
    semaphore: Arc<Semaphore>,
}

impl ReqwestHttpClient {
    pub fn new() -> Arc<Self> {
        let client = reqwest::Client::builder()
            .user_agent("CrustyFin/0.1.0")
            .pool_max_idle_per_host(16)
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Arc::new(Self {
            client,
            user_agent: http_client::http::HeaderValue::from_static("CrustyFin/0.1.0"),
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
        let client = self.client.clone();
        let semaphore = self.semaphore.clone();
        let follow_redirects = req
            .extensions()
            .get::<RedirectPolicy>()
            .cloned()
            .unwrap_or(RedirectPolicy::FollowAll);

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

            let _ = follow_redirects;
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

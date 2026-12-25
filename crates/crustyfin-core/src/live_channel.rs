//! Giving back a Live TV channel the server opened.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::jellyfin::JellyfinService;
use crate::models::LiveStreamInfo;

/// A channel tuned for this app, and what to play.
#[derive(Debug, Clone)]
pub struct TunedChannel {
    pub stream: LiveStreamInfo,
    pub hold: ChannelHold,
}

/// Keeps a tuned channel. The tuner is in use until each viewer has closed it, and a second close
/// counts as another viewer's. So a hold closes its channel exactly once: when told to, or when
/// its last clone is dropped, whatever the reason nothing was played.
#[derive(Clone, Default)]
pub struct ChannelHold(Option<Arc<Open>>);

struct Open {
    jf: JellyfinService,
    server_url: String,
    token: String,
    live_stream_id: String,
    done: AtomicBool,
}

impl ChannelHold {
    /// `live_stream_id` is empty when the server has nothing to close.
    pub(crate) fn new(
        jf: &JellyfinService,
        server_url: &str,
        token: &str,
        live_stream_id: Option<&str>,
    ) -> Self {
        Self(live_stream_id.map(|id| {
            Arc::new(Open {
                jf: jf.clone(),
                server_url: server_url.to_owned(),
                token: token.to_owned(),
                live_stream_id: id.to_owned(),
                done: AtomicBool::new(false),
            })
        }))
    }

    /// Close it now. Only the first call does anything.
    pub async fn close(&self) {
        if let Some(open) = self.0.as_ref().filter(|open| open.is_first()) {
            open.request().await;
        }
    }

    /// Like [`Self::close`], without waiting.
    pub fn close_soon(&self) {
        if let Some(open) = self.0.as_ref().filter(|open| open.is_first()) {
            open.spawn_request();
        }
    }

    /// Someone goes on watching in a player this app knows nothing more about.
    pub fn let_go(&self) {
        if let Some(open) = &self.0 {
            open.is_first();
        }
    }
}

impl Open {
    fn is_first(&self) -> bool {
        !self.done.swap(true, Ordering::AcqRel)
    }

    fn request(&self) -> impl Future<Output = ()> + Send + 'static {
        let (jf, url) = (self.jf.clone(), self.server_url.clone());
        let (token, id) = (self.token.clone(), self.live_stream_id.clone());
        async move {
            let mut sent = jf.close_live_stream(&url, &id, &token).await;
            // Once more, but only if the first never got there.
            if sent.as_ref().is_err_and(never_arrived) {
                tokio::time::sleep(Duration::from_millis(200)).await;
                sent = jf.close_live_stream(&url, &id, &token).await;
            }
            if let Err(err) = sent {
                log::warn!("Couldn't close a Live TV channel: {err:#}");
            }
        }
    }

    fn spawn_request(&self) {
        crate::tokio_rt::runtime().spawn(self.request());
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        if self.is_first() {
            self.spawn_request();
        }
    }
}

fn never_arrived(err: &anyhow::Error) -> bool {
    err.downcast_ref::<reqwest::Error>()
        .is_some_and(reqwest::Error::is_connect)
}

impl std::fmt::Debug for ChannelHold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let id = self.0.as_ref().map(|open| &open.live_stream_id);
        f.debug_tuple("ChannelHold").field(&id).finish()
    }
}

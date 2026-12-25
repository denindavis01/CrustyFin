//! The device that is controlled: a link to each server, and what it can do.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::json;
use tokio::sync::watch;

use super::RemoteAction;
use super::link::{Link, OnEvent, Patience, Shared, post_capabilities};
use crate::jellyfin::JellyfinService;
use crate::normalizer::normalize_server_url;

/// Where a link goes and who it signs in as.
#[derive(Clone, PartialEq, Eq)]
pub struct LinkAddress {
    /// The id the server is saved under.
    pub server_id: String,
    pub url: String,
    pub user_id: String,
    pub token: String,
}

/// What remotes are told this device can do. It only decides what they show: the server passes
/// on everything, so the device checks each command too.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteCapabilities {
    pub plays_video: bool,
    pub volume: bool,
    pub fullscreen: bool,
}

impl RemoteCapabilities {
    pub(super) fn body(&self, controllable: bool) -> serde_json::Value {
        let mut commands = Vec::new();
        if self.plays_video {
            commands.push("PlayState");
            if self.volume {
                commands.extend([
                    "SetVolume",
                    "VolumeUp",
                    "VolumeDown",
                    "Mute",
                    "Unmute",
                    "ToggleMute",
                ]);
            }
            commands.extend(["SetAudioStreamIndex", "SetSubtitleStreamIndex"]);
            if self.fullscreen {
                commands.push("ToggleFullscreen");
            }
        }
        let media: &[&str] = if self.plays_video { &["Video"] } else { &[] };
        json!({
            "PlayableMediaTypes": media,
            "SupportedCommands": commands,
            "SupportsMediaControl": controllable,
            "SupportsPersistentIdentifier": true,
        })
    }
}

/// Something a remote asked for, and the server it asked through.
#[derive(Debug, Clone)]
pub struct RemoteCommand {
    pub server_id: String,
    pub action: RemoteAction,
    pub(super) current: Arc<AtomicBool>,
}

impl RemoteCommand {
    /// False once this device has left that server: signed out, switched profile, or turned
    /// remote control off. A link that dropped and came back is still the same one.
    pub fn is_current(&self) -> bool {
        self.current.load(Ordering::Acquire)
    }
}

/// Not printable: it can hold a token.
#[derive(Clone)]
pub enum RemoteEvent {
    Command(RemoteCommand),
    /// Remotes can see this device on that server now. The server forgot what was playing while
    /// the link was down, so report it again.
    Ready {
        server_id: String,
    },
    /// See [`RemoteTarget::blocked`].
    StatusChanged,
    /// The server no longer accepts this sign-in, and said so twice.
    SignInRefused {
        server_id: String,
        token: String,
    },
}

struct Held {
    address: LinkAddress,
    current: Arc<AtomicBool>,
    blocked: Arc<AtomicBool>,
    closing: watch::Sender<bool>,
}

impl Held {
    fn close(&self) {
        self.current.store(false, Ordering::Release);
        self.closing.send_replace(true);
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.close();
    }
}

/// Keeps this device controllable on every server it is told about.
pub struct RemoteTarget {
    shared: Shared,
    capabilities: watch::Sender<RemoteCapabilities>,
    links: Mutex<Vec<Held>>,
}

impl RemoteTarget {
    /// `on_event` is called from the network threads and must return at once.
    pub fn new(
        jf: Arc<JellyfinService>,
        capabilities: RemoteCapabilities,
        on_event: impl Fn(RemoteEvent) + Send + Sync + 'static,
    ) -> Self {
        Self::with_patience(jf, capabilities, Arc::new(on_event), Patience::default())
    }

    pub(super) fn with_patience(
        jf: Arc<JellyfinService>,
        capabilities: RemoteCapabilities,
        on_event: OnEvent,
        patience: Patience,
    ) -> Self {
        let (tx, rx) = watch::channel(capabilities);
        Self {
            shared: Shared {
                client: crate::http::build_link_client(),
                jf,
                capabilities: rx,
                on_event,
                patience,
            },
            capabilities: tx,
            links: Mutex::default(),
        }
    }

    fn links(&self) -> MutexGuard<'_, Vec<Held>> {
        self.links.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Link to exactly these servers. The ones that stay the same are left alone, so call it as
    /// often as you like.
    pub fn set_servers(&self, mut wanted: Vec<LinkAddress>) {
        for address in &mut wanted {
            address.url = normalize_server_url(&address.url);
        }
        wanted.retain(|a| !a.url.is_empty() && !a.token.is_empty() && !a.user_id.is_empty());
        let mut links = self.links();
        links.retain(|held| wanted.contains(&held.address));
        for address in wanted {
            if links.iter().any(|held| held.address == address) {
                continue;
            }
            let (closing, on_closing) = watch::channel(false);
            let held = Held {
                address: address.clone(),
                current: Arc::new(AtomicBool::new(true)),
                blocked: Arc::default(),
                closing,
            };
            let link = Link {
                shared: self.shared.clone(),
                address,
                current: held.current.clone(),
                blocked: held.blocked.clone(),
                closing: on_closing,
            };
            links.push(held);
            crate::tokio_rt::runtime().spawn(link.run());
        }
    }

    /// Close the links and tell the servers that this device can't be controlled any more.
    pub fn turn_off(&self) {
        let left = std::mem::take(&mut *self.links());
        let body = self.capabilities.borrow().body(false);
        for held in left {
            let (shared, address, body) = (self.shared.clone(), held.address.clone(), body.clone());
            crate::tokio_rt::runtime()
                .spawn(async move { post_capabilities(&shared, &address, body).await });
        }
    }

    pub fn set_capabilities(&self, capabilities: RemoteCapabilities) {
        self.capabilities.send_if_modified(|now| {
            let changed = *now != capabilities;
            *now = capabilities;
            changed
        });
    }

    /// The servers whose socket doesn't get through though they answer otherwise, by the id they
    /// are saved under. Usually a proxy in between doesn't pass WebSockets on.
    pub fn blocked(&self) -> Vec<String> {
        self.links()
            .iter()
            .filter(|held| held.blocked.load(Ordering::Acquire))
            .map(|held| held.address.server_id.clone())
            .collect()
    }
}

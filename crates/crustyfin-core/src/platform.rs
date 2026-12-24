//! What the app tells the core about the device it runs on.

use std::sync::{Arc, LazyLock, OnceLock, RwLock};

use crate::host_policy::HostPolicy;

/// How this installation names itself to Jellyfin. Jellyfin rewrites a signed-in device's row
/// when the device or version changes, so these stay the same between runs.
#[derive(Debug, Clone)]
pub struct ClientIdentity {
    pub client: String,
    pub device_name: String,
    /// The start of a newly made device id.
    pub device_id_prefix: String,
    /// This computer's name. It seeds a new device id, and see [`use_computer_name`].
    pub host_label: Option<String>,
    pub version: String,
}

impl ClientIdentity {
    /// The desktop app's identity, on the system it was built for.
    pub fn desktop(version: &str) -> Self {
        let (device_name, prefix) = if cfg!(target_os = "macos") {
            ("macOS Desktop", "crustyfin-mac")
        } else if cfg!(target_os = "windows") {
            ("Windows Desktop", "crustyfin-win")
        } else {
            ("Desktop", "crustyfin-desktop")
        };
        Self {
            client: "CrustyFin".into(),
            device_name: device_name.into(),
            device_id_prefix: prefix.into(),
            host_label: computer_name(),
            version: version.into(),
        }
    }

    pub fn user_agent(&self) -> String {
        format!("{}/{}", self.client, self.version)
    }
}

#[derive(Debug, Clone)]
pub struct CorePlatform {
    pub identity: ClientIdentity,
    /// How much of the database SQLite may map into memory; 0 turns that off.
    pub sqlite_mmap_bytes: u64,
    /// Which addresses may be contacted; `None`, as on the desktop, leaves it to the redirect rules
    /// of each client.
    pub host_policy: Option<Arc<HostPolicy>>,
    /// How big cards are until someone chooses, in percent of their usual size.
    pub card_pct: u8,
}

impl CorePlatform {
    pub fn desktop(version: &str) -> Self {
        Self {
            identity: ClientIdentity::desktop(version),
            sqlite_mmap_bytes: 256 * 1024 * 1024,
            host_policy: None,
            card_pct: crate::models::HOME_CARD_PCT_DEFAULT,
        }
    }
}

/// What this computer is called, if it has a name.
fn computer_name() -> Option<String> {
    let name = if cfg!(target_os = "windows") {
        std::env::var("COMPUTERNAME").ok()
    } else if cfg!(target_os = "macos") {
        let asked = std::process::Command::new("/usr/sbin/scutil")
            .args(["--get", "ComputerName"])
            .output();
        asked.ok().and_then(|out| String::from_utf8(out.stdout).ok())
    } else {
        std::fs::read_to_string("/proc/sys/kernel/hostname").ok()
    };
    name.map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("localhost"))
}

/// The name servers are given instead of [`ClientIdentity::device_name`], when there is one.
static OWN_NAME: RwLock<Option<String>> = RwLock::new(None);

/// Whether servers this installation is signed in to see it under the computer's own name, so
/// that a remote can tell two of them apart.
pub fn use_computer_name(on: bool) {
    let name = platform().identity.host_label.clone().filter(|_| on);
    *OWN_NAME.write().unwrap_or_else(|e| e.into_inner()) = name;
}

pub(crate) fn own_name() -> Option<String> {
    OWN_NAME.read().unwrap_or_else(|e| e.into_inner()).clone()
}

static PLATFORM: OnceLock<CorePlatform> = OnceLock::new();
/// What tests see, since they don't call [`init`].
static UNINITIALIZED: LazyLock<CorePlatform> =
    LazyLock::new(|| CorePlatform::desktop("0.0.0-uninit"));

/// Call once, before opening the cache or talking to a server. Later calls change nothing.
pub fn init(platform: CorePlatform) {
    if PLATFORM.set(platform).is_err() {
        log::debug!("The core was already set up");
    }
}

pub fn platform() -> &'static CorePlatform {
    PLATFORM.get().unwrap_or(&UNINITIALIZED)
}

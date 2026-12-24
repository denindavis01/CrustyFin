//! Remote control through Jellyfin: a phone asks the server, and the server passes it on to the
//! device over a socket. [`RemoteTarget`] is the device's side, [`control`] the phone's.

pub mod control;
mod link;
mod message;
mod target;
#[cfg(test)]
mod tests;
mod title;

pub use message::RemoteAction;
pub use target::{LinkAddress, RemoteCapabilities, RemoteCommand, RemoteEvent, RemoteTarget};
pub use title::{FoundTitle, TitleAt};

/// The saved setting. It belongs to the device, not to a profile, and is on until someone turns
/// it off.
const ENABLED: &str = "remote_control";
/// Set once the device has said that it can be controlled.
const INTRODUCED: &str = "remote_control_introduced";

/// Whether this device lets itself be controlled.
pub fn enabled(cache: &crate::cache::CacheManager) -> bool {
    !matches!(cache.get_setting(ENABLED), Ok(Some(value)) if value == "off")
}

pub fn set_enabled(cache: &crate::cache::CacheManager, on: bool) -> anyhow::Result<()> {
    cache.set_setting(ENABLED, if on { "on" } else { "off" })
}

/// Whether to tell people about remote control now. True once in the life of an installation.
pub fn introduce(cache: &crate::cache::CacheManager) -> bool {
    !matches!(cache.get_setting(INTRODUCED), Ok(Some(_)))
        && cache.set_setting(INTRODUCED, "yes").is_ok()
}

fn ticks_to_secs(ticks: i64) -> f64 {
    ticks.max(0) as f64 / 10_000_000.0
}

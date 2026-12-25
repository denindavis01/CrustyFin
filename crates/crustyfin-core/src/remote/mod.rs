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
/// Set once people know that the device can be controlled.
const INTRODUCED: &str = "remote_control_known";

/// Whether this device lets itself be controlled.
pub fn enabled(cache: &crate::cache::CacheManager) -> bool {
    !matches!(cache.get_setting(ENABLED), Ok(Some(value)) if value == "off")
}

pub fn set_enabled(cache: &crate::cache::CacheManager, on: bool) -> anyhow::Result<()> {
    cache.set_setting(ENABLED, if on { "on" } else { "off" })
}

/// Whether people were told about remote control. That happens once in the life of an installation.
pub fn introduced(cache: &crate::cache::CacheManager) -> bool {
    matches!(cache.get_setting(INTRODUCED), Ok(Some(_)))
}

pub fn set_introduced(cache: &crate::cache::CacheManager) -> anyhow::Result<()> {
    cache.set_setting(INTRODUCED, "yes")
}

fn ticks_to_secs(ticks: i64) -> f64 {
    ticks.max(0) as f64 / 10_000_000.0
}

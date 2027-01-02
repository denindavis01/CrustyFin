//! Everything CrustyFin does that isn't on screen: talking to Jellyfin, the saved data, and
//! turning what servers return into what the app shows. The desktop and Android apps share it.

pub mod audio_ranker;
pub mod cache;
pub mod chapters;
pub mod credits;
pub mod cues;
pub mod downloads;
pub mod federation;
pub mod host_policy;
pub mod http;
pub mod i18n;
pub mod jellyfin;
pub mod languages;
pub mod library;
pub mod live_channel;
pub mod metadata;
pub mod models;
pub mod normalizer;
mod platform;
pub mod playback;
pub mod player_prefs;
pub mod progress;
pub mod quality;
pub mod releases;
pub mod remote;
pub mod reporter;
pub mod secrets;
pub mod store;
pub mod theme;
pub mod tokio_rt;
pub mod upcoming;

pub use platform::{ClientIdentity, CorePlatform, init, platform, use_computer_name};

#[cfg(test)]
mod reporter_tests;

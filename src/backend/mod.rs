pub mod app_updater;
pub mod frame_pacer;
#[cfg(target_os = "linux")]
pub mod gl_offscreen;
pub mod gl_policy;
pub mod inbuilt_player;
pub mod mpv_runner;
pub mod lower_quality;
pub mod track_map;
pub mod wake_lock;

pub use crustyfin_core::{
    audio_ranker, cache, chapters, credits, federation, jellyfin, languages, metadata, models, normalizer,
    upcoming,
};

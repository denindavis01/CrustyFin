#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod app_updater;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod audio_ranker;
pub mod cache;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod inbuilt_player;
pub mod jellyfin;
pub mod metadata;
pub mod models;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod mpv_runner;
pub mod normalizer;

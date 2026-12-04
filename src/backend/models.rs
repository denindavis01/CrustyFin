#![allow(dead_code)]

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedItem {
    pub id: String,
    pub name: String,
    pub media_type: String,
    pub container: String,
    pub primary_image_tag: Option<String>,
    pub playback_position_ticks: i64,
    pub run_time_ticks: i64,
    pub local_path: Option<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JellyfinSession {
    pub server_url: String,
    pub user_id: String,
    pub username: String,
    pub token: String,
    pub server_name: Option<String>,
    pub server_id: Option<String>,
    pub primary_image_tag: Option<String>,
    #[serde(default)]
    pub local_url: Option<String>,
    #[serde(default)]
    pub remote_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JellyfinServer {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub local_url: Option<String>,
    #[serde(default)]
    pub remote_url: Option<String>,
    pub last_connected: Option<String>,
    pub last_user_id: Option<String>,
    pub last_username: Option<String>,
    pub ping_ms: Option<u64>,
    pub version: Option<String>,
}

impl JellyfinServer {
    /// Resolve cleaned `(local_url, remote_url)` slots, inferring from `self.url`
    /// when explicit slots are absent (such as legacy single-URL database rows).
    pub fn normalized_endpoints(&self) -> (Option<String>, Option<String>) {
        let mut local = self
            .local_url
            .as_deref()
            .map(super::normalizer::normalize_server_url)
            .filter(|u| !u.is_empty());
        let mut remote = self
            .remote_url
            .as_deref()
            .map(super::normalizer::normalize_server_url)
            .filter(|u| !u.is_empty());

        let fallback = super::normalizer::normalize_server_url(&self.url);
        if !fallback.is_empty() && local.is_none() && remote.is_none() {
            if super::normalizer::is_probable_local_url(&fallback) {
                local = Some(fallback);
            } else {
                remote = Some(fallback);
            }
        } else if !fallback.is_empty() {
            let matches_local = local
                .as_deref()
                .map(|l| super::normalizer::server_urls_equal(l, &fallback))
                .unwrap_or(false);
            let matches_remote = remote
                .as_deref()
                .map(|r| super::normalizer::server_urls_equal(r, &fallback))
                .unwrap_or(false);
            if !matches_local && !matches_remote {
                if super::normalizer::is_probable_local_url(&fallback) && local.is_none() {
                    local = Some(fallback);
                } else if remote.is_none() {
                    remote = Some(fallback);
                }
            }
        }

        if let (Some(l), Some(r)) = (&local, &remote) {
            if super::normalizer::server_urls_equal(l, r) {
                remote = None;
            }
        }

        (local, remote)
    }

    /// Return ordered endpoints `(is_local, url)` with the local LAN endpoint
    /// always prioritized before the remote HTTPS endpoint.
    pub fn endpoints_prioritized(&self) -> Vec<(bool, String)> {
        let (local, remote) = self.normalized_endpoints();
        let mut out = Vec::new();
        if let Some(l) = local {
            out.push((true, l));
        }
        if let Some(r) = remote {
            out.push((false, r));
        }
        if out.is_empty() {
            let clean = super::normalizer::normalize_server_url(&self.url);
            if !clean.is_empty() {
                out.push((super::normalizer::is_probable_local_url(&clean), clean));
            }
        }
        out
    }

    pub fn has_dual_endpoints(&self) -> bool {
        let (l, r) = self.normalized_endpoints();
        l.is_some() && r.is_some()
    }

    pub fn matches_url(&self, candidate: &str) -> bool {
        let clean = super::normalizer::normalize_server_url(candidate);
        if clean.is_empty() {
            return false;
        }
        if super::normalizer::server_urls_equal(&self.url, &clean) {
            return true;
        }
        let (l, r) = self.normalized_endpoints();
        l.as_deref()
            .map(|u| super::normalizer::server_urls_equal(u, &clean))
            .unwrap_or(false)
            || r.as_deref()
                .map(|u| super::normalizer::server_urls_equal(u, &clean))
                .unwrap_or(false)
    }

    pub fn is_endpoint_local(&self, active_url: &str) -> bool {
        let (local, remote) = self.normalized_endpoints();
        if local
            .as_deref()
            .map(|u| super::normalizer::server_urls_equal(u, active_url))
            .unwrap_or(false)
        {
            return true;
        }
        if remote
            .as_deref()
            .map(|u| super::normalizer::server_urls_equal(u, active_url))
            .unwrap_or(false)
        {
            return false;
        }
        super::normalizer::is_probable_local_url(active_url)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JellyfinPublicUser {
    pub id: String,
    pub name: String,
    pub primary_image_tag: Option<String>,
    pub has_password: Option<bool>,
    pub server_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryView {
    pub id: String,
    pub name: String,
    pub collection_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaStreamTrack {
    pub index: i32,
    pub stream_type: String, // Video, Audio, Subtitle
    pub codec: String,
    pub language: Option<String>,
    pub display_title: Option<String>,
    pub title: Option<String>,
    pub is_default: Option<bool>,
    pub is_forced: Option<bool>,
    pub channels: Option<i32>,
    pub channel_layout: Option<String>,
    pub bit_rate: Option<i64>,
    pub width: Option<i32>,
    pub height: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaSourceItem {
    pub id: String,
    pub name: String,
    pub path: Option<String>,
    pub container: Option<String>,
    pub size: Option<i64>,
    pub bitrate: Option<i64>,
    pub video_type: Option<String>,
    pub media_streams: Vec<MediaStreamTrack>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CastMember {
    pub id: String,
    pub name: String,
    pub role: Option<String>,
    pub member_type: Option<String>,
    pub primary_image_tag: Option<String>,
    pub image_url: Option<String>,
    #[serde(default)]
    pub fallback_image_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonItem {
    pub id: String,
    pub name: String,
    pub series_id: String,
    pub series_name: Option<String>,
    pub season_number: i32,
    pub overview: Option<String>,
    pub poster_url: Option<String>,
    pub backdrop_url: Option<String>,
    pub is_played: Option<bool>,
    pub episode_count: Option<i32>,
    pub primary_image_tag: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaItem {
    pub id: String,
    pub title: String,
    pub series_title: Option<String>,
    pub series_id: Option<String>,
    pub season_id: Option<String>,
    pub season_number: Option<i32>,
    pub episode_number: Option<i32>,
    pub album_artist: Option<String>,
    pub year: i32,
    pub rating: String,
    pub resolution: String, // "4K HDR", "1080p", "720p"
    pub audio_codec: String,
    pub duration_minutes: i64,
    pub playback_position_seconds: Option<i64>,
    pub total_duration_seconds: Option<i64>,
    pub overview: String,
    pub tagline: Option<String>,
    pub original_title: Option<String>,
    pub genres: Vec<String>,
    pub backdrop_url: String,
    pub poster_url: String,
    pub thumb_url: Option<String>,
    pub logo_url: Option<String>,
    pub parent_thumb_item_id: Option<String>,
    pub parent_thumb_image_tag: Option<String>,
    pub is_played: Option<bool>,
    pub is_favorite: Option<bool>,
    pub direct_play_supported: bool,
    pub media_type: Option<String>,
    pub stream_url: Option<String>,
    pub media_sources: Option<Vec<MediaSourceItem>>,
    pub media_streams: Option<Vec<MediaStreamTrack>>,
    pub people: Option<Vec<CastMember>>,
    pub community_rating: Option<f32>,
    pub official_rating: Option<String>,
    pub production_locations: Option<Vec<String>>,
    pub date_created: Option<String>,
    #[serde(default)]
    pub premiere_date: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub album_id: Option<String>,
    #[serde(default)]
    pub artists: Option<Vec<String>>,
    #[serde(default)]
    pub child_count: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicArtist {
    pub id: String,
    pub name: String,
    pub overview: Option<String>,
    pub genres: Vec<String>,
    pub primary_image_tag: Option<String>,
    pub backdrop_image_tags: Option<Vec<String>>,
    pub poster_url: Option<String>,
    pub backdrop_url: Option<String>,
    pub albums_count: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserMediaPreferences {
    pub preferred_audio_language: String,
    pub default_subtitle_mode: String, // "off", "forced", "always"
    pub preferred_subtitle_language: String,
}

impl Default for UserMediaPreferences {
    fn default() -> Self {
        Self {
            preferred_audio_language: "original".to_string(),
            default_subtitle_mode: "off".to_string(),
            preferred_subtitle_language: "eng".to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum PlaybackEngineMode {
    #[default]
    Inbuilt,
    External,
}

fn default_external_player_id() -> String {
    "auto".to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HwdecPlatform {
    Windows,
    MacOs,
    Linux,
}

impl HwdecPlatform {
    pub const fn current() -> Self {
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(target_os = "macos")]
        {
            Self::MacOs
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            Self::Linux
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HwdecOption {
    pub id: &'static str,
    pub label: &'static str,
}

/// Detected host hardware video decoder capabilities used to populate
/// valid `--hwdec` options and pick a safe default per system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HwdecCapabilities {
    pub has_nvdec: bool,
    pub has_d3d11va: bool,
    pub has_videotoolbox: bool,
    pub has_vaapi: bool,
    pub has_vulkan: bool,
}

impl HwdecCapabilities {
    /// Probes and caches the current host system's hardware decoding support.
    pub fn detect() -> &'static Self {
        static CAPS: std::sync::OnceLock<HwdecCapabilities> = std::sync::OnceLock::new();
        CAPS.get_or_init(probe_system_hwdec_capabilities)
    }

    pub fn available_options(&self) -> Vec<HwdecOption> {
        self.available_options_for(HwdecPlatform::current())
    }

    pub fn available_options_for(&self, platform: HwdecPlatform) -> Vec<HwdecOption> {
        let mut opts = Vec::with_capacity(4);
        match platform {
            HwdecPlatform::MacOs => {
                if self.has_videotoolbox {
                    opts.push(HwdecOption {
                        id: "videotoolbox",
                        label: "VideoToolbox (macOS)",
                    });
                }
            }
            HwdecPlatform::Windows => {
                if self.has_nvdec {
                    opts.push(HwdecOption {
                        id: "nvdec",
                        label: "NVDEC (NVIDIA CUDA)",
                    });
                }
                if self.has_d3d11va {
                    opts.push(HwdecOption {
                        id: "d3d11va",
                        label: "D3D11VA (DirectX 11)",
                    });
                }
                if self.has_vulkan {
                    opts.push(HwdecOption {
                        id: "vulkan",
                        label: "Vulkan",
                    });
                }
            }
            HwdecPlatform::Linux => {
                if self.has_nvdec {
                    opts.push(HwdecOption {
                        id: "nvdec",
                        label: "NVDEC (NVIDIA CUDA)",
                    });
                }
                if self.has_vaapi {
                    opts.push(HwdecOption {
                        id: "vaapi",
                        label: "VAAPI",
                    });
                }
                if self.has_vulkan {
                    opts.push(HwdecOption {
                        id: "vulkan",
                        label: "Vulkan",
                    });
                }
            }
        }
        opts.push(HwdecOption {
            id: "auto-safe",
            label: "Auto Safe",
        });
        opts
    }

    pub fn default_hwdec(&self) -> &'static str {
        self.default_hwdec_for(HwdecPlatform::current())
    }

    pub fn default_hwdec_for(&self, platform: HwdecPlatform) -> &'static str {
        match platform {
            HwdecPlatform::MacOs => {
                if self.has_videotoolbox {
                    "videotoolbox"
                } else {
                    "auto-safe"
                }
            }
            HwdecPlatform::Windows => {
                if self.has_nvdec {
                    "nvdec"
                } else if self.has_d3d11va {
                    "d3d11va"
                } else {
                    "auto-safe"
                }
            }
            HwdecPlatform::Linux => {
                if self.has_nvdec {
                    "nvdec"
                } else if self.has_vaapi {
                    "vaapi"
                } else {
                    "auto-safe"
                }
            }
        }
    }

    /// Returns `configured` if it is supported on the current platform, otherwise falls back
    /// to the appropriate platform default (e.g., migrating saved `"nvdec"` off non-NVIDIA hosts).
    pub fn resolve_hwdec(&self, configured: &str) -> &'static str {
        self.resolve_hwdec_for(HwdecPlatform::current(), configured)
    }

    pub fn resolve_hwdec_for(&self, platform: HwdecPlatform, configured: &str) -> &'static str {
        let trimmed = configured.trim();
        if let Some(opt) = self
            .available_options_for(platform)
            .into_iter()
            .find(|opt| opt.id.eq_ignore_ascii_case(trimmed))
        {
            return opt.id;
        }
        self.default_hwdec_for(platform)
    }
}

#[cfg(target_os = "windows")]
fn probe_system_hwdec_capabilities() -> HwdecCapabilities {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ERROR_NOT_FOUND,
    };

    const NVIDIA_VENDOR_ID: u32 = 0x10DE;
    const MICROSOFT_VENDOR_ID: u32 = 0x1414;

    let mut has_nvidia_adapter = false;
    let mut has_hardware_adapter = false;

    if let Ok(factory) = unsafe { CreateDXGIFactory1::<IDXGIFactory1>() } {
        let mut index = 0u32;
        loop {
            match unsafe { factory.EnumAdapters1(index) } {
                Ok(adapter) => {
                    if let Ok(desc) = unsafe { adapter.GetDesc1() } {
                        let is_software = (desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32)) != 0
                            || desc.VendorId == MICROSOFT_VENDOR_ID;
                        if !is_software {
                            has_hardware_adapter = true;
                            if desc.VendorId == NVIDIA_VENDOR_ID {
                                has_nvidia_adapter = true;
                            }
                        }
                    }
                    index += 1;
                }
                Err(err) if err.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(_) => break,
            }
        }
    }

    let system_root = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
    let system32 = system_root.join("System32");
    let has_nvcuda = system32.join("nvcuda.dll").is_file();
    let has_vulkan = system32.join("vulkan-1.dll").is_file();

    HwdecCapabilities {
        has_nvdec: has_nvidia_adapter && has_nvcuda,
        has_d3d11va: has_hardware_adapter,
        has_videotoolbox: false,
        has_vaapi: false,
        has_vulkan,
    }
}

#[cfg(target_os = "macos")]
fn probe_system_hwdec_capabilities() -> HwdecCapabilities {
    HwdecCapabilities {
        has_nvdec: false,
        has_d3d11va: false,
        has_videotoolbox: true,
        has_vaapi: false,
        has_vulkan: false,
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn has_non_nvidia_drm_render_node() -> bool {
    let Ok(entries) = std::fs::read_dir("/dev/dri") else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.starts_with("renderD") {
            continue;
        }
        let vendor_path = format!("/sys/class/drm/{}/device/vendor", name_str);
        match std::fs::read_to_string(&vendor_path) {
            Ok(vendor) if vendor.trim().eq_ignore_ascii_case("0x10de") => continue,
            _ => return true,
        }
    }
    false
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn probe_system_hwdec_capabilities() -> HwdecCapabilities {
    use std::path::Path;

    let has_nvidia_dev =
        Path::new("/dev/nvidiactl").exists() || Path::new("/dev/nvidia0").exists();
    let has_libcuda = [
        "/usr/lib/libcuda.so.1",
        "/usr/lib64/libcuda.so.1",
        "/usr/lib/x86_64-linux-gnu/libcuda.so.1",
        "/usr/lib/aarch64-linux-gnu/libcuda.so.1",
        "/run/opengl-driver/lib/libcuda.so.1",
    ]
    .iter()
    .any(|p| Path::new(p).exists())
        || Path::new("/proc/driver/nvidia/version").exists();
    let has_nvdec = has_nvidia_dev && has_libcuda;

    let has_vaapi = has_non_nvidia_drm_render_node();
    let has_vulkan = [
        "/usr/lib/libvulkan.so.1",
        "/usr/lib64/libvulkan.so.1",
        "/usr/lib/x86_64-linux-gnu/libvulkan.so.1",
        "/usr/lib/aarch64-linux-gnu/libvulkan.so.1",
        "/run/opengl-driver/lib/libvulkan.so.1",
    ]
    .iter()
    .any(|p| Path::new(p).exists());

    HwdecCapabilities {
        has_nvdec,
        has_d3d11va: false,
        has_videotoolbox: false,
        has_vaapi,
        has_vulkan,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MpvEngineSettings {
    pub hwdec: String,
    pub cache_size: String,
    pub audio_passthrough: bool,
    #[serde(default)]
    pub playback_mode: PlaybackEngineMode,
    #[serde(default = "default_external_player_id")]
    pub external_player_id: String,
    #[serde(default)]
    pub custom_player_path: String,
}

impl Default for MpvEngineSettings {
    fn default() -> Self {
        Self {
            hwdec: HwdecCapabilities::detect().default_hwdec().to_string(),
            cache_size: "2048".to_string(),
            audio_passthrough: false,
            playback_mode: PlaybackEngineMode::Inbuilt,
            external_player_id: default_external_player_id(),
            custom_player_path: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TranscodingInfo {
    pub bitrate: Option<i64>,
    pub completion_percentage: Option<f32>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub audio_codec: Option<String>,
    pub video_codec: Option<String>,
    pub is_video_direct: Option<bool>,
    pub is_audio_direct: Option<bool>,
    pub transcode_reasons: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerSessionInfo {
    pub id: String,
    pub user_id: Option<String>,
    pub user_name: Option<String>,
    pub client: Option<String>,
    pub device_name: Option<String>,
    pub device_id: Option<String>,
    pub application_version: Option<String>,
    pub remote_end_point: Option<String>,
    pub is_active: Option<bool>,
    #[serde(default)]
    pub last_activity_date: Option<String>,
    pub now_playing_item: Option<MediaItem>,
    pub play_state: Option<ServerPlayState>,
    pub transcoding_info: Option<TranscodingInfo>,
    pub transcode_reasons: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerPlayState {
    pub position_ticks: Option<i64>,
    pub can_seek: Option<bool>,
    pub is_paused: Option<bool>,
    pub is_muted: Option<bool>,
    pub volume_level: Option<i32>,
    pub play_method: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledTaskInfo {
    pub id: String,
    pub name: String,
    pub state: String, // "Idle", "Running", "Cancelling"
    pub current_progress_percentage: Option<f32>,
    pub description: Option<String>,
    pub category: Option<String>,
    pub last_execution_result: Option<TaskExecutionResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskExecutionResult {
    pub start_time_utc: Option<String>,
    pub end_time_utc: Option<String>,
    pub status: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityLogEntry {
    pub id: i64,
    pub name: String,
    pub overview: Option<String>,
    pub short_overview: Option<String>,
    pub log_type: Option<String>,
    pub date: String,
    pub severity: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerSystemInfo {
    pub server_name: String,
    pub version: String,
    pub id: String,
    pub operating_system: Option<String>,
    pub architecture: Option<String>,
    pub local_address: Option<String>,
    pub wan_address: Option<String>,
    pub web_socket_port_number: Option<i32>,
    pub has_pending_restart: Option<bool>,
    pub can_self_restart: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerVirtualFolder {
    pub name: String,
    pub locations: Vec<String>,
    pub collection_type: Option<String>,
    pub item_id: Option<String>,
    pub primary_image_item_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteImageItem {
    pub provider_name: Option<String>,
    pub url: String,
    pub height: Option<i32>,
    pub width: Option<i32>,
    pub community_rating: Option<f32>,
    pub vote_count: Option<i32>,
    pub language: Option<String>,
    pub image_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalImageItem {
    pub image_type: String,
    pub image_index: Option<i32>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub size: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteImagesResponse {
    pub images: Vec<RemoteImageItem>,
    pub total_record_count: i64,
    pub providers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicGenreItem {
    pub id: String,
    pub name: String,
    pub album_count: Option<i32>,
    pub song_count: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HomeSectionKind {
    HeroSpotlight,
    ContinueWatching,
    RecentlyAddedMovies,
    RecentlyAddedShows,
    RecentlyAddedAll,
    NextUpEpisodes,
}

impl HomeSectionKind {
    pub fn all() -> &'static [Self] {
        &[
            Self::HeroSpotlight,
            Self::ContinueWatching,
            Self::RecentlyAddedMovies,
            Self::RecentlyAddedShows,
            Self::RecentlyAddedAll,
            Self::NextUpEpisodes,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::HeroSpotlight => "Hero Spotlight Banner",
            Self::ContinueWatching => "Continue Watching",
            Self::RecentlyAddedMovies => "Recently Added Movies",
            Self::RecentlyAddedShows => "Recently Added Shows",
            Self::RecentlyAddedAll => "Recently Added (Combined)",
            Self::NextUpEpisodes => "Next Up Episodes",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::HeroSpotlight => "Full-bleed featured showcase carousel at the top of Home",
            Self::ContinueWatching => "Resume in-progress movies and episodes with progress bars",
            Self::RecentlyAddedMovies => "Latest movies added to your Jellyfin library",
            Self::RecentlyAddedShows => "Latest TV series added or updated in your library",
            Self::RecentlyAddedAll => "Combined feed mixing recently added movies and shows",
            Self::NextUpEpisodes => "Upcoming unwatched TV episodes in active series",
        }
    }

    pub fn default_enabled(self) -> bool {
        matches!(
            self,
            Self::HeroSpotlight
                | Self::ContinueWatching
                | Self::RecentlyAddedMovies
                | Self::RecentlyAddedShows
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeSectionConfig {
    pub kind: HomeSectionKind,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UiScaleMode {
    #[default]
    Auto,
    Compact,
    Standard,
    Large,
    ExtraLarge,
}

impl UiScaleMode {
    pub fn all() -> &'static [Self] {
        &[
            Self::Auto,
            Self::Compact,
            Self::Standard,
            Self::Large,
            Self::ExtraLarge,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto (Display)",
            Self::Compact => "85%",
            Self::Standard => "100%",
            Self::Large => "120%",
            Self::ExtraLarge => "140%",
        }
    }

    pub fn factor(self, viewport_width: f32) -> f32 {
        match self {
            Self::Auto => {
                if viewport_width >= 3200.0 {
                    1.32
                } else if viewport_width >= 2400.0 {
                    1.16
                } else if viewport_width >= 1800.0 {
                    1.05
                } else {
                    1.0
                }
            }
            Self::Compact => 0.85,
            Self::Standard => 1.0,
            Self::Large => 1.20,
            Self::ExtraLarge => 1.40,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserHomePreferences {
    pub sections: Vec<HomeSectionConfig>,
    #[serde(default)]
    pub ui_scale: UiScaleMode,
}

impl Default for UserHomePreferences {
    fn default() -> Self {
        Self {
            sections: HomeSectionKind::all()
                .iter()
                .copied()
                .map(|kind| HomeSectionConfig {
                    kind,
                    enabled: kind.default_enabled(),
                })
                .collect(),
            ui_scale: UiScaleMode::Auto,
        }
    }
}

impl UserHomePreferences {
    pub fn normalized(&self) -> Self {
        let mut sections = Vec::new();
        for existing in &self.sections {
            if !sections.iter().any(|s: &HomeSectionConfig| s.kind == existing.kind) {
                sections.push(existing.clone());
            }
        }
        for &kind in HomeSectionKind::all() {
            if !sections.iter().any(|s| s.kind == kind) {
                sections.push(HomeSectionConfig {
                    kind,
                    enabled: kind.default_enabled(),
                });
            }
        }
        Self {
            sections,
            ui_scale: self.ui_scale,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum SubtitleSizePreset {
    Small,
    #[default]
    Medium,
    Large,
    XLarge,
}

impl SubtitleSizePreset {
    pub fn all() -> [Self; 4] {
        [Self::Small, Self::Medium, Self::Large, Self::XLarge]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Small => "Small",
            Self::Medium => "Default",
            Self::Large => "Large",
            Self::XLarge => "XL",
        }
    }

    pub fn scale(self) -> f64 {
        match self {
            Self::Small => 0.78,
            Self::Medium => 1.0,
            Self::Large => 1.28,
            Self::XLarge => 1.56,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum SubtitleBgStyle {
    #[default]
    Outline,
    Shadow,
    SoftBox,
    DarkBox,
}

impl SubtitleBgStyle {
    pub fn all() -> [Self; 4] {
        [Self::Outline, Self::Shadow, Self::SoftBox, Self::DarkBox]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Outline => "Outline",
            Self::Shadow => "Shadow",
            Self::SoftBox => "Soft Box",
            Self::DarkBox => "Dark Box",
        }
    }

    /// Returns `(sub_border_style, sub_back_color, sub_border_size, sub_shadow_offset)` for libmpv.
    pub fn mpv_params(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Self::Outline => ("outline-and-shadow", "#00000000", "2.6", "0.0"),
            Self::Shadow => ("outline-and-shadow", "#88000000", "2.2", "2.0"),
            Self::SoftBox => ("background-box", "#9608080B", "0.0", "0.0"),
            Self::DarkBox => ("background-box", "#E0060608", "0.0", "0.0"),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum SubtitleColorPreset {
    #[default]
    White,
    Cream,
    Yellow,
    Cyan,
    Green,
}

impl SubtitleColorPreset {
    pub fn all() -> [Self; 5] {
        [Self::White, Self::Cream, Self::Yellow, Self::Cyan, Self::Green]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::White => "White",
            Self::Cream => "Warm",
            Self::Yellow => "Yellow",
            Self::Cyan => "Cyan",
            Self::Green => "Mint",
        }
    }

    pub fn mpv_hex(self) -> &'static str {
        match self {
            Self::White => "#FFFFFFFF",
            Self::Cream => "#FFF4E3B2",
            Self::Yellow => "#FFFFE04D",
            Self::Cyan => "#FF7BE8FF",
            Self::Green => "#FF86EFAC",
        }
    }

    pub fn preview_rgb(self) -> u32 {
        match self {
            Self::White => 0xFFFFFF,
            Self::Cream => 0xF4E3B2,
            Self::Yellow => 0xFFE04D,
            Self::Cyan => 0x7BE8FF,
            Self::Green => 0x86EFAC,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleStyleSettings {
    #[serde(default)]
    pub size: SubtitleSizePreset,
    #[serde(default)]
    pub background: SubtitleBgStyle,
    #[serde(default)]
    pub color: SubtitleColorPreset,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_home_prefs_show_requested_three_sliders_plus_hero() {
        let prefs = UserHomePreferences::default().normalized();
        let enabled: Vec<HomeSectionKind> = prefs
            .sections
            .iter()
            .filter(|s| s.enabled)
            .map(|s| s.kind)
            .collect();
        assert_eq!(
            enabled,
            vec![
                HomeSectionKind::HeroSpotlight,
                HomeSectionKind::ContinueWatching,
                HomeSectionKind::RecentlyAddedMovies,
                HomeSectionKind::RecentlyAddedShows,
            ]
        );
        assert_eq!(prefs.sections.len(), HomeSectionKind::all().len());
    }

    #[test]
    fn normalized_home_prefs_dedups_and_appends_missing() {
        let partial = UserHomePreferences {
            sections: vec![
                HomeSectionConfig {
                    kind: HomeSectionKind::ContinueWatching,
                    enabled: true,
                },
                HomeSectionConfig {
                    kind: HomeSectionKind::ContinueWatching,
                    enabled: false,
                },
            ],
            ui_scale: UiScaleMode::Large,
        };
        let norm = partial.normalized();
        assert_eq!(norm.sections.len(), HomeSectionKind::all().len());
        assert_eq!(norm.sections[0].kind, HomeSectionKind::ContinueWatching);
        assert!(norm.sections[0].enabled);
        assert_eq!(norm.ui_scale, UiScaleMode::Large);
    }

    #[test]
    fn server_endpoints_prioritize_local_before_remote() {
        let srv = JellyfinServer {
            id: "srv-creampi".into(),
            name: "CreamPi".into(),
            url: "https://jelly.denindavis.com".into(),
            local_url: Some("http://192.168.2.104:8096/".into()),
            remote_url: Some("https://jelly.denindavis.com/".into()),
            last_connected: None,
            last_user_id: None,
            last_username: None,
            ping_ms: None,
            version: None,
        };
        assert!(srv.has_dual_endpoints());
        assert_eq!(
            srv.endpoints_prioritized(),
            vec![
                (true, "http://192.168.2.104:8096".to_string()),
                (false, "https://jelly.denindavis.com".to_string()),
            ]
        );
        assert!(srv.matches_url("http://192.168.2.104:8096"));
        assert!(srv.matches_url("https://jelly.denindavis.com"));
        assert!(srv.is_endpoint_local("http://192.168.2.104:8096"));
        assert!(!srv.is_endpoint_local("https://jelly.denindavis.com"));
    }

    #[test]
    fn mpv_settings_backward_compatible_json_defaults() {
        let old_json = r#"{"hwdec":"nvdec","cacheSize":"1024","audioPassthrough":false}"#;
        let parsed: MpvEngineSettings = serde_json::from_str(old_json).unwrap();
        assert_eq!(parsed.hwdec, "nvdec");
        assert_eq!(parsed.cache_size, "1024");
        assert!(!parsed.audio_passthrough);
        assert_eq!(parsed.playback_mode, PlaybackEngineMode::Inbuilt);
        assert_eq!(parsed.external_player_id, "auto");
        assert!(parsed.custom_player_path.is_empty());
    }

    #[test]
    fn hwdec_capabilities_matrix_windows_with_and_without_nvidia() {
        let with_nv = HwdecCapabilities {
            has_nvdec: true,
            has_d3d11va: true,
            has_videotoolbox: false,
            has_vaapi: false,
            has_vulkan: true,
        };
        let ids_with_nv: Vec<&str> = with_nv
            .available_options_for(HwdecPlatform::Windows)
            .into_iter()
            .map(|o| o.id)
            .collect();
        assert_eq!(ids_with_nv, vec!["nvdec", "d3d11va", "vulkan", "auto-safe"]);
        assert_eq!(with_nv.default_hwdec_for(HwdecPlatform::Windows), "nvdec");
        assert_eq!(
            with_nv.resolve_hwdec_for(HwdecPlatform::Windows, "nvdec"),
            "nvdec"
        );

        let amd_or_intel = HwdecCapabilities {
            has_nvdec: false,
            has_d3d11va: true,
            has_videotoolbox: false,
            has_vaapi: false,
            has_vulkan: true,
        };
        let ids_no_nv: Vec<&str> = amd_or_intel
            .available_options_for(HwdecPlatform::Windows)
            .into_iter()
            .map(|o| o.id)
            .collect();
        assert_eq!(ids_no_nv, vec!["d3d11va", "vulkan", "auto-safe"]);
        assert!(!ids_no_nv.contains(&"nvdec"));
        assert_eq!(
            amd_or_intel.default_hwdec_for(HwdecPlatform::Windows),
            "d3d11va"
        );
        assert_eq!(
            amd_or_intel.resolve_hwdec_for(HwdecPlatform::Windows, "nvdec"),
            "d3d11va"
        );
        assert_eq!(
            amd_or_intel.resolve_hwdec_for(HwdecPlatform::Windows, "vulkan"),
            "vulkan"
        );

        let software_only = HwdecCapabilities {
            has_nvdec: false,
            has_d3d11va: false,
            has_videotoolbox: false,
            has_vaapi: false,
            has_vulkan: false,
        };
        let ids_sw: Vec<&str> = software_only
            .available_options_for(HwdecPlatform::Windows)
            .into_iter()
            .map(|o| o.id)
            .collect();
        assert_eq!(ids_sw, vec!["auto-safe"]);
        assert_eq!(
            software_only.default_hwdec_for(HwdecPlatform::Windows),
            "auto-safe"
        );
        assert_eq!(
            software_only.resolve_hwdec_for(HwdecPlatform::Windows, "nvdec"),
            "auto-safe"
        );
    }

    #[test]
    fn hwdec_capabilities_matrix_macos_and_linux() {
        let mac = HwdecCapabilities {
            has_nvdec: false,
            has_d3d11va: false,
            has_videotoolbox: true,
            has_vaapi: false,
            has_vulkan: false,
        };
        let mac_ids: Vec<&str> = mac
            .available_options_for(HwdecPlatform::MacOs)
            .into_iter()
            .map(|o| o.id)
            .collect();
        assert_eq!(mac_ids, vec!["videotoolbox", "auto-safe"]);
        assert_eq!(mac.default_hwdec_for(HwdecPlatform::MacOs), "videotoolbox");
        assert_eq!(
            mac.resolve_hwdec_for(HwdecPlatform::MacOs, "nvdec"),
            "videotoolbox"
        );

        let linux_amd = HwdecCapabilities {
            has_nvdec: false,
            has_d3d11va: false,
            has_videotoolbox: false,
            has_vaapi: true,
            has_vulkan: true,
        };
        let linux_amd_ids: Vec<&str> = linux_amd
            .available_options_for(HwdecPlatform::Linux)
            .into_iter()
            .map(|o| o.id)
            .collect();
        assert_eq!(linux_amd_ids, vec!["vaapi", "vulkan", "auto-safe"]);
        assert_eq!(linux_amd.default_hwdec_for(HwdecPlatform::Linux), "vaapi");
        assert_eq!(
            linux_amd.resolve_hwdec_for(HwdecPlatform::Linux, "nvdec"),
            "vaapi"
        );

        let linux_headless = HwdecCapabilities {
            has_nvdec: false,
            has_d3d11va: false,
            has_videotoolbox: false,
            has_vaapi: false,
            has_vulkan: false,
        };
        assert_eq!(
            linux_headless.default_hwdec_for(HwdecPlatform::Linux),
            "auto-safe"
        );
        assert_eq!(
            linux_headless.resolve_hwdec_for(HwdecPlatform::Linux, "nvdec"),
            "auto-safe"
        );
    }
}

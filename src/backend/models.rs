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

        if let (Some(l), Some(r)) = (&local, &remote)
            && super::normalizer::server_urls_equal(l, r) {
                remote = None;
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
    /// Smaller preview the provider offers, when it offers one.
    pub thumbnail_url: Option<String>,
    pub height: Option<i32>,
    pub width: Option<i32>,
    pub community_rating: Option<f32>,
    pub vote_count: Option<i32>,
    /// "Score" (TheMovieDb: rating out of 10 plus a vote count) or
    /// "Likes" (Fanart: `community_rating` holds the like count).
    pub rating_type: Option<String>,
    pub language: Option<String>,
    pub image_type: String,
}

impl RemoteImageItem {
    pub fn pixel_count(&self) -> i64 {
        i64::from(self.width.unwrap_or(0).max(0)) * i64::from(self.height.unwrap_or(0).max(0))
    }

    fn is_likes(&self) -> bool {
        self.rating_type
            .as_deref()
            .is_some_and(|t| t.eq_ignore_ascii_case("Likes"))
    }

    /// How many people endorsed the image: TheMovieDb votes, or Fanart likes.
    pub fn votes(&self) -> i64 {
        if self.is_likes() {
            self.community_rating.map(|r| r.max(0.0).round() as i64).unwrap_or(0)
        } else {
            i64::from(self.vote_count.unwrap_or(0).max(0))
        }
    }

    /// Average score out of 10, when the provider gives one (Fanart only gives likes).
    pub fn score(&self) -> Option<f32> {
        if self.is_likes() {
            None
        } else {
            self.community_rating.filter(|r| r.is_finite() && *r > 0.0)
        }
    }

    /// The vote line Jellyfin's web client shows, e.g. "7.3 • 12 votes" or "4 likes".
    pub fn rating_label(&self) -> Option<String> {
        let plural = |n: i64, one: &str, many: &str| {
            format!("{} {}", n, if n == 1 { one } else { many })
        };
        if self.is_likes() {
            return self.community_rating.map(|_| plural(self.votes(), "like", "likes"));
        }
        let votes = self.votes();
        match (self.score(), votes) {
            (Some(score), 0) => Some(format!("{:.1}", score)),
            (Some(score), n) => Some(format!("{:.1} • {}", score, plural(n, "vote", "votes"))),
            (None, 0) => None,
            (None, n) => Some(plural(n, "vote", "votes")),
        }
    }

    /// URL to draw in the picker grid; downloads still use the full-size `url`.
    pub fn preview_url(&self) -> String {
        if let Some(thumb) = self.thumbnail_url.as_deref().filter(|t| !t.trim().is_empty()) {
            return thumb.to_string();
        }
        // TheMovieDb serves every image at fixed widths; "original" can be 4K+.
        const TMDB_ORIGINAL: &str = "://image.tmdb.org/t/p/original/";
        if let Some(pos) = self.url.find(TMDB_ORIGINAL) {
            let (scheme, rest) = self.url.split_at(pos);
            return format!(
                "{}://image.tmdb.org/t/p/w500/{}",
                scheme,
                &rest[TMDB_ORIGINAL.len()..]
            );
        }
        self.url.clone()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RemoteImageSort {
    /// Largest image first.
    #[default]
    Resolution,
    /// Most votes (or Fanart likes) first.
    Votes,
}

/// Width ÷ height of the preview frame for one image type in the picker.
///
/// Every card in a grid shares one frame so the grid stays even. The frame takes
/// the typical shape of the results (posters for a movie's Primary, stills for an
/// episode's, squares for an album's), snapped to the standard 2:3, 1:1 or 16:9
/// when it is close, so slightly-off images letterbox instead of reshaping the grid.
pub fn preview_aspect_ratio(images: &[RemoteImageItem], image_type: &str) -> f32 {
    const POSTER: f32 = 2.0 / 3.0;
    const SQUARE: f32 = 1.0;
    const WIDE: f32 = 16.0 / 9.0;

    let mut ratios: Vec<f32> = images
        .iter()
        .filter(|i| i.pixel_count() > 0)
        .map(|i| i.width.unwrap_or(0) as f32 / i.height.unwrap_or(1) as f32)
        .collect();
    if ratios.is_empty() {
        return match image_type {
            "Primary" | "Box" => POSTER,
            "Disc" => SQUARE,
            "Banner" => 1000.0 / 185.0,
            "Logo" => 2.5,
            _ => WIDE,
        };
    }
    ratios.sort_by(f32::total_cmp);
    let median = ratios[ratios.len() / 2];
    [POSTER, SQUARE, WIDE]
        .into_iter()
        .find(|standard| (median / standard - 1.0).abs() <= 0.15)
        .unwrap_or_else(|| median.clamp(0.5, 6.0))
}

/// Orders remote artwork for the image picker. Ties fall back to the other key,
/// then to the score, so the order is stable between refreshes.
pub fn sort_remote_images(images: &mut [RemoteImageItem], sort: RemoteImageSort) {
    let score = |i: &RemoteImageItem| i.score().unwrap_or(0.0);
    images.sort_by(|a, b| {
        let primary = match sort {
            RemoteImageSort::Resolution => b
                .pixel_count()
                .cmp(&a.pixel_count())
                .then_with(|| b.votes().cmp(&a.votes())),
            RemoteImageSort::Votes => b
                .votes()
                .cmp(&a.votes())
                .then_with(|| score(b).total_cmp(&score(a)))
                .then_with(|| b.pixel_count().cmp(&a.pixel_count())),
        };
        primary.then_with(|| score(b).total_cmp(&score(a)))
    });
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
    #[serde(default)]
    pub hidden_nav_views: Vec<String>,
    #[serde(default)]
    pub nav_view_order: Vec<String>,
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
            hidden_nav_views: Vec::new(),
            nav_view_order: Vec::new(),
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
        let mut hidden_nav_views = Vec::new();
        let mut seen_hidden = std::collections::HashSet::new();
        for id in &self.hidden_nav_views {
            let trimmed = id.trim();
            if !trimmed.is_empty() && seen_hidden.insert(trimmed.to_string()) {
                hidden_nav_views.push(trimmed.to_string());
            }
        }
        let mut nav_view_order = Vec::new();
        let mut seen_order = std::collections::HashSet::new();
        for id in &self.nav_view_order {
            let trimmed = id.trim();
            if !trimmed.is_empty() && seen_order.insert(trimmed.to_string()) {
                nav_view_order.push(trimmed.to_string());
            }
        }
        Self {
            sections,
            ui_scale: self.ui_scale,
            hidden_nav_views,
            nav_view_order,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ColorSchemeMode {
    System,
    Light,
    #[default]
    Dark,
}

impl ColorSchemeMode {
    pub fn all() -> [Self; 3] {
        [Self::System, Self::Light, Self::Dark]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InterfaceFontMode {
    #[default]
    Outfit,
    SystemSans,
    JetBrainsMono,
}

impl InterfaceFontMode {
    pub fn all() -> [Self; 3] {
        [Self::Outfit, Self::SystemSans, Self::JetBrainsMono]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Outfit => "Outfit (Default)",
            Self::SystemSans => "System Sans",
            Self::JetBrainsMono => "JetBrains Mono",
        }
    }

    pub fn font_family(self) -> &'static str {
        match self {
            Self::Outfit => "Outfit",
            Self::SystemSans => {
                #[cfg(target_os = "macos")]
                {
                    ".AppleSystemUIFont"
                }
                #[cfg(target_os = "windows")]
                {
                    "Segoe UI"
                }
                #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                {
                    "sans-serif"
                }
            }
            Self::JetBrainsMono => "JetBrains Mono",
        }
    }
}

fn default_tint_strength() -> u8 {
    18
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomThemeSpec {
    pub id: String,
    pub name: String,
    pub accent_rgb: u32,
    pub tint_rgb: u32,
    #[serde(default = "default_tint_strength")]
    pub tint_strength: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePresetDef {
    pub id: &'static str,
    pub name: &'static str,
    pub is_monochrome_default: bool,
    pub dark_canvas_rgb: u32,
    pub dark_surface_rgb: u32,
    pub dark_recessed_rgb: u32,
    pub dark_accent_rgb: u32,
    pub light_canvas_rgb: u32,
    pub light_surface_rgb: u32,
    pub light_recessed_rgb: u32,
    pub light_accent_rgb: u32,
    pub swatch_light_rgb: u32,
    pub swatch_dark_rgb: u32,
}

pub fn built_in_theme_presets() -> &'static [ThemePresetDef] {
    &[
        ThemePresetDef {
            id: "crustyfin",
            name: "CrustyFin",
            is_monochrome_default: true,
            dark_canvas_rgb: 0x0D0D0F,
            dark_surface_rgb: 0x17171A,
            dark_recessed_rgb: 0x121215,
            dark_accent_rgb: 0xFFFFFF,
            light_canvas_rgb: 0xF4F4F6,
            light_surface_rgb: 0xFFFFFF,
            light_recessed_rgb: 0xECECEF,
            light_accent_rgb: 0x111115,
            swatch_light_rgb: 0xF4F4F6,
            swatch_dark_rgb: 0x17171A,
        },
        ThemePresetDef {
            id: "t3-code",
            name: "Fjord",
            is_monochrome_default: false,
            dark_canvas_rgb: 0x0B0D12,
            dark_surface_rgb: 0x141720,
            dark_recessed_rgb: 0x101219,
            dark_accent_rgb: 0x5B8CFF,
            light_canvas_rgb: 0xF3F5FA,
            light_surface_rgb: 0xFFFFFF,
            light_recessed_rgb: 0xE8ECF6,
            light_accent_rgb: 0x2563EB,
            swatch_light_rgb: 0xDBEAFE,
            swatch_dark_rgb: 0x1D4ED8,
        },
        ThemePresetDef {
            id: "ocean",
            name: "Ocean",
            is_monochrome_default: false,
            dark_canvas_rgb: 0x091118,
            dark_surface_rgb: 0x111D28,
            dark_recessed_rgb: 0x0D1720,
            dark_accent_rgb: 0x38BDF8,
            light_canvas_rgb: 0xF0F7FB,
            light_surface_rgb: 0xFFFFFF,
            light_recessed_rgb: 0xE2F0F8,
            light_accent_rgb: 0x0284C7,
            swatch_light_rgb: 0xBAE6FD,
            swatch_dark_rgb: 0x0369A1,
        },
        ThemePresetDef {
            id: "grove",
            name: "Grove",
            is_monochrome_default: false,
            dark_canvas_rgb: 0x09120E,
            dark_surface_rgb: 0x111D17,
            dark_recessed_rgb: 0x0D1712,
            dark_accent_rgb: 0x34D399,
            light_canvas_rgb: 0xF1F9F5,
            light_surface_rgb: 0xFFFFFF,
            light_recessed_rgb: 0xE3F3EB,
            light_accent_rgb: 0x059669,
            swatch_light_rgb: 0xBBF7D0,
            swatch_dark_rgb: 0x047857,
        },
        ThemePresetDef {
            id: "ember",
            name: "Ember",
            is_monochrome_default: false,
            dark_canvas_rgb: 0x130E0B,
            dark_surface_rgb: 0x1E1612,
            dark_recessed_rgb: 0x18110E,
            dark_accent_rgb: 0xFB923C,
            light_canvas_rgb: 0xFAF4EF,
            light_surface_rgb: 0xFFFFFF,
            light_recessed_rgb: 0xF3E8DF,
            light_accent_rgb: 0xD97706,
            swatch_light_rgb: 0xFED7AA,
            swatch_dark_rgb: 0xB45309,
        },
        ThemePresetDef {
            id: "iris",
            name: "Obsidian",
            is_monochrome_default: false,
            dark_canvas_rgb: 0x0F0D18,
            dark_surface_rgb: 0x181526,
            dark_recessed_rgb: 0x131020,
            dark_accent_rgb: 0xA78BFA,
            light_canvas_rgb: 0xF5F3FC,
            light_surface_rgb: 0xFFFFFF,
            light_recessed_rgb: 0xEBE7F9,
            light_accent_rgb: 0x7C3AED,
            swatch_light_rgb: 0xDDD6FE,
            swatch_dark_rgb: 0x6D28D9,
        },
    ]
}

pub fn parse_hex_rgb(raw: &str) -> Option<u32> {
    let hex = raw.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

pub fn format_hex_rgb(rgb: u32) -> String {
    format!("#{:06X}", rgb & 0x00FF_FFFF)
}

fn default_theme_id() -> String {
    "crustyfin".to_string()
}

fn default_contrast_pct() -> u8 {
    100
}

fn default_glass_opacity_pct() -> u8 {
    85
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemePreferences {
    #[serde(default)]
    pub color_scheme: ColorSchemeMode,
    #[serde(default = "default_theme_id")]
    pub theme_id: String,
    #[serde(default = "default_contrast_pct")]
    pub contrast_pct: u8,
    #[serde(default = "default_glass_opacity_pct")]
    pub glass_opacity_pct: u8,
    #[serde(default = "default_true")]
    pub inherit_details_backdrop: bool,
    #[serde(default)]
    pub interface_font: InterfaceFontMode,
    #[serde(default)]
    pub custom_themes: Vec<CustomThemeSpec>,
}

impl Default for ThemePreferences {
    fn default() -> Self {
        Self {
            color_scheme: ColorSchemeMode::Dark,
            theme_id: default_theme_id(),
            contrast_pct: default_contrast_pct(),
            glass_opacity_pct: default_glass_opacity_pct(),
            inherit_details_backdrop: true,
            interface_font: InterfaceFontMode::Outfit,
            custom_themes: Vec::new(),
        }
    }
}

impl ThemePreferences {
    pub fn normalized(&self) -> Self {
        let mut out = self.clone();
        out.contrast_pct = out.contrast_pct.clamp(50, 125);
        out.glass_opacity_pct = out.glass_opacity_pct.clamp(35, 100);

        let mut deduped = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for mut ct in out.custom_themes {
            let trimmed_id = ct.id.trim().to_string();
            let trimmed_name = ct.name.trim().to_string();
            if trimmed_id.is_empty() || trimmed_name.is_empty() {
                continue;
            }
            if built_in_theme_presets().iter().any(|p| p.id == trimmed_id) {
                continue;
            }
            if seen.insert(trimmed_id.clone()) {
                ct.id = trimmed_id;
                ct.name = trimmed_name;
                ct.accent_rgb &= 0x00FF_FFFF;
                ct.tint_rgb &= 0x00FF_FFFF;
                ct.tint_strength = ct.tint_strength.clamp(0, 60);
                deduped.push(ct);
            }
        }
        out.custom_themes = deduped;

        let valid_builtin = built_in_theme_presets().iter().any(|p| p.id == out.theme_id);
        let valid_custom = out.custom_themes.iter().any(|c| c.id == out.theme_id);
        if !valid_builtin && !valid_custom {
            out.theme_id = default_theme_id();
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote(url: &str, w: i32, h: i32, rating: Option<f32>, votes: Option<i32>, kind: Option<&str>) -> RemoteImageItem {
        RemoteImageItem {
            provider_name: Some("TheMovieDb".into()),
            url: url.into(),
            thumbnail_url: None,
            height: Some(h),
            width: Some(w),
            community_rating: rating,
            vote_count: votes,
            rating_type: kind.map(str::to_string),
            language: None,
            image_type: "Primary".into(),
        }
    }

    #[test]
    fn remote_images_sort_by_resolution_then_votes() {
        let mut images = vec![
            remote("a", 500, 750, Some(5.0), Some(40), Some("Score")),
            remote("b", 2000, 3000, Some(5.2), Some(2), Some("Score")),
            remote("c", 1000, 1500, Some(5.5), Some(9), Some("Score")),
            remote("d", 2000, 3000, Some(5.3), Some(7), Some("Score")),
        ];
        sort_remote_images(&mut images, RemoteImageSort::Resolution);
        let order: Vec<_> = images.iter().map(|i| i.url.as_str()).collect();
        assert_eq!(order, ["d", "b", "c", "a"]);

        sort_remote_images(&mut images, RemoteImageSort::Votes);
        let order: Vec<_> = images.iter().map(|i| i.url.as_str()).collect();
        assert_eq!(order, ["a", "c", "d", "b"]);
    }

    #[test]
    fn fanart_likes_count_as_votes() {
        let likes = remote("f", 1000, 1426, Some(12.0), None, Some("Likes"));
        assert_eq!(likes.votes(), 12);
        assert_eq!(likes.score(), None);
        assert_eq!(likes.rating_label().as_deref(), Some("12 likes"));

        let score = remote("t", 1000, 1500, Some(5.318), Some(1), Some("Score"));
        assert_eq!(score.rating_label().as_deref(), Some("5.3 • 1 vote"));
        assert_eq!(remote("u", 1, 1, Some(0.0), Some(0), None).rating_label(), None);
    }

    #[test]
    fn preview_frames_follow_the_artwork_shape() {
        let posters = vec![
            remote("a", 2000, 3000, None, None, None),
            remote("b", 1000, 1426, None, None, None),
            remote("c", 750, 1061, None, None, None),
            remote("d", 0, 0, None, None, None),
        ];
        assert_eq!(preview_aspect_ratio(&posters, "Primary"), 2.0 / 3.0);

        let stills = vec![remote("e", 1920, 1080, None, None, None), remote("f", 1280, 720, None, None, None)];
        assert_eq!(preview_aspect_ratio(&stills, "Primary"), 16.0 / 9.0);

        let banners = vec![remote("g", 1000, 185, None, None, None)];
        assert!((preview_aspect_ratio(&banners, "Banner") - 1000.0 / 185.0).abs() < 1e-4);

        assert_eq!(preview_aspect_ratio(&[], "Primary"), 2.0 / 3.0);
        assert_eq!(preview_aspect_ratio(&[], "Backdrop"), 16.0 / 9.0);
    }

    #[test]
    fn tmdb_previews_use_a_smaller_size() {
        let item = remote("https://image.tmdb.org/t/p/original/abc.jpg", 2000, 3000, None, None, None);
        assert_eq!(item.preview_url(), "https://image.tmdb.org/t/p/w500/abc.jpg");
        let other = remote("https://assets.fanart.tv/fanart/movies/1/a.jpg", 1000, 1426, None, None, None);
        assert_eq!(other.preview_url(), other.url);
        let thumbed = RemoteImageItem { thumbnail_url: Some("https://x/preview.jpg".into()), ..other };
        assert_eq!(thumbed.preview_url(), "https://x/preview.jpg");
    }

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
            hidden_nav_views: Vec::new(),
            nav_view_order: Vec::new(),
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

    #[test]
    fn theme_preferences_defaults_match_classic_crustyfin() {
        let prefs = ThemePreferences::default().normalized();
        assert_eq!(prefs.color_scheme, ColorSchemeMode::Dark);
        assert_eq!(prefs.theme_id, "crustyfin");
        assert_eq!(prefs.contrast_pct, 100);
        assert_eq!(prefs.glass_opacity_pct, 85);
        assert!(prefs.inherit_details_backdrop);
        assert_eq!(prefs.interface_font, InterfaceFontMode::Outfit);
        assert!(prefs.custom_themes.is_empty());

        let preset_names: Vec<(&str, &str)> = built_in_theme_presets()
            .iter()
            .map(|p| (p.id, p.name))
            .collect();
        assert_eq!(
            preset_names,
            vec![
                ("crustyfin", "CrustyFin"),
                ("t3-code", "Fjord"),
                ("ocean", "Ocean"),
                ("grove", "Grove"),
                ("ember", "Ember"),
                ("iris", "Obsidian"),
            ]
        );
    }

    #[test]
    fn theme_preferences_normalize_clamps_dedups_and_falls_back() {
        let dirty = ThemePreferences {
            color_scheme: ColorSchemeMode::System,
            theme_id: "missing-id".to_string(),
            contrast_pct: 10,
            glass_opacity_pct: 200,
            inherit_details_backdrop: false,
            interface_font: InterfaceFontMode::SystemSans,
            custom_themes: vec![
                CustomThemeSpec {
                    id: "empty-name".to_string(),
                    name: "  ".to_string(),
                    accent_rgb: 0x00_112233,
                    tint_rgb: 0x00_000000,
                    tint_strength: 10,
                },
                CustomThemeSpec {
                    id: "my-sky".to_string(),
                    name: "  Sky Custom  ".to_string(),
                    accent_rgb: 0xFF_38BDF8,
                    tint_rgb: 0x00_131B26,
                    tint_strength: 120,
                },
                CustomThemeSpec {
                    id: "my-sky".to_string(),
                    name: "Duplicate".to_string(),
                    accent_rgb: 0x00_FF0000,
                    tint_rgb: 0x00_000000,
                    tint_strength: 20,
                },
            ],
        };
        let norm = dirty.normalized();
        assert_eq!(norm.contrast_pct, 50);
        assert_eq!(norm.glass_opacity_pct, 100);
        assert_eq!(norm.theme_id, "crustyfin");
        assert_eq!(norm.custom_themes.len(), 1);
        assert_eq!(norm.custom_themes[0].name, "Sky Custom");
        assert_eq!(norm.custom_themes[0].accent_rgb, 0x00_38BDF8);
        assert_eq!(norm.custom_themes[0].tint_strength, 60);
    }

    #[test]
    fn hex_rgb_helpers_parse_and_format_cleanly() {
        assert_eq!(parse_hex_rgb("#38bdf8"), Some(0x38BDF8));
        assert_eq!(parse_hex_rgb("  17171a "), Some(0x17171A));
        assert_eq!(parse_hex_rgb("#FFF"), None);
        assert_eq!(parse_hex_rgb("zzzzzz"), None);
        assert_eq!(format_hex_rgb(0x38BDF8), "#38BDF8");
    }

    #[test]
    fn user_home_prefs_nav_views_backward_compatible_and_normalized() {
        let legacy_json = r#"{"sections":[],"uiScale":"compact"}"#;
        let legacy: UserHomePreferences =
            serde_json::from_str(legacy_json).expect("legacy home prefs json should parse");
        assert!(legacy.hidden_nav_views.is_empty());
        assert!(legacy.nav_view_order.is_empty());
        assert_eq!(legacy.ui_scale, UiScaleMode::Compact);

        let dirty = UserHomePreferences {
            sections: Vec::new(),
            ui_scale: UiScaleMode::default(),
            hidden_nav_views: vec![
                " view-b ".into(),
                "".into(),
                "view-b".into(),
                "view-a".into(),
            ],
            nav_view_order: vec![
                "v1".into(),
                "  ".into(),
                "v1".into(),
                "v2".into(),
            ],
        };
        let norm = dirty.normalized();
        assert_eq!(norm.hidden_nav_views, vec!["view-b", "view-a"]);
        assert_eq!(norm.nav_view_order, vec!["v1", "v2"]);
    }
}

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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JellyfinServer {
    pub id: String,
    pub name: String,
    pub url: String,
    pub last_connected: Option<String>,
    pub last_user_id: Option<String>,
    pub last_username: Option<String>,
    pub ping_ms: Option<u64>,
    pub version: Option<String>,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MpvEngineSettings {
    pub hwdec: String,
    pub cache_size: String,
    pub audio_passthrough: bool,
}

impl Default for MpvEngineSettings {
    fn default() -> Self {
        Self {
            hwdec: "nvdec".to_string(),
            cache_size: "2048".to_string(),
            audio_passthrough: true,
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

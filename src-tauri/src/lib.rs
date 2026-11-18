pub mod audio_ranker;
pub mod cache;
pub mod jellyfin;
pub mod models;
pub mod mpv_runner;
pub mod normalizer;

use cache::CacheManager;
use jellyfin::{JellyfinAuthResponse, JellyfinService, JellyfinView, PublicServerInfo};
use models::{
    ActivityLogEntry, JellyfinPublicUser, JellyfinServer, JellyfinSession, MediaItem, MusicArtist,
    ScheduledTaskInfo, SeasonItem, ServerSessionInfo, ServerSystemInfo, ServerVirtualFolder,
};
use normalizer::{normalize_jellyfin_item, normalize_season_item};
use std::sync::Mutex;
use tauri::State;

struct AppState {
    #[allow(dead_code)]
    jellyfin: JellyfinService,
    cache: CacheManager,
}

#[tauri::command]
async fn test_jellyfin_server(
    server_url: String,
    _state: State<'_, Mutex<AppState>>,
) -> Result<PublicServerInfo, String> {
    let service = JellyfinService::new();
    service
        .test_connection(&server_url)
        .await
        .map_err(|e| format!("Failed to connect to Jellyfin server: {:#}", e))
}

#[tauri::command]
async fn fetch_public_users(
    server_url: String,
) -> Result<Vec<JellyfinPublicUser>, String> {
    let service = JellyfinService::new();
    let users = service
        .get_public_users(&server_url)
        .await
        .map_err(|e| format!("Failed to fetch public users: {:#}", e))?;

    Ok(users
        .into_iter()
        .map(|u| JellyfinPublicUser {
            id: u.id,
            name: u.name,
            primary_image_tag: u.primary_image_tag,
            has_password: u.has_password,
            server_id: u.server_id,
        })
        .collect())
}

#[tauri::command]
async fn login_jellyfin(
    server_url: String,
    username: String,
    password: String,
    state: State<'_, Mutex<AppState>>,
) -> Result<JellyfinAuthResponse, String> {
    let service = JellyfinService::new();
    let auth = service
        .authenticate(&server_url, &username, &password)
        .await
        .map_err(|e| format!("Authentication failed: {:#}", e))?;

    // Persist in local SQLite WAL cache
    {
        if let Ok(guard) = state.lock() {
            let _ = guard.cache.save_profile(
                &server_url,
                &auth.user.id,
                &auth.user.name,
                &auth.access_token,
                None,
                auth.server_id.as_deref(),
                auth.user.primary_image_tag.as_deref(),
            );
        }
    }

    Ok(auth)
}

#[tauri::command]
async fn fetch_user_views(
    server_url: String,
    user_id: String,
    token: String,
) -> Result<Vec<JellyfinView>, String> {
    let service = JellyfinService::new();
    service
        .get_user_views(&server_url, &user_id, &token)
        .await
        .map_err(|e| format!("Failed to fetch user libraries: {:#}", e))
}

#[tauri::command]
async fn fetch_resume_items(
    server_url: String,
    user_id: String,
    token: String,
) -> Result<Vec<MediaItem>, String> {
    let service = JellyfinService::new();
    let raw_items = service
        .get_resume_items(&server_url, &user_id, &token)
        .await
        .map_err(|e| format!("Failed to fetch continue watching: {:#}", e))?;

    let s_url = server_url.clone();
    let s_tok = token.clone();
    let normalized = raw_items
        .into_iter()
        .map(|item| {
            let val = serde_json::to_value(&item).unwrap_or_default();
            normalize_jellyfin_item(&val, &s_url, Some(&s_tok))
        })
        .collect();

    Ok(normalized)
}

#[tauri::command]
async fn fetch_nextup_items(
    server_url: String,
    user_id: String,
    token: String,
) -> Result<Vec<MediaItem>, String> {
    let service = JellyfinService::new();
    let raw_items = service
        .get_next_up(&server_url, &user_id, &token)
        .await
        .map_err(|e| format!("Failed to fetch next up: {:#}", e))?;

    let s_url = server_url.clone();
    let s_tok = token.clone();
    let normalized = raw_items
        .into_iter()
        .map(|item| {
            let val = serde_json::to_value(&item).unwrap_or_default();
            normalize_jellyfin_item(&val, &s_url, Some(&s_tok))
        })
        .collect();

    Ok(normalized)
}

#[tauri::command]
async fn fetch_library_items(
    server_url: String,
    user_id: String,
    token: String,
    parent_id: Option<String>,
    collection_type: Option<String>,
    limit: Option<u32>,
) -> Result<Vec<MediaItem>, String> {
    let service = JellyfinService::new();
    let raw_items = service
        .get_library_items(
            &server_url,
            &user_id,
            &token,
            parent_id.as_deref(),
            collection_type.as_deref(),
            limit,
        )
        .await
        .map_err(|e| format!("Failed to fetch library items: {:#}", e))?;

    let s_url = server_url.clone();
    let s_tok = token.clone();
    let normalized = raw_items
        .into_iter()
        .map(|item| {
            let val = serde_json::to_value(&item).unwrap_or_default();
            normalize_jellyfin_item(&val, &s_url, Some(&s_tok))
        })
        .collect();

    Ok(normalized)
}

#[tauri::command]
async fn fetch_item_details(
    server_url: String,
    user_id: String,
    item_id: String,
    token: String,
) -> Result<MediaItem, String> {
    let service = JellyfinService::new();
    let raw = service
        .get_item_details(&server_url, &user_id, &item_id, &token)
        .await
        .map_err(|e| format!("Failed to fetch item details: {:#}", e))?;

    let mut item = normalize_jellyfin_item(&raw, &server_url, Some(&token));

    // If this item is a Series, inspect its episodes to populate accurate resolution,
    // audio codec, media sources, and media streams
    let is_series = raw["Type"]
        .as_str()
        .map(|t| t.eq_ignore_ascii_case("Series"))
        .unwrap_or(false);

    if is_series {
        if let Ok(ep_values) = service
            .get_series_episodes_preview(&server_url, &item_id, &user_id, &token, Some(10))
            .await
        {
            let mut best_resolution = String::new();
            let mut best_audio = String::new();
            let mut first_streams: Option<Vec<crate::models::MediaStreamTrack>> = None;
            let mut first_sources: Option<Vec<crate::models::MediaSourceItem>> = None;
            let mut total_run_time_ticks = 0i64;
            let mut episode_count = 0i64;

            for ep_val in &ep_values {
                let ep_item = normalize_jellyfin_item(ep_val, &server_url, Some(&token));
                if !ep_item.resolution.is_empty() {
                    if ep_item.resolution == "4K HDR" {
                        best_resolution = "4K HDR".to_string();
                    } else if ep_item.resolution == "4K" && best_resolution != "4K HDR" {
                        best_resolution = "4K".to_string();
                    } else if ep_item.resolution == "1440p HDR" && !best_resolution.starts_with("4K") {
                        best_resolution = "1440p HDR".to_string();
                    } else if ep_item.resolution == "1440p" && !best_resolution.starts_with("4K") && !best_resolution.ends_with("HDR") {
                        best_resolution = "1440p".to_string();
                    } else if ep_item.resolution == "1080p HDR" && !best_resolution.starts_with("4K") && !best_resolution.starts_with("1440p") {
                        best_resolution = "1080p HDR".to_string();
                    } else if ep_item.resolution == "1080p" && best_resolution.is_empty() {
                        best_resolution = "1080p".to_string();
                    } else if ep_item.resolution == "720p" && best_resolution.is_empty() {
                        best_resolution = "720p".to_string();
                    }
                }

                if best_audio.is_empty() && ep_item.audio_codec != "AAC Stereo" {
                    best_audio = ep_item.audio_codec.clone();
                }

                if first_streams.is_none() && ep_item.media_streams.is_some() {
                    first_streams = ep_item.media_streams;
                }

                if first_sources.is_none() && ep_item.media_sources.is_some() {
                    first_sources = ep_item.media_sources;
                }

                if let Some(ticks) = ep_val["RunTimeTicks"].as_i64() {
                    if ticks > 0 {
                        total_run_time_ticks += ticks;
                        episode_count += 1;
                    }
                }
            }

            if !best_resolution.is_empty() {
                item.resolution = best_resolution;
            }
            if !best_audio.is_empty() {
                item.audio_codec = best_audio;
            }
            if first_streams.is_some() {
                item.media_streams = first_streams;
            }
            if first_sources.is_some() {
                item.media_sources = first_sources;
            }
            if episode_count > 0 && item.duration_minutes == 0 {
                let avg_secs = (total_run_time_ticks / episode_count) / 10_000_000;
                item.duration_minutes = (avg_secs / 60) as i64;
                item.total_duration_seconds = Some(avg_secs);
            }
        }
    }

    Ok(item)
}

#[tauri::command]
async fn fetch_show_seasons(
    server_url: String,
    user_id: String,
    series_id: String,
    token: String,
) -> Result<Vec<SeasonItem>, String> {
    let service = JellyfinService::new();
    let raw_list = service
        .get_show_seasons(&server_url, &user_id, &series_id, &token)
        .await
        .map_err(|e| format!("Failed to fetch seasons: {:#}", e))?;

    let s_url = server_url.clone();
    let s_tok = token.clone();
    let list = raw_list
        .into_iter()
        .map(|v| normalize_season_item(&v, &s_url, Some(&s_tok)))
        .collect();

    Ok(list)
}

#[tauri::command]
async fn fetch_season_episodes(
    server_url: String,
    user_id: String,
    series_id: String,
    season_id: String,
    token: String,
) -> Result<Vec<MediaItem>, String> {
    let service = JellyfinService::new();
    let raw_list = service
        .get_season_episodes(&server_url, &user_id, &series_id, &season_id, &token)
        .await
        .map_err(|e| format!("Failed to fetch season episodes: {:#}", e))?;

    let s_url = server_url.clone();
    let s_tok = token.clone();
    let list = raw_list
        .into_iter()
        .map(|v| normalize_jellyfin_item(&v, &s_url, Some(&s_tok)))
        .collect();

    Ok(list)
}

#[tauri::command]
async fn fetch_series_episodes(
    server_url: String,
    series_id: String,
    user_id: String,
    token: String,
) -> Result<Vec<MediaItem>, String> {
    let service = JellyfinService::new();
    let raw_items = service
        .get_series_episodes(&server_url, &series_id, &user_id, &token)
        .await
        .map_err(|e| format!("Failed to fetch episodes: {:#}", e))?;

    let s_url = server_url.clone();
    let s_tok = token.clone();
    let normalized = raw_items
        .into_iter()
        .map(|item| {
            let val = serde_json::to_value(&item).unwrap_or_default();
            normalize_jellyfin_item(&val, &s_url, Some(&s_tok))
        })
        .collect();

    Ok(normalized)
}

#[tauri::command]
async fn fetch_music_artists(
    server_url: String,
    user_id: String,
    parent_id: Option<String>,
    is_album_artist: bool,
    token: String,
) -> Result<Vec<MusicArtist>, String> {
    let service = JellyfinService::new();
    let raw_list = service
        .get_music_artists(
            &server_url,
            &user_id,
            parent_id.as_deref(),
            is_album_artist,
            &token,
        )
        .await
        .map_err(|e| format!("Failed to fetch music artists: {:#}", e))?;

    let s_url = server_url.clone();
    let artists = raw_list
        .into_iter()
        .map(|v| {
            let id = v["Id"].as_str().unwrap_or_default().to_string();
            let name = v["Name"].as_str().unwrap_or("Artist").to_string();
            let overview = v["Overview"].as_str().map(|s| s.to_string());
            let genres = v["Genres"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|g| g.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            let primary_tag = v["ImageTags"]["Primary"].as_str().map(|s| s.to_string());
            let backdrop_tags: Vec<String> = v["BackdropImageTags"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|g| g.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();

            let poster_url = primary_tag.as_ref().map(|t| {
                format!("{}/Items/{}/Images/Primary?tag={}&quality=90&maxWidth=400", s_url, id, t)
            });
            let backdrop_url = backdrop_tags.first().map(|t| {
                format!("{}/Items/{}/Images/Backdrop?tag={}&quality=85&maxWidth=1920", s_url, id, t)
            });

            MusicArtist {
                id,
                name,
                overview,
                genres,
                primary_image_tag: primary_tag,
                backdrop_image_tags: Some(backdrop_tags),
                poster_url,
                backdrop_url,
                albums_count: None,
            }
        })
        .collect();

    Ok(artists)
}

#[tauri::command]
async fn set_item_favorite(
    server_url: String,
    user_id: String,
    item_id: String,
    is_favorite: bool,
    token: String,
) -> Result<(), String> {
    let service = JellyfinService::new();
    service
        .set_favorite(&server_url, &user_id, &item_id, is_favorite, &token)
        .await
        .map_err(|e| format!("Failed to toggle favorite: {:#}", e))
}

#[tauri::command]
async fn mark_item_played(
    server_url: String,
    user_id: String,
    item_id: String,
    token: String,
) -> Result<(), String> {
    let service = JellyfinService::new();
    service
        .mark_played(&server_url, &user_id, &item_id, &token)
        .await
        .map_err(|e| format!("Failed to mark item played: {:#}", e))
}

#[tauri::command]
async fn mark_item_unplayed(
    server_url: String,
    user_id: String,
    item_id: String,
    token: String,
) -> Result<(), String> {
    let service = JellyfinService::new();
    service
        .mark_unplayed(&server_url, &user_id, &item_id, &token)
        .await
        .map_err(|e| format!("Failed to mark item unplayed: {:#}", e))
}

#[tauri::command]
async fn launch_mpv_player(
    stream_url: String,
    title: String,
    start_seconds: Option<u64>,
    hwdec: Option<String>,
    token: Option<String>,
    audio_id: Option<String>,
    subtitle_id: Option<String>,
    audio_lang: Option<String>,
    subtitle_lang: Option<String>,
    cache_size: Option<String>,
    passthrough: Option<bool>,
) -> Result<String, String> {
    mpv_runner::spawn_mpv(
        &stream_url,
        &title,
        start_seconds,
        hwdec.as_deref(),
        token.as_deref(),
        audio_id.as_deref(),
        subtitle_id.as_deref(),
        audio_lang.as_deref(),
        subtitle_lang.as_deref(),
        cache_size.as_deref(),
        passthrough,
    )
}

#[tauri::command]
fn check_mpv_installed() -> bool {
    mpv_runner::find_mpv_binary().is_some()
}

// Session & Server Storage (SQLite Native)
#[tauri::command]
async fn get_saved_servers(
    state: State<'_, Mutex<AppState>>,
) -> Result<Vec<JellyfinServer>, String> {
    if let Ok(guard) = state.lock() {
        guard.cache.get_saved_servers().map_err(|e| e.to_string())
    } else {
        Err("Failed to acquire state lock".to_string())
    }
}

#[tauri::command]
async fn save_server(
    server: JellyfinServer,
    state: State<'_, Mutex<AppState>>,
) -> Result<(), String> {
    if let Ok(guard) = state.lock() {
        guard.cache.save_server(&server).map_err(|e| e.to_string())
    } else {
        Err("Failed to acquire state lock".to_string())
    }
}

#[tauri::command]
async fn remove_server(
    server_id_or_url: String,
    state: State<'_, Mutex<AppState>>,
) -> Result<(), String> {
    if let Ok(guard) = state.lock() {
        guard.cache.remove_server(&server_id_or_url).map_err(|e| e.to_string())
    } else {
        Err("Failed to acquire state lock".to_string())
    }
}

#[tauri::command]
async fn get_saved_profiles(
    state: State<'_, Mutex<AppState>>,
) -> Result<Vec<JellyfinSession>, String> {
    if let Ok(guard) = state.lock() {
        guard.cache.get_saved_profiles().map_err(|e| e.to_string())
    } else {
        Err("Failed to acquire state lock".to_string())
    }
}

#[tauri::command]
async fn clear_native_session(
    user_id: Option<String>,
    state: State<'_, Mutex<AppState>>,
) -> Result<(), String> {
    if let Ok(guard) = state.lock() {
        if let Some(uid) = user_id {
            guard.cache.delete_profile(&uid).map_err(|e| e.to_string())?;
        } else {
            guard.cache.clear_profiles().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

// Settings storage
#[tauri::command]
async fn get_native_setting(
    key: String,
    state: State<'_, Mutex<AppState>>,
) -> Result<Option<String>, String> {
    if let Ok(guard) = state.lock() {
        guard.cache.get_setting(&key).map_err(|e| e.to_string())
    } else {
        Err("Failed to acquire state lock".to_string())
    }
}

#[tauri::command]
async fn set_native_setting(
    key: String,
    value: String,
    state: State<'_, Mutex<AppState>>,
) -> Result<(), String> {
    if let Ok(guard) = state.lock() {
        guard.cache.set_setting(&key, &value).map_err(|e| e.to_string())
    } else {
        Err("Failed to acquire state lock".to_string())
    }
}

// Image scraping & management
#[tauri::command]
async fn fetch_item_images(
    server_url: String,
    item_id: String,
    token: String,
) -> Result<Vec<serde_json::Value>, String> {
    let service = JellyfinService::new();
    service
        .get_item_images(&server_url, &item_id, &token)
        .await
        .map_err(|e| format!("Failed to fetch images: {:#}", e))
}

#[tauri::command]
async fn fetch_remote_images(
    server_url: String,
    item_id: String,
    image_type: Option<String>,
    token: String,
) -> Result<serde_json::Value, String> {
    let service = JellyfinService::new();
    service
        .get_remote_images(&server_url, &item_id, image_type.as_deref(), &token)
        .await
        .map_err(|e| format!("Failed to fetch remote images: {:#}", e))
}

#[tauri::command]
async fn download_remote_image(
    server_url: String,
    item_id: String,
    image_type: String,
    image_url: String,
    token: String,
) -> Result<(), String> {
    let service = JellyfinService::new();
    service
        .download_remote_image(&server_url, &item_id, &image_type, &image_url, &token)
        .await
        .map_err(|e| format!("Failed to download image: {:#}", e))
}

#[tauri::command]
async fn delete_item_image(
    server_url: String,
    item_id: String,
    image_type: String,
    index: Option<i32>,
    token: String,
) -> Result<(), String> {
    let service = JellyfinService::new();
    service
        .delete_item_image(&server_url, &item_id, &image_type, index, &token)
        .await
        .map_err(|e| format!("Failed to delete image: {:#}", e))
}

// Playback reporting
#[tauri::command]
async fn report_playback_start(
    server_url: String,
    item_id: String,
    token: String,
) -> Result<(), String> {
    let service = JellyfinService::new();
    service
        .report_playback_start(&server_url, &item_id, &token)
        .await
        .map_err(|e| format!("Failed to report playback start: {:#}", e))
}

#[tauri::command]
async fn report_playback_progress(
    server_url: String,
    item_id: String,
    position_ticks: i64,
    is_paused: bool,
    token: String,
) -> Result<(), String> {
    let service = JellyfinService::new();
    service
        .report_playback_progress(&server_url, &item_id, position_ticks, is_paused, &token)
        .await
        .map_err(|e| format!("Failed to report playback progress: {:#}", e))
}

#[tauri::command]
async fn report_playback_stopped(
    server_url: String,
    item_id: String,
    position_ticks: i64,
    token: String,
) -> Result<(), String> {
    let service = JellyfinService::new();
    service
        .report_playback_stopped(&server_url, &item_id, position_ticks, &token)
        .await
        .map_err(|e| format!("Failed to report playback stopped: {:#}", e))
}

// Server Dashboard & Maintenance Tasks
#[tauri::command]
async fn fetch_server_sessions(
    server_url: String,
    token: String,
) -> Result<Vec<ServerSessionInfo>, String> {
    let service = JellyfinService::new();
    let raw = service
        .get_server_sessions(&server_url, &token)
        .await
        .map_err(|e| format!("Failed to fetch server sessions: {:#}", e))?;

    let sessions = raw
        .into_iter()
        .map(|s| {
            let id = s["Id"].as_str().unwrap_or_default().to_string();
            let user_id = s["UserId"].as_str().map(|u| u.to_string());
            let user_name = s["UserName"].as_str().map(|u| u.to_string());
            let client = s["Client"].as_str().map(|c| c.to_string());
            let device_name = s["DeviceName"].as_str().map(|d| d.to_string());
            let device_id = s["DeviceId"].as_str().map(|d| d.to_string());
            let app_version = s["ApplicationVersion"].as_str().map(|a| a.to_string());

            let now_playing = if s["NowPlayingItem"].is_object() {
                Some(normalize_jellyfin_item(&s["NowPlayingItem"], &server_url, Some(&token)))
            } else {
                None
            };

            let play_state = if s["PlayState"].is_object() {
                let ps = &s["PlayState"];
                Some(models::ServerPlayState {
                    position_ticks: ps["PositionTicks"].as_i64(),
                    can_seek: ps["CanSeek"].as_bool(),
                    is_paused: ps["IsPaused"].as_bool(),
                    is_muted: ps["IsMuted"].as_bool(),
                    volume_level: ps["VolumeLevel"].as_i64().map(|v| v as i32),
                    play_method: ps["PlayMethod"].as_str().map(|m| m.to_string()),
                })
            } else {
                None
            };

            let transcode_reasons = s["TranscodingInfo"]["TranscodeReasons"]
                .as_array()
                .map(|arr| arr.iter().filter_map(|r| r.as_str().map(|s| s.to_string())).collect());

            ServerSessionInfo {
                id,
                user_id,
                user_name,
                client,
                device_name,
                device_id,
                application_version: app_version,
                now_playing_item: now_playing,
                play_state,
                transcode_reasons,
            }
        })
        .collect();

    Ok(sessions)
}

#[tauri::command]
async fn fetch_scheduled_tasks(
    server_url: String,
    token: String,
) -> Result<Vec<ScheduledTaskInfo>, String> {
    let service = JellyfinService::new();
    let raw = service
        .get_scheduled_tasks(&server_url, &token)
        .await
        .map_err(|e| format!("Failed to fetch scheduled tasks: {:#}", e))?;

    let tasks = raw
        .into_iter()
        .map(|t| {
            let id = t["Id"].as_str().unwrap_or_default().to_string();
            let name = t["Name"].as_str().unwrap_or("Task").to_string();
            let state = t["State"].as_str().unwrap_or("Idle").to_string();
            let current_progress_percentage = t["CurrentProgressPercentage"].as_f64().map(|f| f as f32);
            let description = t["Description"].as_str().map(|s| s.to_string());
            let category = t["Category"].as_str().map(|s| s.to_string());

            let last_result = if t["LastExecutionResult"].is_object() {
                let lr = &t["LastExecutionResult"];
                Some(models::TaskExecutionResult {
                    start_time_utc: lr["StartTimeUtc"].as_str().map(|s| s.to_string()),
                    end_time_utc: lr["EndTimeUtc"].as_str().map(|s| s.to_string()),
                    status: lr["Status"].as_str().map(|s| s.to_string()),
                })
            } else {
                None
            };

            ScheduledTaskInfo {
                id,
                name,
                state,
                current_progress_percentage,
                description,
                category,
                last_execution_result: last_result,
            }
        })
        .collect();

    Ok(tasks)
}

#[tauri::command]
async fn start_scheduled_task(
    server_url: String,
    task_id: String,
    token: String,
) -> Result<(), String> {
    let service = JellyfinService::new();
    service
        .start_scheduled_task(&server_url, &task_id, &token)
        .await
        .map_err(|e| format!("Failed to start task: {:#}", e))
}

#[tauri::command]
async fn stop_scheduled_task(
    server_url: String,
    task_id: String,
    token: String,
) -> Result<(), String> {
    let service = JellyfinService::new();
    service
        .stop_scheduled_task(&server_url, &task_id, &token)
        .await
        .map_err(|e| format!("Failed to stop task: {:#}", e))
}

#[tauri::command]
async fn fetch_activity_logs(
    server_url: String,
    limit: Option<u32>,
    token: String,
) -> Result<Vec<ActivityLogEntry>, String> {
    let service = JellyfinService::new();
    let raw = service
        .get_activity_logs(&server_url, limit.unwrap_or(30), &token)
        .await
        .map_err(|e| format!("Failed to fetch activity logs: {:#}", e))?;

    let logs = raw
        .into_iter()
        .map(|l| ActivityLogEntry {
            id: l["Id"].as_i64().unwrap_or(0),
            name: l["Name"].as_str().unwrap_or_default().to_string(),
            overview: l["Overview"].as_str().map(|s| s.to_string()),
            short_overview: l["ShortOverview"].as_str().map(|s| s.to_string()),
            log_type: l["Type"].as_str().map(|s| s.to_string()),
            date: l["Date"].as_str().unwrap_or_default().to_string(),
            severity: l["Severity"].as_str().map(|s| s.to_string()),
        })
        .collect();

    Ok(logs)
}

#[tauri::command]
async fn fetch_server_system_info(
    server_url: String,
    token: String,
) -> Result<ServerSystemInfo, String> {
    let service = JellyfinService::new();
    let raw = service
        .get_system_info(&server_url, &token)
        .await
        .map_err(|e| format!("Failed to fetch system info: {:#}", e))?;

    Ok(ServerSystemInfo {
        server_name: raw["ServerName"].as_str().unwrap_or("Jellyfin Server").to_string(),
        version: raw["Version"].as_str().unwrap_or("10.8+").to_string(),
        id: raw["Id"].as_str().unwrap_or_default().to_string(),
        operating_system: raw["OperatingSystem"].as_str().map(|s| s.to_string()),
        architecture: raw["SystemArchitecture"].as_str().map(|s| s.to_string()),
        local_address: raw["LocalAddress"].as_str().map(|s| s.to_string()),
        wan_address: raw["WanAddress"].as_str().map(|s| s.to_string()),
        web_socket_port_number: raw["WebSocketPortNumber"].as_i64().map(|p| p as i32),
        has_pending_restart: raw["HasPendingRestart"].as_bool(),
        can_self_restart: raw["CanSelfRestart"].as_bool(),
    })
}

#[tauri::command]
async fn fetch_server_virtual_folders(
    server_url: String,
    token: String,
) -> Result<Vec<ServerVirtualFolder>, String> {
    let service = JellyfinService::new();
    let raw = service
        .get_virtual_folders(&server_url, &token)
        .await
        .map_err(|e| format!("Failed to fetch virtual folders: {:#}", e))?;

    let folders = raw
        .into_iter()
        .map(|f| {
            let name = f["Name"].as_str().unwrap_or("Folder").to_string();
            let locations = f["Locations"]
                .as_array()
                .map(|arr| arr.iter().filter_map(|l| l.as_str().map(|s| s.to_string())).collect())
                .unwrap_or_default();
            let collection_type = f["CollectionType"].as_str().map(|c| c.to_string());
            let item_id = f["ItemId"].as_str().map(|s| s.to_string());
            let primary_image_item_id = f["PrimaryImageItemId"].as_str().map(|s| s.to_string());

            ServerVirtualFolder {
                name,
                locations,
                collection_type,
                item_id,
                primary_image_item_id,
            }
        })
        .collect();

    Ok(folders)
}

#[tauri::command]
async fn refresh_item_metadata(
    server_url: String,
    item_id: String,
    token: String,
) -> Result<(), String> {
    let service = JellyfinService::new();
    service
        .refresh_metadata(&server_url, &item_id, &token)
        .await
        .map_err(|e| format!("Failed to refresh metadata: {:#}", e))
}

#[tauri::command]
async fn refresh_library_scan(
    server_url: String,
    token: String,
) -> Result<(), String> {
    let service = JellyfinService::new();
    service
        .refresh_library(&server_url, &token)
        .await
        .map_err(|e| format!("Failed to refresh library: {:#}", e))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let cache_dir = std::env::temp_dir().join("crustyfin_cache");
    let cache = CacheManager::new(&cache_dir).expect("Failed to initialize SQLite cache");
    let app_state = AppState {
        jellyfin: JellyfinService::new(),
        cache,
    };

    tauri::Builder::default()
        .manage(Mutex::new(app_state))
        .plugin(tauri_plugin_log::Builder::default().build())
        .invoke_handler(tauri::generate_handler![
            test_jellyfin_server,
            fetch_public_users,
            login_jellyfin,
            fetch_user_views,
            fetch_resume_items,
            fetch_nextup_items,
            fetch_library_items,
            fetch_item_details,
            fetch_show_seasons,
            fetch_season_episodes,
            fetch_series_episodes,
            fetch_music_artists,
            set_item_favorite,
            mark_item_played,
            mark_item_unplayed,
            launch_mpv_player,
            check_mpv_installed,
            clear_native_session,
            get_saved_servers,
            save_server,
            remove_server,
            get_saved_profiles,
            get_native_setting,
            set_native_setting,
            fetch_item_images,
            fetch_remote_images,
            download_remote_image,
            delete_item_image,
            report_playback_start,
            report_playback_progress,
            report_playback_stopped,
            fetch_server_sessions,
            fetch_scheduled_tasks,
            start_scheduled_task,
            stop_scheduled_task,
            fetch_activity_logs,
            fetch_server_system_info,
            fetch_server_virtual_folders,
            refresh_item_metadata,
            refresh_library_scan,
        ])
        .run(tauri::generate_context!())
        .expect("error while running CrustyFin tauri application");
}

pub mod cache;
pub mod jellyfin;
pub mod mpv_runner;

use cache::CacheManager;
use jellyfin::{
    JellyfinAuthResponse, JellyfinItem, JellyfinService, JellyfinView, PublicServerInfo,
};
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
) -> Result<Vec<jellyfin::JellyfinPublicUser>, String> {
    let service = JellyfinService::new();
    service
        .get_public_users(&server_url)
        .await
        .map_err(|e| format!("Failed to fetch public users: {:#}", e))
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
) -> Result<Vec<JellyfinItem>, String> {
    let service = JellyfinService::new();
    service
        .get_resume_items(&server_url, &user_id, &token)
        .await
        .map_err(|e| format!("Failed to fetch continue watching: {:#}", e))
}

#[tauri::command]
async fn fetch_nextup_items(
    server_url: String,
    user_id: String,
    token: String,
) -> Result<Vec<JellyfinItem>, String> {
    let service = JellyfinService::new();
    service
        .get_next_up(&server_url, &user_id, &token)
        .await
        .map_err(|e| format!("Failed to fetch next up: {:#}", e))
}

#[tauri::command]
async fn fetch_library_items(
    server_url: String,
    user_id: String,
    token: String,
    parent_id: Option<String>,
    collection_type: Option<String>,
    limit: Option<u32>,
) -> Result<Vec<JellyfinItem>, String> {
    let service = JellyfinService::new();
    service
        .get_library_items(
            &server_url,
            &user_id,
            &token,
            parent_id.as_deref(),
            collection_type.as_deref(),
            limit,
        )
        .await
        .map_err(|e| format!("Failed to fetch library items: {:#}", e))
}

#[tauri::command]
async fn fetch_series_episodes(
    server_url: String,
    series_id: String,
    user_id: String,
    token: String,
) -> Result<Vec<JellyfinItem>, String> {
    let service = JellyfinService::new();
    service
        .get_series_episodes(&server_url, &series_id, &user_id, &token)
        .await
        .map_err(|e| format!("Failed to fetch episodes: {:#}", e))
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
fn check_mpv_installed() -> bool {
    mpv_runner::find_mpv_binary().is_some()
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
            fetch_series_episodes,
            mark_item_played,
            mark_item_unplayed,
            launch_mpv_player,
            check_mpv_installed,
            clear_native_session
        ])
        .run(tauri::generate_context!())
        .expect("error while running CrustyFin tauri application");
}

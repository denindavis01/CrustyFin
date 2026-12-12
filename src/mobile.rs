use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::backend::cache::CacheManager;
use crate::backend::jellyfin::{JellyfinService, PlaybackReportMeta, user_facing_error};
use crate::backend::models::{JellyfinSession, LibraryView, MediaItem, SeasonItem};
use crate::backend::normalizer::{
    build_stream_url_with_options, build_user_avatar_url, client_device_id, encode_path_segment,
    normalize_server_url, set_client_device_id, validate_and_normalize_server_url,
};

static CORE: RwLock<Option<MobileCore>> = RwLock::new(None);

#[derive(Clone)]
struct MobileCore {
    service: Arc<JellyfinService>,
    session: Arc<Mutex<Option<JellyfinSession>>>,
}

impl MobileCore {
    fn new() -> Self {
        Self {
            service: Arc::new(JellyfinService::new()),
            session: Arc::new(Mutex::new(None)),
        }
    }

    fn lock_session(&self) -> MutexGuard<'_, Option<JellyfinSession>> {
        self.session.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn active_session(&self) -> Result<JellyfinSession> {
        self.lock_session()
            .clone()
            .ok_or_else(|| anyhow::anyhow!("No active Jellyfin session"))
    }
}

fn core() -> Result<MobileCore> {
    CORE.read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .ok_or_else(|| anyhow::anyhow!("CrustyFin mobile core is not initialized"))
}

fn required_str(input: &Value, key: &str) -> Result<String> {
    input
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| anyhow::anyhow!("Missing required field '{key}'"))
}

fn optional_str(input: &Value, key: &str) -> Option<String> {
    input
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn optional_u32(input: &Value, key: &str, fallback: u32) -> u32 {
    input
        .get(key)
        .and_then(Value::as_u64)
        .map(|v| v.min(u32::MAX as u64) as u32)
        .unwrap_or(fallback)
}

fn optional_f64(input: &Value, key: &str) -> f64 {
    input.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

fn optional_bool(input: &Value, key: &str) -> bool {
    input.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn session_json(session: &JellyfinSession) -> Value {
    let mut value = serde_json::to_value(session).unwrap_or_else(|_| json!({}));
    if let Some(obj) = value.as_object_mut() {
        obj.insert(
            "avatarUrl".into(),
            build_user_avatar_url(
                &session.server_url,
                &session.user_id,
                session.primary_image_tag.as_deref(),
            )
            .map(Value::String)
            .unwrap_or(Value::Null),
        );
    }
    value
}

fn initialize(input: &Value) -> Result<Value> {
    let cache_dir = required_str(input, "cacheDir")?;
    let path = Path::new(&cache_dir);
    std::fs::create_dir_all(path)?;
    let cache = CacheManager::new(path)?;
    let device_id = cache.get_or_create_device_id();
    set_client_device_id(&device_id);
    *CORE.write().unwrap_or_else(|e| e.into_inner()) = Some(MobileCore::new());
    Ok(json!({
        "apiVersion": mobile_api_version(),
        "deviceId": device_id,
    }))
}

async fn login(core: MobileCore, input: &Value) -> Result<Value> {
    let server_url = validate_and_normalize_server_url(&required_str(input, "serverUrl")?)
        .map_err(anyhow::Error::msg)?;
    let username = required_str(input, "username")?;
    let password = input
        .get("password")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let (info, auth) = {
        let service = core.service.clone();
        let info = service.test_connection(&server_url).await?;
        let auth = service
            .authenticate(&server_url, &username, &password)
            .await?;
        (info, auth)
    };
    let session = JellyfinSession {
        server_url,
        user_id: auth.user.id,
        username: auth.user.name,
        token: auth.access_token,
        server_name: Some(info.server_name),
        server_id: auth.server_id.or(Some(info.id)),
        primary_image_tag: auth.user.primary_image_tag,
        local_url: None,
        remote_url: None,
    };
    *core.lock_session() = Some(session.clone());
    Ok(session_json(&session))
}

async fn restore_session(core: MobileCore, input: &Value) -> Result<Value> {
    let mut session: JellyfinSession = serde_json::from_value(input.clone())?;
    session.server_url =
        validate_and_normalize_server_url(&session.server_url).map_err(anyhow::Error::msg)?;
    let user = core
        .service
        .validate_session(&session.server_url, &session.token)
        .await?
        .ok_or_else(|| anyhow::anyhow!("The saved Jellyfin session has expired"))?;
    session.user_id = user.id;
    session.username = user.name;
    session.primary_image_tag = user.primary_image_tag.or(session.primary_image_tag);
    *core.lock_session() = Some(session.clone());
    Ok(session_json(&session))
}

async fn logout(core: MobileCore) -> Result<Value> {
    if let Some(session) = core.lock_session().take() {
        let _ = core
            .service
            .logout_session(&session.server_url, &session.token)
            .await;
    }
    Ok(json!({ "loggedOut": true }))
}

async fn home(core: MobileCore) -> Result<Value> {
    let session = core.active_session()?;
    let service = core.service.clone();
    let (views, resume, next_up) = tokio::try_join!(
        service.get_user_views(&session.server_url, &session.user_id, &session.token),
        service.fetch_continue_watching(&session.server_url, &session.user_id, &session.token),
        service.fetch_next_up(&session.server_url, &session.user_id, &session.token),
    )?;
    let libraries: Vec<LibraryView> = views
        .iter()
        .map(|v| LibraryView {
            id: v.id.clone(),
            name: v.name.clone(),
            collection_type: v.collection_type.clone(),
        })
        .collect();
    let latest_fetches = views.iter().take(8).map(|view| {
        let service = core.service.clone();
        let session = session.clone();
        async move {
            service
                .fetch_latest_media(
                    &session.server_url,
                    &session.user_id,
                    &session.token,
                    Some(&view.id),
                    16,
                )
                .await
                .ok()
                .map(|items| (view.clone(), items))
        }
    });
    let latest: Vec<Value> = futures::future::join_all(latest_fetches)
        .await
        .into_iter()
        .flatten()
        .filter(|(_, items)| !items.is_empty())
        .map(|(view, items)| {
            json!({
                "libraryId": view.id,
                "libraryName": view.name,
                "collectionType": view.collection_type,
                "items": items,
            })
        })
        .collect();
    Ok(json!({
        "libraries": libraries,
        "resume": resume,
        "nextUp": next_up,
        "latest": latest,
    }))
}

async fn library(core: MobileCore, input: &Value) -> Result<Value> {
    let session = core.active_session()?;
    let items = core
        .service
        .fetch_library_media(
            &session.server_url,
            &session.user_id,
            &session.token,
            optional_str(input, "parentId").as_deref(),
            optional_str(input, "collectionType").as_deref(),
            Some(optional_u32(input, "limit", 240)),
        )
        .await?;
    Ok(json!({ "items": items }))
}

async fn search(core: MobileCore, input: &Value) -> Result<Value> {
    let session = core.active_session()?;
    let query = required_str(input, "query")?;
    let items = core
        .service
        .search_media(
            &session.server_url,
            &session.user_id,
            &session.token,
            &query,
            optional_u32(input, "limit", 80),
        )
        .await?;
    Ok(json!({ "items": items }))
}

async fn details(core: MobileCore, input: &Value) -> Result<Value> {
    let session = core.active_session()?;
    let item_id = required_str(input, "itemId")?;
    let item = core
        .service
        .fetch_typed_item_details(
            &session.server_url,
            &session.user_id,
            &item_id,
            &session.token,
        )
        .await?;
    let kind = item
        .media_type
        .as_deref()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let seasons: Vec<SeasonItem> = if kind == "series" {
        core.service
            .fetch_typed_show_seasons(
                &session.server_url,
                &session.user_id,
                &item.id,
                &session.token,
            )
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let children: Vec<MediaItem> = if matches!(
        kind.as_str(),
        "musicalbum" | "playlist" | "boxset" | "musicartist"
    ) {
        core.service
            .fetch_container_tracks(&session.server_url, &session.user_id, &session.token, &item)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    Ok(json!({
        "item": item,
        "seasons": seasons,
        "children": children,
    }))
}

async fn children(core: MobileCore, input: &Value) -> Result<Value> {
    let session = core.active_session()?;
    let parent_id = required_str(input, "parentId")?;
    let items = core
        .service
        .fetch_child_items(
            &session.server_url,
            &session.user_id,
            &session.token,
            Some(&parent_id),
            None,
            None,
            optional_str(input, "includeItemTypes").as_deref(),
            optional_u32(input, "limit", 500),
        )
        .await?;
    Ok(json!({ "items": items }))
}

async fn season_episodes(core: MobileCore, input: &Value) -> Result<Value> {
    let session = core.active_session()?;
    let items = core
        .service
        .fetch_typed_season_episodes(
            &session.server_url,
            &session.user_id,
            &required_str(input, "seriesId")?,
            &required_str(input, "seasonId")?,
            &session.token,
        )
        .await?;
    Ok(json!({ "items": items }))
}

fn append_query_token(raw_url: &str, token: &str) -> String {
    let Ok(mut parsed) = url::Url::parse(raw_url) else {
        return raw_url.to_string();
    };
    parsed.query_pairs_mut().append_pair("ApiKey", token);
    parsed.to_string()
}

fn play_session_id(item_id: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    format!("cf{:x}{:x}", nanos, item_id.len())
}

fn build_hls_url(
    server_url: &str,
    item_id: &str,
    media_source_id: Option<&str>,
    is_audio: bool,
    play_session_id: &str,
) -> String {
    let clean = normalize_server_url(server_url);
    let encoded = encode_path_segment(item_id);
    let kind = if is_audio { "Audio" } else { "Videos" };
    let mut parsed = url::Url::parse(&format!("{}/{}/{}/master.m3u8", clean, kind, encoded))
        .unwrap_or_else(|_| url::Url::parse("http://localhost").expect("valid fallback URL"));
    {
        let mut query = parsed.query_pairs_mut();
        if let Some(source) = media_source_id.filter(|s| !s.is_empty()) {
            query.append_pair("mediaSourceId", source);
        }
        query.append_pair("audioCodec", "aac");
        query.append_pair("audioBitRate", "192000");
        query.append_pair("maxAudioChannels", "2");
        if !is_audio {
            query.append_pair("videoCodec", "h264");
            query.append_pair("videoBitRate", "20000000");
            query.append_pair("maxWidth", "1920");
            query.append_pair("segmentContainer", "ts");
            query.append_pair("breakOnNonKeyFrames", "false");
        }
        query.append_pair("playSessionId", play_session_id);
        query.append_pair("deviceId", &client_device_id(server_url));
    }
    parsed.to_string()
}

async fn playback(core: MobileCore, input: &Value) -> Result<Value> {
    let session = core.active_session()?;
    let item_id = required_str(input, "itemId")?;
    let item = core
        .service
        .fetch_typed_item_details(
            &session.server_url,
            &session.user_id,
            &item_id,
            &session.token,
        )
        .await?;
    let kind = item
        .media_type
        .as_deref()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(
        kind.as_str(),
        "movie" | "episode" | "audio" | "video" | "musicvideo"
    ) {
        bail!("This item cannot be played directly");
    }
    let is_audio = kind == "audio";
    let requested_source = optional_str(input, "mediaSourceId");
    let source = item.media_sources.as_ref().and_then(|sources| {
        requested_source
            .as_deref()
            .and_then(|id| sources.iter().find(|source| source.id == id))
            .or_else(|| sources.first())
    });
    let source_id = source.map(|source| source.id.clone());
    let stream_url = build_stream_url_with_options(
        &session.server_url,
        &item.id,
        source_id.as_deref(),
        is_audio,
    );
    let start_seconds = item
        .playback_position_seconds
        .filter(|seconds| *seconds > 5)
        .map(|seconds| match item.total_duration_seconds {
            Some(duration) if duration > 10 => seconds.min(duration.saturating_sub(5)),
            _ => seconds,
        });
    let play_session_id = play_session_id(&item.id);
    let hls_url = build_hls_url(
        &session.server_url,
        &item.id,
        source_id.as_deref(),
        is_audio,
        &play_session_id,
    );
    let authorization =
        JellyfinService::authorization_header_value(&session.server_url, Some(&session.token));
    Ok(json!({
        "item": item,
        "mediaSourceId": source_id,
        "playSessionId": play_session_id,
        "streamUrl": stream_url,
        "transcodingUrl": hls_url,
        "authenticatedStreamUrl": append_query_token(&stream_url, &session.token),
        "authenticatedTranscodingUrl": append_query_token(&hls_url, &session.token),
        "authorizationHeader": authorization,
        "startPositionSeconds": start_seconds.unwrap_or(0),
        "isAudio": is_audio,
    }))
}

async fn report_playback(core: MobileCore, input: &Value) -> Result<Value> {
    let session = core.active_session()?;
    let item_id = required_str(input, "itemId")?;
    let media_source_id = optional_str(input, "mediaSourceId");
    let meta = if let Some(play_session_id) = optional_str(input, "playSessionId") {
        PlaybackReportMeta {
            item_id,
            media_source_id,
            play_session_id,
        }
    } else {
        PlaybackReportMeta::new(item_id, media_source_id)
    };
    let ticks = (optional_f64(input, "positionSeconds").max(0.0) * 10_000_000.0) as i64;
    let paused = optional_bool(input, "paused");
    match required_str(input, "event")?.as_str() {
        "start" => {
            core.service
                .report_playback_start(&session.server_url, &meta, ticks, paused, &session.token)
                .await?
        }
        "progress" => {
            core.service
                .report_playback_progress(
                    &session.server_url,
                    &meta,
                    ticks,
                    paused,
                    "TimeUpdate",
                    &session.token,
                )
                .await?
        }
        "stop" => {
            core.service
                .report_playback_stopped(&session.server_url, &meta, ticks, &session.token)
                .await?
        }
        other => bail!("Unknown playback report event '{other}'"),
    }
    Ok(json!({ "reported": true }))
}

async fn set_favorite(core: MobileCore, input: &Value) -> Result<Value> {
    let session = core.active_session()?;
    core.service
        .set_favorite(
            &session.server_url,
            &session.user_id,
            &required_str(input, "itemId")?,
            optional_bool(input, "favorite"),
            &session.token,
        )
        .await?;
    Ok(json!({ "updated": true }))
}

async fn mark_played(core: MobileCore, input: &Value) -> Result<Value> {
    let session = core.active_session()?;
    let item_id = required_str(input, "itemId")?;
    if optional_bool(input, "played") {
        core.service
            .mark_played(
                &session.server_url,
                &session.user_id,
                &item_id,
                &session.token,
            )
            .await?;
    } else {
        core.service
            .mark_unplayed(
                &session.server_url,
                &session.user_id,
                &item_id,
                &session.token,
            )
            .await?;
    }
    Ok(json!({ "updated": true }))
}

fn handle_command(input: Value) -> Result<Value> {
    let command = required_str(&input, "command")?;
    if command == "initialize" {
        return initialize(&input);
    }
    let core = core()?;
    crate::tokio_rt::runtime().block_on(async move {
        match command.as_str() {
            "login" => login(core, &input).await,
            "restoreSession" => restore_session(core, &input).await,
            "logout" => logout(core).await,
            "home" => home(core).await,
            "library" => library(core, &input).await,
            "search" => search(core, &input).await,
            "details" => details(core, &input).await,
            "children" => children(core, &input).await,
            "seasonEpisodes" => season_episodes(core, &input).await,
            "playback" => playback(core, &input).await,
            "reportPlayback" => report_playback(core, &input).await,
            "setFavorite" => set_favorite(core, &input).await,
            "markPlayed" => mark_played(core, &input).await,
            _ => bail!("Unknown mobile command '{command}'"),
        }
    })
}

pub fn handle_json_call(raw_input: &str) -> String {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        serde_json::from_str(raw_input)
            .map_err(anyhow::Error::from)
            .and_then(handle_command)
    }))
    .unwrap_or_else(|_| anyhow::bail!("CrustyFin core panicked while handling the request"));
    let envelope = match result {
        Ok(data) => json!({ "ok": true, "data": data }),
        Err(error) => json!({
            "ok": false,
            "error": user_facing_error(&error),
        }),
    };
    serde_json::to_string(&envelope)
        .unwrap_or_else(|_| "{\"ok\":false,\"error\":\"Serialization failed\"}".into())
}

pub fn mobile_api_version() -> u32 {
    1
}

fn encode_c_string(text: String) -> *mut c_char {
    match CString::new(text) {
        Ok(value) => value.into_raw(),
        Err(_) => CString::new("{\"ok\":false,\"error\":\"Invalid response encoding\"}")
            .expect("static error response contains no NUL")
            .into_raw(),
    }
}

/// # Safety
/// `input` must be null or point to a valid NUL-terminated UTF-8 string. The returned pointer is
/// owned by the caller and must be released with `crustyfin_mobile_free_string`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn crustyfin_mobile_call(input: *const c_char) -> *mut c_char {
    if input.is_null() {
        return encode_c_string("{\"ok\":false,\"error\":\"Missing request\"}".into());
    }
    let raw = unsafe { CStr::from_ptr(input) }.to_string_lossy();
    encode_c_string(handle_json_call(&raw))
}

/// # Safety
/// `ptr` must be a pointer previously returned by `crustyfin_mobile_call` and must not be used after this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn crustyfin_mobile_free_string(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    drop(unsafe { CString::from_raw(ptr) });
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_crustyfin_mobile_CoreBridge_call(
    mut env: jni::JNIEnv,
    _obj: jni::objects::JObject,
    input: jni::objects::JString,
) -> jni::sys::jstring {
    let request = env
        .get_string(&input)
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default();
    let response = handle_json_call(&request);
    env.new_string(response)
        .map(|value| value.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_json_returns_error_envelope() {
        let response: Value = serde_json::from_str(&handle_json_call("not json")).unwrap();
        assert_eq!(response["ok"], false);
        assert!(response["error"].as_str().unwrap().len() > 3);
    }

    #[test]
    fn uninitialized_command_returns_error_envelope() {
        let response: Value =
            serde_json::from_str(&handle_json_call(r#"{"command":"home"}"#)).unwrap();
        assert_eq!(response["ok"], false);
    }

    #[test]
    fn token_is_appended_as_query_parameter() {
        let url = append_query_token(
            "http://server:8096/Videos/a/stream?Static=true",
            "secret token",
        );
        assert!(url.contains("ApiKey=secret+token"));
        assert!(url.contains("Static=true"));
    }

    #[test]
    fn hls_url_contains_mobile_transcoding_defaults() {
        set_client_device_id("test-device");
        let url = build_hls_url(
            "http://server:8096",
            "item",
            Some("source"),
            false,
            "play-session",
        );
        assert!(url.starts_with("http://server:8096/Videos/item/master.m3u8?"));
        assert!(url.contains("videoCodec=h264"));
        assert!(url.contains("audioCodec=aac"));
        assert!(!url.contains("startTimeTicks"));
        assert!(url.contains("deviceId=test-device"));
        assert!(url.contains("playSessionId=play-session"));
    }
}

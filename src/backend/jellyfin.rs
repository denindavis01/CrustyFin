#![allow(dead_code)]

use anyhow::Result;
use reqwest::header::{HeaderMap, HeaderValue};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

use super::metadata::{
    EditableItemMetadata, RemoteMetadataSearchQuery, RemoteMetadataSearchResult,
    parse_remote_search_results, rank_and_filter_remote_search_results, remote_search_target,
};
use super::models::{
    ActivityLogEntry, JellyfinPublicUser, LocalImageItem, MediaItem, MusicArtist, MusicGenreItem,
    RemoteImageItem, RemoteImagesResponse, ScheduledTaskInfo, SeasonItem, ServerPlayState,
    ServerSessionInfo, ServerSystemInfo, ServerVirtualFolder, TaskExecutionResult,
    TranscodingInfo,
};
use super::normalizer::{
    build_image_url, normalize_jellyfin_item, normalize_season_item, normalize_server_url,
    resolution_rank,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JellyfinAuthResponse {
    #[serde(rename = "AccessToken")]
    pub access_token: String,
    #[serde(rename = "ServerId")]
    pub server_id: Option<String>,
    #[serde(rename = "User")]
    pub user: JellyfinUser,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JellyfinUser {
    #[serde(rename = "Id")]
    pub id: String,
    #[serde(rename = "Name")]
    pub name: String,
    #[serde(rename = "PrimaryImageTag")]
    pub primary_image_tag: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawJellyfinPublicUser {
    #[serde(rename = "Id")]
    pub id: String,
    #[serde(rename = "Name")]
    pub name: String,
    #[serde(rename = "PrimaryImageTag")]
    pub primary_image_tag: Option<String>,
    #[serde(rename = "HasPassword")]
    pub has_password: Option<bool>,
    #[serde(rename = "ServerId")]
    pub server_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicServerInfo {
    #[serde(rename = "ServerName")]
    pub server_name: String,
    #[serde(rename = "Version")]
    pub version: String,
    #[serde(rename = "Id")]
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JellyfinView {
    #[serde(rename = "Id")]
    pub id: String,
    #[serde(rename = "Name")]
    pub name: String,
    #[serde(rename = "CollectionType")]
    pub collection_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JellyfinViewsResult {
    #[serde(rename = "Items")]
    pub items: Vec<JellyfinView>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JellyfinItemsResult {
    #[serde(rename = "Items")]
    pub items: Vec<JellyfinItem>,
    #[serde(rename = "TotalRecordCount")]
    pub total_record_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JellyfinItem {
    #[serde(rename = "Id")]
    pub id: String,
    #[serde(rename = "Name")]
    pub name: String,
    #[serde(rename = "Type")]
    pub item_type: String,
    #[serde(rename = "SeriesName")]
    pub series_name: Option<String>,
    #[serde(rename = "SeriesId")]
    pub series_id: Option<String>,
    #[serde(rename = "SeasonNumber")]
    pub season_number: Option<i32>,
    #[serde(rename = "IndexNumber")]
    pub episode_number: Option<i32>,
    #[serde(rename = "ParentIndexNumber")]
    pub parent_index_number: Option<i32>,
    #[serde(rename = "ProductionYear")]
    pub year: Option<i32>,
    #[serde(rename = "RunTimeTicks")]
    pub run_time_ticks: Option<i64>,
    #[serde(rename = "Overview")]
    pub overview: Option<String>,
    #[serde(rename = "Genres")]
    pub genres: Option<Vec<String>>,
    #[serde(rename = "UserData")]
    pub user_data: Option<UserData>,
    #[serde(rename = "ImageTags")]
    pub image_tags: Option<serde_json::Value>,
    #[serde(rename = "BackdropImageTags")]
    pub backdrop_image_tags: Option<Vec<String>>,
    #[serde(rename = "Container")]
    pub container: Option<String>,
    #[serde(rename = "AlbumArtist")]
    pub album_artist: Option<String>,
    #[serde(rename = "OriginalTitle")]
    pub original_title: Option<String>,
    #[serde(rename = "ProductionLocations")]
    pub production_locations: Option<Vec<String>>,
    #[serde(rename = "MediaStreams")]
    pub media_streams: Option<serde_json::Value>,
    #[serde(rename = "MediaSources")]
    pub media_sources: Option<serde_json::Value>,
    #[serde(rename = "CommunityRating")]
    pub community_rating: Option<f32>,
    #[serde(rename = "OfficialRating")]
    pub official_rating: Option<String>,
    #[serde(rename = "DateCreated")]
    pub date_created: Option<String>,
    #[serde(rename = "PremiereDate")]
    pub premiere_date: Option<String>,
    #[serde(rename = "ParentBackdropItemId")]
    pub parent_backdrop_item_id: Option<String>,
    #[serde(rename = "ParentBackdropImageTags")]
    pub parent_backdrop_image_tags: Option<Vec<String>>,
    #[serde(rename = "ParentLogoItemId")]
    pub parent_logo_item_id: Option<String>,
    #[serde(rename = "ParentLogoImageTag")]
    pub parent_logo_image_tag: Option<String>,
    #[serde(rename = "ParentThumbItemId")]
    pub parent_thumb_item_id: Option<String>,
    #[serde(rename = "ParentThumbImageTag")]
    pub parent_thumb_image_tag: Option<String>,
    #[serde(rename = "SeriesThumbImageTag")]
    pub series_thumb_image_tag: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserData {
    #[serde(rename = "PlaybackPositionTicks", default)]
    pub playback_position_ticks: i64,
    #[serde(rename = "Played", default)]
    pub played: bool,
    #[serde(rename = "IsFavorite", default)]
    pub is_favorite: bool,
}

pub struct JellyfinService {
    client: reqwest::Client,
}

#[derive(Debug, Clone)]
pub struct ResolvedServerEndpoint {
    pub url: String,
    pub info: PublicServerInfo,
    pub ping_ms: u64,
    pub is_local: bool,
}

impl JellyfinService {
    pub fn new() -> Self {
        Self {
            client: crate::http::build_reqwest_client(Some(Duration::from_secs(20))),
        }
    }

    fn sanitize_header_val(s: &str) -> String {
        s.chars()
            .filter(|&c| !c.is_control() && c != '"' && c != '\r' && c != '\n')
            .collect()
    }

    async fn send_json<T: serde::de::DeserializeOwned>(
        resp: reqwest::Response,
        op: &str,
    ) -> Result<T> {
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            let snippet: String = body.chars().take(180).collect();
            if snippet.trim().is_empty() {
                anyhow::bail!("{} failed (HTTP {})", op, status);
            }
            anyhow::bail!("{} failed (HTTP {}): {}", op, status, snippet);
        }
        Ok(resp.json().await?)
    }

    fn auth_headers(server_url: &str, token: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        let dev_id = Self::sanitize_header_val(&crate::backend::normalizer::client_device_id(server_url));
        let dev_name = Self::sanitize_header_val(crate::backend::normalizer::client_device_name());
        let token_part = token
            .map(Self::sanitize_header_val)
            .filter(|t| !t.is_empty())
            .map(|t| format!(", Token=\"{}\"", t))
            .unwrap_or_default();
        let auth_str = format!(
            "MediaBrowser Client=\"CrustyFin\", Device=\"{}\", DeviceId=\"{}\", Version=\"{}\"{}",
            dev_name,
            dev_id,
            env!("CARGO_PKG_VERSION"),
            token_part
        );
        if let Ok(val) = HeaderValue::from_str(&auth_str) {
            headers.insert("Authorization", val.clone());
            headers.insert("X-Emby-Authorization", val);
        }
        headers
    }

    /// Ping Jellyfin public info with a caller-specified timeout
    pub async fn ping_server_with_timeout(
        &self,
        server_url: &str,
        timeout: Duration,
    ) -> Result<(PublicServerInfo, u64)> {
        let clean = normalize_server_url(server_url);
        if clean.is_empty() {
            anyhow::bail!("Empty server URL");
        }
        let url = format!("{}/System/Info/Public", clean);
        let started = Instant::now();
        let resp = self
            .client
            .get(&url)
            .timeout(timeout)
            .headers(Self::auth_headers(&clean, None))
            .send()
            .await?;
        let ms = started.elapsed().as_millis().max(1) as u64;
        if !resp.status().is_success() {
            anyhow::bail!("Server returned HTTP {}", resp.status());
        }
        let res: PublicServerInfo = resp.json().await?;
        Ok((res, ms))
    }

    /// Resolve the best reachable endpoint for a server: always tries the Local LAN URL
    /// first with a snappy 1.4s timeout, then falls back cleanly to the Remote HTTPS URL.
    pub async fn resolve_best_endpoint(
        &self,
        local_url: Option<&str>,
        remote_url: Option<&str>,
    ) -> Result<ResolvedServerEndpoint> {
        let local = local_url
            .map(normalize_server_url)
            .filter(|u| !u.is_empty());
        let remote = remote_url
            .map(normalize_server_url)
            .filter(|u| !u.is_empty());

        let mut errors = Vec::new();
        if let Some(ref l) = local {
            match self
                .ping_server_with_timeout(l, Duration::from_millis(1400))
                .await
            {
                Ok((info, ping_ms)) => {
                    return Ok(ResolvedServerEndpoint {
                        url: l.clone(),
                        info,
                        ping_ms,
                        is_local: true,
                    });
                }
                Err(e) => errors.push(format!("Local ({}): {}", l, e)),
            }
        }
        if let Some(ref r) = remote {
            let skip_dup = local
                .as_deref()
                .map(|l| crate::backend::normalizer::server_urls_equal(l, r))
                .unwrap_or(false);
            if !skip_dup {
                match self
                    .ping_server_with_timeout(r, Duration::from_secs(8))
                    .await
                {
                    Ok((info, ping_ms)) => {
                        return Ok(ResolvedServerEndpoint {
                            url: r.clone(),
                            info,
                            ping_ms,
                            is_local: crate::backend::normalizer::is_probable_local_url(r),
                        });
                    }
                    Err(e) => errors.push(format!("Remote ({}): {}", r, e)),
                }
            }
        }
        if errors.is_empty() {
            anyhow::bail!("No Local or Remote URL configured for server.");
        }
        anyhow::bail!("Unable to reach server — {}", errors.join(" | "));
    }

    /// Ping Jellyfin public info to verify server is reachable
    pub async fn test_connection(&self, server_url: &str) -> Result<PublicServerInfo> {
        let (res, _) = self
            .ping_server_with_timeout(server_url, Duration::from_secs(10))
            .await?;
        Ok(res)
    }

    /// Ping server and measure round-trip latency in ms
    pub async fn ping_server(&self, server_url: &str) -> Result<(PublicServerInfo, u64)> {
        self.ping_server_with_timeout(server_url, Duration::from_secs(8))
            .await
    }

    /// Best-effort logout to close the server session cleanly on sign-out
    pub async fn logout_session(&self, server_url: &str, token: &str) -> Result<()> {
        let clean = normalize_server_url(server_url);
        let url = format!("{}/Sessions/Logout", clean);
        let _ = self
            .client
            .post(&url)
            .timeout(Duration::from_secs(4))
            .headers(Self::auth_headers(&clean, Some(token)))
            .send()
            .await;
        Ok(())
    }

    /// Revoke/delete a device session from the server
    pub async fn revoke_device_session(
        &self,
        server_url: &str,
        token: &str,
        device_id: &str,
    ) -> Result<()> {
        let clean = normalize_server_url(server_url);
        let url = format!("{}/Devices", clean);
        let resp = self
            .client
            .delete(&url)
            .query(&[("id", device_id)])
            .timeout(Duration::from_secs(8))
            .headers(Self::auth_headers(&clean, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let err_text = resp.text().await.unwrap_or_default();
            anyhow::bail!("Failed to end session (HTTP {}): {}", status, err_text);
        }
        Ok(())
    }

    /// Validate active session token. Returns Ok(None) strictly on 401/403; Err on network error.
    pub async fn validate_session(
        &self,
        server_url: &str,
        token: &str,
    ) -> Result<Option<JellyfinUser>> {
        let clean = normalize_server_url(server_url);
        let url = format!("{}/Users/Me", clean);
        let resp = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(8))
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        if resp.status() == reqwest::StatusCode::UNAUTHORIZED
            || resp.status() == reqwest::StatusCode::FORBIDDEN
        {
            return Ok(None);
        }
        if !resp.status().is_success() {
            anyhow::bail!("Session check HTTP {}", resp.status());
        }
        let user: JellyfinUser = resp.json().await?;
        Ok(Some(user))
    }

    /// Fetch all public users on the Jellyfin server
    pub async fn get_public_users(&self, server_url: &str) -> Result<Vec<JellyfinPublicUser>> {
        let url = format!("{}/Users/Public", server_url.trim_end_matches('/'));
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(server_url, None))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Server returned HTTP {}", resp.status());
        }
        let raw: Vec<RawJellyfinPublicUser> = resp.json().await?;
        Ok(raw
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

    /// Authenticate user by username and password
    pub async fn authenticate(
        &self,
        server_url: &str,
        username: &str,
        password: &str,
    ) -> Result<JellyfinAuthResponse> {
        let url = format!(
            "{}/Users/AuthenticateByName",
            server_url.trim_end_matches('/')
        );
        let body = serde_json::json!({
            "Username": username,
            "Pw": password,
        });

        let resp = self
            .client
            .post(&url)
            .headers(Self::auth_headers(server_url, None))
            .json(&body)
            .send()
            .await?;

        if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
            anyhow::bail!("Invalid username or password.");
        } else if !resp.status().is_success() {
            let status = resp.status();
            let err_text = resp.text().await.unwrap_or_default();
            anyhow::bail!("Jellyfin server error ({}): {}", status, err_text);
        }

        let res: JellyfinAuthResponse = resp.json().await?;
        Ok(res)
    }

    /// Fetch all enabled libraries (Views) for this user
    pub async fn get_user_views(
        &self,
        server_url: &str,
        user_id: &str,
        token: &str,
    ) -> Result<Vec<JellyfinView>> {
        let url = format!(
            "{}/Users/{}/Views",
            server_url.trim_end_matches('/'),
            crate::backend::normalizer::encode_path_segment(user_id)
        );
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        let res: JellyfinViewsResult = Self::send_json(resp, "Fetch user views").await?;
        Ok(res.items)
    }

    /// Fetch Continue Watching items for the user
    pub async fn get_resume_items(
        &self,
        server_url: &str,
        user_id: &str,
        token: &str,
    ) -> Result<Vec<JellyfinItem>> {
        let url = format!(
            "{}/Users/{}/Items/Resume?Limit=12&MediaTypes=Video&Fields=Overview,Genres,PrimaryImageAspectRatio,MediaStreams,MediaSources,ProductionLocations,OriginalTitle,CommunityRating,OfficialRating,ParentThumbItemId,ParentThumbImageTag,SeriesThumbImageTag,BackdropImageTags,ParentBackdropItemId,ParentBackdropImageTags,ParentLogoItemId,ParentLogoImageTag,ImageTags",
            server_url.trim_end_matches('/'),
            crate::backend::normalizer::encode_path_segment(user_id)
        );
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        let res: JellyfinItemsResult = Self::send_json(resp, "Fetch resume items").await?;
        Ok(res.items)
    }

    /// Fetch NextUp episodes for in-progress series
    pub async fn get_next_up(
        &self,
        server_url: &str,
        user_id: &str,
        token: &str,
    ) -> Result<Vec<JellyfinItem>> {
        let url = format!(
            "{}/Shows/NextUp?userId={}&Limit=12&Fields=Overview,Genres,PrimaryImageAspectRatio,MediaStreams,MediaSources,ProductionLocations,OriginalTitle,CommunityRating,OfficialRating,ParentThumbItemId,ParentThumbImageTag,SeriesThumbImageTag,BackdropImageTags,ParentBackdropItemId,ParentBackdropImageTags,ParentLogoItemId,ParentLogoImageTag,ImageTags",
            server_url.trim_end_matches('/'),
            urlencoding::encode(user_id)
        );
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        let res: JellyfinItemsResult = Self::send_json(resp, "Fetch Next Up").await?;
        Ok(res.items)
    }

    /// Fetch items for a specific library view with proper item type recognition
    pub async fn get_library_items(
        &self,
        server_url: &str,
        user_id: &str,
        token: &str,
        parent_id: Option<&str>,
        collection_type: Option<&str>,
        limit: Option<u32>,
    ) -> Result<Vec<JellyfinItem>> {
        let clean_url = server_url.trim_end_matches('/');

        let mut query_params = vec![
            ("Recursive", "true".to_string()),
            ("Limit", limit.unwrap_or(500).to_string()),
            ("Fields", "Overview,Genres,MediaStreams,MediaSources,ProductionLocations,OriginalTitle,CommunityRating,OfficialRating,PrimaryImageAspectRatio,UserData,AlbumArtist,DateCreated,BackdropImageTags,ParentBackdropItemId,ParentBackdropImageTags,ParentLogoItemId,ParentLogoImageTag,ParentThumbItemId,ParentThumbImageTag,SeriesThumbImageTag,ImageTags".to_string()),
        ];

        if let Some(pid) = parent_id {
            let stripped = pid.replace('-', "");
            if stripped.len() == 32 && stripped.chars().all(|c| c.is_ascii_hexdigit()) {
                query_params.push(("ParentId", stripped));
            }
        }

        // Apply strict type classification depending on collection type
        match collection_type {
            Some("recently_added") => {
                query_params.push(("IncludeItemTypes", "Movie,Series".to_string()));
                query_params.push(("SortBy", "DateCreated".to_string()));
                query_params.push(("SortOrder", "Descending".to_string()));
            }
            Some("recently_added_movies") => {
                query_params.push(("IncludeItemTypes", "Movie".to_string()));
                query_params.push(("SortBy", "DateCreated".to_string()));
                query_params.push(("SortOrder", "Descending".to_string()));
            }
            Some("recently_added_shows") => {
                query_params.push(("IncludeItemTypes", "Series".to_string()));
                query_params.push(("SortBy", "DateCreated".to_string()));
                query_params.push(("SortOrder", "Descending".to_string()));
            }
            Some("tvshows") => {
                query_params.push(("IncludeItemTypes", "Series".to_string()));
                query_params.push(("SortBy", "SortName".to_string()));
                query_params.push(("SortOrder", "Ascending".to_string()));
            }
            Some("movies") => {
                query_params.push(("IncludeItemTypes", "Movie".to_string()));
                query_params.push(("SortBy", "SortName".to_string()));
                query_params.push(("SortOrder", "Ascending".to_string()));
            }
            Some("music") => {
                query_params.push(("IncludeItemTypes", "MusicAlbum".to_string()));
                query_params.push(("SortBy", "SortName".to_string()));
                query_params.push(("SortOrder", "Ascending".to_string()));
            }
            Some("music_songs") | Some("songs") => {
                query_params.push(("IncludeItemTypes", "Audio".to_string()));
                query_params.push(("SortBy", "SortName".to_string()));
                query_params.push(("SortOrder", "Ascending".to_string()));
            }
            Some("music_artists") | Some("artists") => {
                query_params.push(("IncludeItemTypes", "MusicArtist".to_string()));
                query_params.push(("SortBy", "SortName".to_string()));
                query_params.push(("SortOrder", "Ascending".to_string()));
            }
            Some("collections") => {
                query_params.push(("IncludeItemTypes", "BoxSet".to_string()));
                query_params.push(("SortBy", "SortName".to_string()));
                query_params.push(("SortOrder", "Ascending".to_string()));
            }
            Some("youtube") => {
                query_params.push(("IncludeItemTypes", "Movie,Video".to_string()));
                query_params.push(("SortBy", "SortName".to_string()));
                query_params.push(("SortOrder", "Ascending".to_string()));
            }
            Some("playlists") => {
                query_params.push(("IncludeItemTypes", "Playlist".to_string()));
                query_params.push(("SortBy", "SortName".to_string()));
                query_params.push(("SortOrder", "Ascending".to_string()));
            }
            _ => {
                // Discover / All
                query_params.push(("IncludeItemTypes", "Movie,Series".to_string()));
                query_params.push(("SortBy", "DateCreated,SortName".to_string()));
                query_params.push(("SortOrder", "Descending".to_string()));
            }
        }

        let url = format!(
            "{}/Users/{}/Items",
            clean_url,
            crate::backend::normalizer::encode_path_segment(user_id)
        );
        let resp = self
            .client
            .get(&url)
            .query(&query_params)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        let res: JellyfinItemsResult = Self::send_json(resp, "Fetch library items").await?;

        Ok(res.items)
    }

    /// Fetch episodes for a given series
    pub async fn get_series_episodes(
        &self,
        server_url: &str,
        series_id: &str,
        user_id: &str,
        token: &str,
    ) -> Result<Vec<JellyfinItem>> {
        let url = format!(
            "{}/Shows/{}/Episodes?userId={}&Fields=Overview,Genres,MediaStreams,MediaSources,ProductionLocations,OriginalTitle,CommunityRating,OfficialRating,PrimaryImageAspectRatio,UserData,DateCreated,PremiereDate,BackdropImageTags,ParentBackdropItemId,ParentBackdropImageTags,ParentLogoItemId,ParentLogoImageTag,ParentThumbItemId,ParentThumbImageTag,SeriesThumbImageTag,ImageTags",
            server_url.trim_end_matches('/'),
            crate::backend::normalizer::encode_path_segment(series_id),
            urlencoding::encode(user_id)
        );
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        let res: JellyfinItemsResult = Self::send_json(resp, "Fetch series episodes").await?;
        Ok(res.items)
    }

    /// Fetch preview episodes for a given series (JSON Value) to discover stream resolution, audio codec, etc.
    pub async fn get_series_episodes_preview(
        &self,
        server_url: &str,
        series_id: &str,
        user_id: &str,
        token: &str,
        limit: Option<u32>,
    ) -> Result<Vec<serde_json::Value>> {
        let lim = limit.unwrap_or(10);
        let url = format!(
            "{}/Shows/{}/Episodes?userId={}&Limit={}&Fields=Overview,Genres,MediaStreams,MediaSources,ProductionLocations,OriginalTitle,CommunityRating,OfficialRating,PrimaryImageAspectRatio,UserData,BackdropImageTags,ParentBackdropItemId,ParentBackdropImageTags,ParentLogoItemId,ParentLogoImageTag,ParentThumbItemId,ParentThumbImageTag,SeriesThumbImageTag,ImageTags",
            server_url.trim_end_matches('/'),
            crate::backend::normalizer::encode_path_segment(series_id),
            urlencoding::encode(user_id),
            lim
        );
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        let res: serde_json::Value = Self::send_json(resp, "Fetch series episodes preview").await?;
        let items = res["Items"].as_array().cloned().unwrap_or_default();
        Ok(items)
    }

    /// Mark an item (movie, series, season, episode) as played
    pub async fn mark_played(
        &self,
        server_url: &str,
        user_id: &str,
        item_id: &str,
        token: &str,
    ) -> Result<()> {
        let url = format!(
            "{}/Users/{}/PlayedItems/{}",
            server_url.trim_end_matches('/'),
            user_id,
            item_id
        );
        let resp = self
            .client
            .post(&url)
            .timeout(Duration::from_secs(60))
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to mark item played: HTTP {}", resp.status());
        }
        Ok(())
    }

    /// Mark an item (movie, series, season, episode) as unplayed
    pub async fn mark_unplayed(
        &self,
        server_url: &str,
        user_id: &str,
        item_id: &str,
        token: &str,
    ) -> Result<()> {
        let url = format!(
            "{}/Users/{}/PlayedItems/{}",
            server_url.trim_end_matches('/'),
            user_id,
            item_id
        );
        let resp = self
            .client
            .delete(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to mark item unplayed: HTTP {}", resp.status());
        }
        Ok(())
    }

    /// Fetch full item details including MediaStreams, People, MediaSources
    pub async fn get_item_details(
        &self,
        server_url: &str,
        user_id: &str,
        item_id: &str,
        token: &str,
    ) -> Result<serde_json::Value> {
        let url = format!(
            "{}/Users/{}/Items/{}?Fields=Overview,Genres,MediaStreams,MediaSources,ProductionLocations,OriginalTitle,CommunityRating,OfficialRating,PrimaryImageAspectRatio,UserData,AlbumArtist,DateCreated,PremiereDate,People,Studios,Taglines,Chapters,BackdropImageTags,ParentBackdropItemId,ParentBackdropImageTags,ParentLogoItemId,ParentLogoImageTag,ParentThumbItemId,ParentThumbImageTag,SeriesThumbImageTag,ImageTags",
            server_url.trim_end_matches('/'),
            user_id,
            item_id
        );
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to fetch item details: HTTP {}", resp.status());
        }
        let data: serde_json::Value = resp.json().await?;
        Ok(data)
    }

    /// Fetch seasons for a show
    pub async fn get_show_seasons(
        &self,
        server_url: &str,
        user_id: &str,
        series_id: &str,
        token: &str,
    ) -> Result<Vec<serde_json::Value>> {
        let url = format!(
            "{}/Shows/{}/Seasons?userId={}&Fields=Overview,PrimaryImageAspectRatio,UserData,BackdropImageTags,ParentBackdropItemId,ParentBackdropImageTags,ImageTags",
            server_url.trim_end_matches('/'),
            series_id,
            user_id
        );
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to fetch show seasons: HTTP {}", resp.status());
        }
        let data: serde_json::Value = resp.json().await?;
        let items = data["Items"].as_array().cloned().unwrap_or_default();
        Ok(items)
    }

    /// Fetch episodes for a specific season
    pub async fn get_season_episodes(
        &self,
        server_url: &str,
        user_id: &str,
        series_id: &str,
        season_id: &str,
        token: &str,
    ) -> Result<Vec<serde_json::Value>> {
        let url = format!(
            "{}/Shows/{}/Episodes?seasonId={}&userId={}&Fields=Overview,Genres,MediaStreams,MediaSources,ProductionLocations,OriginalTitle,CommunityRating,OfficialRating,PrimaryImageAspectRatio,UserData,DateCreated,PremiereDate,BackdropImageTags,ParentBackdropItemId,ParentBackdropImageTags,ParentLogoItemId,ParentLogoImageTag,ParentThumbItemId,ParentThumbImageTag,SeriesThumbImageTag,ImageTags",
            server_url.trim_end_matches('/'),
            series_id,
            season_id,
            user_id
        );
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to fetch season episodes: HTTP {}", resp.status());
        }
        let data: serde_json::Value = resp.json().await?;
        let items = data["Items"].as_array().cloned().unwrap_or_default();
        Ok(items)
    }

    /// Fetch music artists or album artists
    pub async fn get_music_artists(
        &self,
        server_url: &str,
        user_id: &str,
        parent_id: Option<&str>,
        is_album_artist: bool,
        token: &str,
    ) -> Result<Vec<serde_json::Value>> {
        let endpoint = if is_album_artist { "Artists/AlbumArtists" } else { "Artists" };
        let mut query = vec![
            ("userId", user_id.to_string()),
            ("Recursive", "true".to_string()),
            ("Fields", "PrimaryImageAspectRatio,Genres,Overview".to_string()),
            ("SortBy", "SortName".to_string()),
            ("SortOrder", "Ascending".to_string()),
        ];
        if let Some(pid) = parent_id {
            if !pid.is_empty() {
                query.push(("ParentId", pid.to_string()));
            }
        }
        let url = format!("{}/{}", server_url.trim_end_matches('/'), endpoint);
        let resp = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(45))
            .query(&query)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to fetch music artists: HTTP {}", resp.status());
        }
        let data: serde_json::Value = resp.json().await?;
        let items = data["Items"].as_array().cloned().unwrap_or_default();
        Ok(items)
    }

    /// Toggle favorite status
    pub async fn set_favorite(
        &self,
        server_url: &str,
        user_id: &str,
        item_id: &str,
        is_favorite: bool,
        token: &str,
    ) -> Result<()> {
        let url = format!(
            "{}/Users/{}/FavoriteItems/{}",
            server_url.trim_end_matches('/'),
            user_id,
            item_id
        );
        let resp = if is_favorite {
            self.client
                .post(&url)
                .headers(Self::auth_headers(server_url, Some(token)))
                .send()
                .await?
        } else {
            self.client
                .delete(&url)
                .headers(Self::auth_headers(server_url, Some(token)))
                .send()
                .await?
        };
        if !resp.status().is_success() {
            anyhow::bail!("Failed to toggle favorite: HTTP {}", resp.status());
        }
        Ok(())
    }

    /// Fetch local images for an item
    pub async fn get_item_images(
        &self,
        server_url: &str,
        item_id: &str,
        token: &str,
    ) -> Result<Vec<serde_json::Value>> {
        let url = format!("{}/Items/{}/Images", server_url.trim_end_matches('/'), item_id);
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to fetch item images: HTTP {}", resp.status());
        }
        let data: Vec<serde_json::Value> = resp.json().await?;
        Ok(data)
    }

    /// Fetch remote images (TheMovieDb / Fanart)
    pub async fn get_remote_images(
        &self,
        server_url: &str,
        item_id: &str,
        image_type: Option<&str>,
        include_all_languages: bool,
        provider_name: Option<&str>,
        token: &str,
    ) -> Result<RemoteImagesResponse> {
        let mut query = vec![
            (
                "includeAllLanguages",
                if include_all_languages { "true" } else { "false" }.to_string(),
            ),
            ("limit", "40".to_string()),
        ];
        if let Some(t) = image_type {
            query.push(("type", t.to_string()));
        }
        if let Some(p) = provider_name {
            if !p.is_empty() && p != "all" {
                query.push(("providerName", p.to_string()));
            }
        }
        let url = format!("{}/Items/{}/RemoteImages", server_url.trim_end_matches('/'), item_id);
        let resp = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(45))
            .query(&query)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to fetch remote images: HTTP {}", resp.status());
        }
        let data: serde_json::Value = resp.json().await?;
        let images = data["Images"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|img| RemoteImageItem {
                        provider_name: img["ProviderName"].as_str().map(|s| s.to_string()),
                        url: img["Url"].as_str().unwrap_or_default().to_string(),
                        height: img["Height"].as_i64().map(|v| v as i32),
                        width: img["Width"].as_i64().map(|v| v as i32),
                        community_rating: img["CommunityRating"].as_f64().map(|v| v as f32),
                        vote_count: img["VoteCount"].as_i64().map(|v| v as i32),
                        language: img["Language"].as_str().map(|s| s.to_string()),
                        image_type: img["Type"].as_str().unwrap_or("Primary").to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let total_record_count = data["TotalRecordCount"].as_i64().unwrap_or(0);
        let providers = data["Providers"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();

        Ok(RemoteImagesResponse {
            images,
            total_record_count,
            providers,
        })
    }

    /// Download and set remote image
    pub async fn download_remote_image(
        &self,
        server_url: &str,
        item_id: &str,
        image_type: &str,
        image_url: &str,
        provider_name: Option<&str>,
        token: &str,
    ) -> Result<()> {
        let url = format!("{}/Items/{}/RemoteImages/Download", server_url.trim_end_matches('/'), item_id);
        let mut query = vec![("Type", image_type), ("ImageUrl", image_url)];
        if let Some(p) = provider_name {
            if !p.is_empty() {
                query.push(("ProviderName", p));
            }
        }
        let resp = self
            .client
            .post(&url)
            .timeout(Duration::from_secs(60))
            .query(&query)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to download remote image: HTTP {}", resp.status());
        }
        Ok(())
    }

    /// Delete an image from an item
    pub async fn delete_item_image(
        &self,
        server_url: &str,
        item_id: &str,
        image_type: &str,
        index: Option<i32>,
        token: &str,
    ) -> Result<()> {
        let mut url = format!("{}/Items/{}/Images/{}", server_url.trim_end_matches('/'), item_id, image_type);
        if let Some(idx) = index {
            url = format!("{}/{}", url, idx);
        }
        let resp = self
            .client
            .delete(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to delete image: HTTP {}", resp.status());
        }
        Ok(())
    }

    /// Report playback started
    pub async fn report_playback_start(
        &self,
        server_url: &str,
        item_id: &str,
        token: &str,
    ) -> Result<()> {
        let url = format!("{}/Sessions/Playing", server_url.trim_end_matches('/'));
        let body = serde_json::json!({
            "ItemId": item_id,
            "CanSeek": true,
            "PlayMethod": "DirectPlay"
        });
        let _ = self
            .client
            .post(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .json(&body)
            .send()
            .await;
        Ok(())
    }

    /// Report playback progress
    pub async fn report_playback_progress(
        &self,
        server_url: &str,
        item_id: &str,
        position_ticks: i64,
        is_paused: bool,
        token: &str,
    ) -> Result<()> {
        let url = format!("{}/Sessions/Playing/Progress", server_url.trim_end_matches('/'));
        let body = serde_json::json!({
            "ItemId": item_id,
            "PositionTicks": position_ticks,
            "IsPaused": is_paused,
            "EventName": "timeupdate"
        });
        let _ = self
            .client
            .post(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .json(&body)
            .send()
            .await;
        Ok(())
    }

    /// Report playback stopped
    pub async fn report_playback_stopped(
        &self,
        server_url: &str,
        item_id: &str,
        position_ticks: i64,
        token: &str,
    ) -> Result<()> {
        let url = format!("{}/Sessions/Playing/Stopped", server_url.trim_end_matches('/'));
        let body = serde_json::json!({
            "ItemId": item_id,
            "PositionTicks": position_ticks
        });
        let _ = self
            .client
            .post(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .json(&body)
            .send()
            .await;
        Ok(())
    }

    /// Fetch connected sessions on the server (including idle connected clients whose tokens remain active)
    pub async fn get_server_sessions(
        &self,
        server_url: &str,
        token: &str,
    ) -> Result<Vec<serde_json::Value>> {
        let clean = normalize_server_url(server_url);
        let url = format!("{}/Sessions", clean);
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(&clean, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to fetch server sessions: HTTP {}", resp.status());
        }
        let data: Vec<serde_json::Value> = resp.json().await?;
        Ok(data)
    }

    /// Fetch scheduled tasks
    pub async fn get_scheduled_tasks(
        &self,
        server_url: &str,
        token: &str,
    ) -> Result<Vec<serde_json::Value>> {
        let url = format!("{}/ScheduledTasks", server_url.trim_end_matches('/'));
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to fetch scheduled tasks: HTTP {}", resp.status());
        }
        let data: Vec<serde_json::Value> = resp.json().await?;
        Ok(data)
    }

    /// Start a scheduled task
    pub async fn start_scheduled_task(
        &self,
        server_url: &str,
        task_id: &str,
        token: &str,
    ) -> Result<()> {
        let url = format!("{}/ScheduledTasks/Running/{}", server_url.trim_end_matches('/'), task_id);
        let resp = self
            .client
            .post(&url)
            .timeout(Duration::from_secs(60))
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to start scheduled task: HTTP {}", resp.status());
        }
        Ok(())
    }

    /// Stop a scheduled task
    pub async fn stop_scheduled_task(
        &self,
        server_url: &str,
        task_id: &str,
        token: &str,
    ) -> Result<()> {
        let url = format!("{}/ScheduledTasks/Running/{}", server_url.trim_end_matches('/'), task_id);
        let resp = self
            .client
            .delete(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to stop scheduled task: HTTP {}", resp.status());
        }
        Ok(())
    }

    /// Fetch activity logs
    pub async fn get_activity_logs(
        &self,
        server_url: &str,
        limit: u32,
        token: &str,
    ) -> Result<Vec<serde_json::Value>> {
        let url = format!("{}/System/ActivityLog/Entries", server_url.trim_end_matches('/'));
        let resp = self
            .client
            .get(&url)
            .query(&[("Limit", limit.to_string())])
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to fetch activity logs: HTTP {}", resp.status());
        }
        let data: serde_json::Value = resp.json().await?;
        let items = data["Items"].as_array().cloned().unwrap_or_default();
        Ok(items)
    }

    /// Fetch server system information
    pub async fn get_system_info(
        &self,
        server_url: &str,
        token: &str,
    ) -> Result<serde_json::Value> {
        let url = format!("{}/System/Info", server_url.trim_end_matches('/'));
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to fetch system info: HTTP {}", resp.status());
        }
        let data: serde_json::Value = resp.json().await?;
        Ok(data)
    }

    /// Fetch virtual folders
    pub async fn get_virtual_folders(
        &self,
        server_url: &str,
        token: &str,
    ) -> Result<Vec<serde_json::Value>> {
        let url = format!("{}/Library/VirtualFolders", server_url.trim_end_matches('/'));
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to fetch virtual folders: HTTP {}", resp.status());
        }
        let data: Vec<serde_json::Value> = resp.json().await?;
        Ok(data)
    }

    /// Trigger metadata refresh (searches/replaces metadata & pulls missing images cleanly).
    pub async fn refresh_metadata(
        &self,
        server_url: &str,
        item_id: &str,
        token: &str,
    ) -> Result<()> {
        self.send_refresh_metadata_request(
            server_url,
            item_id,
            "FullRefresh",
            "FullRefresh",
            true,
            false,
            token,
        )
        .await
    }

    /// Trigger library refresh scan
    pub async fn refresh_library(
        &self,
        server_url: &str,
        token: &str,
    ) -> Result<()> {
        let url = format!("{}/Library/Refresh", server_url.trim_end_matches('/'));
        let resp = self
            .client
            .post(&url)
            .timeout(Duration::from_secs(60))
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to refresh library: HTTP {}", resp.status());
        }
        Ok(())
    }

    const RICH_FIELDS: &'static str = "Overview,Genres,MediaStreams,MediaSources,ProductionLocations,OriginalTitle,CommunityRating,OfficialRating,PrimaryImageAspectRatio,UserData,Album,AlbumId,Artists,AlbumArtist,ChildCount,DateCreated,BackdropImageTags,ParentBackdropItemId,ParentBackdropImageTags,ParentLogoItemId,ParentLogoImageTag,ParentThumbItemId,ParentThumbImageTag,SeriesThumbImageTag,ImageTags";

    /// Normalized Continue Watching / Resume items
    pub async fn fetch_continue_watching(
        &self,
        server_url: &str,
        user_id: &str,
        token: &str,
    ) -> Result<Vec<MediaItem>> {
        let clean = normalize_server_url(server_url);
        let url = format!(
            "{}/Users/{}/Items/Resume?Limit=16&MediaTypes=Video&Fields={}",
            clean,
            crate::backend::normalizer::encode_path_segment(user_id),
            Self::RICH_FIELDS
        );
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        let res: serde_json::Value = Self::send_json(resp, "Fetch resume media").await?;
        let items = res["Items"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|v| normalize_jellyfin_item(v, &clean, Some(token)))
                    .collect()
            })
            .unwrap_or_default();
        Ok(items)
    }

    /// Normalized Next Up episodes
    pub async fn fetch_next_up(
        &self,
        server_url: &str,
        user_id: &str,
        token: &str,
    ) -> Result<Vec<MediaItem>> {
        let clean = normalize_server_url(server_url);
        let url = format!(
            "{}/Shows/NextUp?userId={}&Limit=16&Fields={}",
            clean,
            urlencoding::encode(user_id),
            Self::RICH_FIELDS
        );
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        let res: serde_json::Value = Self::send_json(resp, "Fetch next up media").await?;
        let items = res["Items"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|v| normalize_jellyfin_item(v, &clean, Some(token)))
                    .collect()
            })
            .unwrap_or_default();
        Ok(items)
    }

    /// Normalized library items (full JSON normalization so ratings/codecs/metadata aren't stripped)
    pub async fn fetch_library_media(
        &self,
        server_url: &str,
        user_id: &str,
        token: &str,
        parent_id: Option<&str>,
        collection_type: Option<&str>,
        limit: Option<u32>,
    ) -> Result<Vec<MediaItem>> {
        let clean = normalize_server_url(server_url);
        let mut query_params = vec![
            ("Recursive", "true".to_string()),
            ("Limit", limit.unwrap_or(500).to_string()),
            ("Fields", Self::RICH_FIELDS.to_string()),
        ];

        if let Some(pid) = parent_id {
            let stripped = pid.replace('-', "");
            if stripped.len() == 32 && stripped.chars().all(|c| c.is_ascii_hexdigit()) {
                query_params.push(("ParentId", stripped));
            }
        }

        match collection_type {
            Some("recently_added") => {
                query_params.push(("IncludeItemTypes", "Movie,Series".to_string()));
                query_params.push(("SortBy", "DateCreated".to_string()));
                query_params.push(("SortOrder", "Descending".to_string()));
            }
            Some("recently_added_movies") => {
                query_params.push(("IncludeItemTypes", "Movie".to_string()));
                query_params.push(("SortBy", "DateCreated".to_string()));
                query_params.push(("SortOrder", "Descending".to_string()));
            }
            Some("recently_added_shows") => {
                query_params.push(("IncludeItemTypes", "Series".to_string()));
                query_params.push(("SortBy", "DateCreated".to_string()));
                query_params.push(("SortOrder", "Descending".to_string()));
            }
            Some("tvshows") => {
                query_params.push(("IncludeItemTypes", "Series".to_string()));
                query_params.push(("SortBy", "SortName".to_string()));
                query_params.push(("SortOrder", "Ascending".to_string()));
            }
            Some("movies") => {
                query_params.push(("IncludeItemTypes", "Movie".to_string()));
                query_params.push(("SortBy", "SortName".to_string()));
                query_params.push(("SortOrder", "Ascending".to_string()));
            }
            Some("music") | Some("music_albums") => {
                query_params.push(("IncludeItemTypes", "MusicAlbum".to_string()));
                query_params.push(("SortBy", "SortName".to_string()));
                query_params.push(("SortOrder", "Ascending".to_string()));
            }
            Some("music_songs") | Some("songs") => {
                query_params.push(("IncludeItemTypes", "Audio".to_string()));
                query_params.push(("SortBy", "SortName".to_string()));
                query_params.push(("SortOrder", "Ascending".to_string()));
            }
            Some("collections") => {
                query_params.push(("IncludeItemTypes", "BoxSet".to_string()));
                query_params.push(("SortBy", "SortName".to_string()));
                query_params.push(("SortOrder", "Ascending".to_string()));
            }
            Some("youtube") => {
                query_params.push(("IncludeItemTypes", "Movie,Video".to_string()));
                query_params.push(("SortBy", "SortName".to_string()));
                query_params.push(("SortOrder", "Ascending".to_string()));
            }
            Some("playlists") => {
                query_params.push(("IncludeItemTypes", "Playlist".to_string()));
                query_params.push(("SortBy", "SortName".to_string()));
                query_params.push(("SortOrder", "Ascending".to_string()));
            }
            _ => {
                query_params.push(("IncludeItemTypes", "Movie,Series".to_string()));
                query_params.push(("SortBy", "DateCreated,SortName".to_string()));
                query_params.push(("SortOrder", "Descending".to_string()));
            }
        }

        let url = format!(
            "{}/Users/{}/Items",
            clean,
            crate::backend::normalizer::encode_path_segment(user_id)
        );
        let resp = self
            .client
            .get(&url)
            .query(&query_params)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        let res: serde_json::Value = Self::send_json(resp, "Fetch library media").await?;

        let items = res["Items"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|v| normalize_jellyfin_item(v, &clean, Some(token)))
                    .collect()
            })
            .unwrap_or_default();
        Ok(items)
    }

    /// Fetch latest items in a library
    pub async fn fetch_latest_media(
        &self,
        server_url: &str,
        user_id: &str,
        token: &str,
        parent_id: Option<&str>,
        limit: u32,
    ) -> Result<Vec<MediaItem>> {
        let clean = normalize_server_url(server_url);
        let mut query = vec![
            ("Limit", limit.to_string()),
            ("Fields", Self::RICH_FIELDS.to_string()),
        ];
        if let Some(pid) = parent_id {
            if !pid.is_empty() {
                query.push(("ParentId", pid.to_string()));
            }
        }
        let url = format!("{}/Users/{}/Items/Latest", clean, user_id);
        let resp = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(45))
            .query(&query)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Latest items HTTP {}", resp.status());
        }
        let arr: Vec<serde_json::Value> = resp.json().await?;
        Ok(arr
            .iter()
            .map(|v| normalize_jellyfin_item(v, &clean, Some(token)))
            .collect())
    }

    /// Fetch items belonging to a parent (e.g. album songs, playlist tracks, boxset items, artist albums)
    pub async fn fetch_child_items(
        &self,
        server_url: &str,
        user_id: &str,
        token: &str,
        parent_id: Option<&str>,
        artist_ids: Option<&str>,
        genres: Option<&str>,
        include_item_types: Option<&str>,
        limit: u32,
    ) -> Result<Vec<MediaItem>> {
        let clean = normalize_server_url(server_url);
        let mut query = vec![
            ("Recursive", "true".to_string()),
            ("Limit", limit.to_string()),
            ("Fields", Self::RICH_FIELDS.to_string()),
            ("SortBy", "ParentIndexNumber,IndexNumber,SortName".to_string()),
            ("SortOrder", "Ascending".to_string()),
        ];
        if let Some(pid) = parent_id {
            if !pid.is_empty() {
                query.push(("ParentId", pid.to_string()));
            }
        }
        if let Some(aid) = artist_ids {
            if !aid.is_empty() {
                query.push(("ArtistIds", aid.to_string()));
            }
        }
        if let Some(g) = genres {
            if !g.is_empty() {
                query.push(("Genres", g.to_string()));
            }
        }
        if let Some(t) = include_item_types {
            if !t.is_empty() {
                query.push(("IncludeItemTypes", t.to_string()));
            }
        }
        let url = format!(
            "{}/Users/{}/Items",
            clean,
            crate::backend::normalizer::encode_path_segment(user_id)
        );
        let resp = self
            .client
            .get(&url)
            .query(&query)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        let res: serde_json::Value = Self::send_json(resp, "Fetch child items").await?;
        let items = res["Items"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|v| normalize_jellyfin_item(v, &clean, Some(token)))
                    .collect()
            })
            .unwrap_or_default();
        Ok(items)
    }

    /// Fetch normalized music artists / album artists
    pub async fn fetch_music_artists_typed(
        &self,
        server_url: &str,
        user_id: &str,
        parent_id: Option<&str>,
        is_album_artist: bool,
        token: &str,
    ) -> Result<Vec<MusicArtist>> {
        let clean = normalize_server_url(server_url);
        let raw = self
            .get_music_artists(&clean, user_id, parent_id, is_album_artist, token)
            .await?;
        let artists = raw
            .into_iter()
            .map(|v| {
                let id = v["Id"].as_str().unwrap_or_default().to_string();
                let name = v["Name"].as_str().unwrap_or("Unknown Artist").to_string();
                let tag = v["ImageTags"]["Primary"].as_str().map(|s| s.to_string());
                let poster_url = Some(build_image_url(
                    &clean,
                    &id,
                    "Primary",
                    tag.as_deref(),
                    Some(600),
                    Some(90),
                    Some(token),
                ));
                let btag = v["BackdropImageTags"]
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|x| x.as_str());
                let backdrop_url = Some(build_image_url(
                    &clean,
                    &id,
                    "Backdrop/0",
                    btag,
                    Some(1280),
                    Some(85),
                    Some(token),
                ));
                let genres = v["Genres"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                MusicArtist {
                    id,
                    name,
                    overview: v["Overview"].as_str().map(|s| s.to_string()),
                    genres,
                    primary_image_tag: tag,
                    backdrop_image_tags: None,
                    poster_url,
                    backdrop_url,
                    albums_count: v["AlbumCount"].as_u64().map(|n| n as u32),
                }
            })
            .collect();
        Ok(artists)
    }

    /// Fetch music genres
    pub async fn fetch_music_genres(
        &self,
        server_url: &str,
        user_id: &str,
        parent_id: Option<&str>,
        token: &str,
    ) -> Result<Vec<MusicGenreItem>> {
        let clean = normalize_server_url(server_url);
        let mut query = vec![("userId", user_id.to_string()), ("Recursive", "true".to_string())];
        if let Some(pid) = parent_id {
            if !pid.is_empty() {
                query.push(("ParentId", pid.to_string()));
            }
        }
        let url = format!("{}/MusicGenres", clean);
        let resp = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(45))
            .query(&query)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Music genres HTTP {}", resp.status());
        }
        let data: serde_json::Value = resp.json().await?;
        let items = data["Items"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|g| MusicGenreItem {
                        id: g["Id"].as_str().unwrap_or_default().to_string(),
                        name: g["Name"].as_str().unwrap_or("Genre").to_string(),
                        album_count: g["AlbumCount"].as_i64().map(|n| n as i32),
                        song_count: g["SongCount"].as_i64().map(|n| n as i32),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(items)
    }

    /// Fetch full typed item details including series episode preview resolution/codec aggregation
    pub async fn fetch_typed_item_details(
        &self,
        server_url: &str,
        user_id: &str,
        item_id: &str,
        token: &str,
    ) -> Result<MediaItem> {
        let clean = normalize_server_url(server_url);
        let raw = self.get_item_details(&clean, user_id, item_id, token).await?;
        let mut details = normalize_jellyfin_item(&raw, &clean, Some(token));

        let is_series = details
            .media_type
            .as_deref()
            .map(|t| t.eq_ignore_ascii_case("Series"))
            .unwrap_or(false);
        if is_series {
            if let Ok(eps) = self
                .get_series_episodes_preview(&clean, item_id, user_id, token, Some(10))
                .await
            {
                let mut best_res = String::new();
                let mut best_rank = -1;
                let mut picked_audio = None;
                let mut run_sum: i64 = 0;
                let mut run_count: i64 = 0;

                for ep_raw in &eps {
                    let ep = normalize_jellyfin_item(ep_raw, &clean, Some(token));
                    let r = resolution_rank(&ep.resolution);
                    if r > best_rank {
                        best_rank = r;
                        best_res = ep.resolution.clone();
                    }
                    if picked_audio.is_none()
                        && !ep.audio_codec.is_empty()
                        && ep.audio_codec != "AAC Stereo"
                    {
                        picked_audio = Some(ep.audio_codec.clone());
                    }
                    if let Some(secs) = ep.total_duration_seconds {
                        if secs > 0 {
                            run_sum += secs;
                            run_count += 1;
                        }
                    }
                }
                if !best_res.is_empty() {
                    details.resolution = best_res;
                }
                if let Some(aud) = picked_audio {
                    details.audio_codec = aud;
                }
                if run_count > 0 && details.total_duration_seconds.unwrap_or(0) == 0 {
                    let avg_secs = run_sum / run_count;
                    details.total_duration_seconds = Some(avg_secs);
                    details.duration_minutes = avg_secs / 60;
                }
            }
        }
        Ok(details)
    }

    pub async fn fetch_typed_show_seasons(
        &self,
        server_url: &str,
        user_id: &str,
        series_id: &str,
        token: &str,
    ) -> Result<Vec<SeasonItem>> {
        let clean = normalize_server_url(server_url);
        let raw = self
            .get_show_seasons(&clean, user_id, series_id, token)
            .await?;
        Ok(raw
            .iter()
            .map(|s| normalize_season_item(s, &clean, Some(token)))
            .collect())
    }

    pub async fn fetch_typed_season_episodes(
        &self,
        server_url: &str,
        user_id: &str,
        series_id: &str,
        season_id: &str,
        token: &str,
    ) -> Result<Vec<MediaItem>> {
        let clean = normalize_server_url(server_url);
        let raw = self
            .get_season_episodes(&clean, user_id, series_id, season_id, token)
            .await?;
        Ok(raw
            .iter()
            .map(|ep| normalize_jellyfin_item(ep, &clean, Some(token)))
            .collect())
    }

    pub async fn fetch_typed_item_images(
        &self,
        server_url: &str,
        item_id: &str,
        token: &str,
    ) -> Result<Vec<LocalImageItem>> {
        let raw = self.get_item_images(server_url, item_id, token).await?;
        Ok(raw
            .into_iter()
            .map(|v| LocalImageItem {
                image_type: v["ImageType"].as_str().unwrap_or("Primary").to_string(),
                image_index: v["ImageIndex"].as_i64().map(|n| n as i32),
                width: v["Width"].as_i64().map(|n| n as i32),
                height: v["Height"].as_i64().map(|n| n as i32),
                size: v["Size"].as_i64(),
            })
            .collect())
    }

    pub async fn fetch_typed_server_sessions(
        &self,
        server_url: &str,
        token: &str,
    ) -> Result<Vec<ServerSessionInfo>> {
        let clean = normalize_server_url(server_url);
        let raw = self.get_server_sessions(&clean, token).await?;
        let mut sessions: Vec<ServerSessionInfo> = raw
            .into_iter()
            .map(|v| {
                let now_playing = if v["NowPlayingItem"].is_object() {
                    Some(normalize_jellyfin_item(
                        &v["NowPlayingItem"],
                        &clean,
                        Some(token),
                    ))
                } else {
                    None
                };
                let play_state = if v["PlayState"].is_object() {
                    Some(ServerPlayState {
                        position_ticks: v["PlayState"]["PositionTicks"].as_i64(),
                        can_seek: v["PlayState"]["CanSeek"].as_bool(),
                        is_paused: v["PlayState"]["IsPaused"].as_bool(),
                        is_muted: v["PlayState"]["IsMuted"].as_bool(),
                        volume_level: v["PlayState"]["VolumeLevel"].as_i64().map(|x| x as i32),
                        play_method: v["PlayState"]["PlayMethod"].as_str().map(|s| s.to_string()),
                    })
                } else {
                    None
                };
                let transcoding_info = if v["TranscodingInfo"].is_object() {
                    let ti = &v["TranscodingInfo"];
                    Some(TranscodingInfo {
                        bitrate: ti["Bitrate"].as_i64(),
                        completion_percentage: ti["CompletionPercentage"].as_f64().map(|x| x as f32),
                        width: ti["Width"].as_i64().map(|x| x as i32),
                        height: ti["Height"].as_i64().map(|x| x as i32),
                        audio_codec: ti["AudioCodec"].as_str().map(|s| s.to_string()),
                        video_codec: ti["VideoCodec"].as_str().map(|s| s.to_string()),
                        is_video_direct: ti["IsVideoDirect"].as_bool(),
                        is_audio_direct: ti["IsAudioDirect"].as_bool(),
                        transcode_reasons: ti["TranscodeReasons"].as_array().map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                .collect()
                        }),
                    })
                } else {
                    None
                };
                ServerSessionInfo {
                    id: v["Id"].as_str().unwrap_or_default().to_string(),
                    user_id: v["UserId"].as_str().map(|s| s.to_string()),
                    user_name: v["UserName"].as_str().map(|s| s.to_string()),
                    client: v["Client"].as_str().map(|s| s.to_string()),
                    device_name: v["DeviceName"].as_str().map(|s| s.to_string()),
                    device_id: v["DeviceId"].as_str().map(|s| s.to_string()),
                    application_version: v["ApplicationVersion"].as_str().map(|s| s.to_string()),
                    remote_end_point: v["RemoteEndPoint"].as_str().map(|s| s.to_string()),
                    is_active: v["IsActive"].as_bool(),
                    last_activity_date: v["LastActivityDate"].as_str().map(|s| s.to_string()),
                    now_playing_item: now_playing,
                    play_state,
                    transcoding_info,
                    transcode_reasons: v["TranscodeReasons"].as_array().map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(|s| s.to_string()))
                            .collect()
                    }),
                }
            })
            .filter(|s| s.now_playing_item.is_some() || s.is_active != Some(false))
            .collect();
        sessions.sort_by(|a, b| {
            b.now_playing_item
                .is_some()
                .cmp(&a.now_playing_item.is_some())
                .then_with(|| b.last_activity_date.cmp(&a.last_activity_date))
        });
        Ok(sessions)
    }

    pub async fn fetch_typed_scheduled_tasks(
        &self,
        server_url: &str,
        token: &str,
    ) -> Result<Vec<ScheduledTaskInfo>> {
        let raw = self.get_scheduled_tasks(server_url, token).await?;
        Ok(raw
            .into_iter()
            .map(|v| {
                let last_execution_result = if v["LastExecutionResult"].is_object() {
                    Some(TaskExecutionResult {
                        start_time_utc: v["LastExecutionResult"]["StartTimeUtc"]
                            .as_str()
                            .map(|s| s.to_string()),
                        end_time_utc: v["LastExecutionResult"]["EndTimeUtc"]
                            .as_str()
                            .map(|s| s.to_string()),
                        status: v["LastExecutionResult"]["Status"]
                            .as_str()
                            .map(|s| s.to_string()),
                    })
                } else {
                    None
                };
                ScheduledTaskInfo {
                    id: v["Id"].as_str().unwrap_or_default().to_string(),
                    name: v["Name"].as_str().unwrap_or("Task").to_string(),
                    state: v["State"].as_str().unwrap_or("Idle").to_string(),
                    current_progress_percentage: v["CurrentProgressPercentage"]
                        .as_f64()
                        .map(|x| x as f32),
                    description: v["Description"].as_str().map(|s| s.to_string()),
                    category: v["Category"].as_str().map(|s| s.to_string()),
                    last_execution_result,
                }
            })
            .collect())
    }

    pub async fn fetch_typed_activity_logs(
        &self,
        server_url: &str,
        limit: u32,
        token: &str,
    ) -> Result<Vec<ActivityLogEntry>> {
        let raw = self.get_activity_logs(server_url, limit, token).await?;
        Ok(raw
            .into_iter()
            .map(|v| ActivityLogEntry {
                id: v["Id"].as_i64().unwrap_or(0),
                name: v["Name"].as_str().unwrap_or_default().to_string(),
                overview: v["Overview"].as_str().map(|s| s.to_string()),
                short_overview: v["ShortOverview"].as_str().map(|s| s.to_string()),
                log_type: v["Type"].as_str().map(|s| s.to_string()),
                date: v["Date"].as_str().unwrap_or_default().to_string(),
                severity: v["Severity"].as_str().map(|s| s.to_string()),
            })
            .collect())
    }

    pub async fn fetch_typed_system_info(
        &self,
        server_url: &str,
        token: &str,
    ) -> Result<ServerSystemInfo> {
        let v = self.get_system_info(server_url, token).await?;
        Ok(ServerSystemInfo {
            server_name: v["ServerName"].as_str().unwrap_or("Jellyfin").to_string(),
            version: v["Version"].as_str().unwrap_or_default().to_string(),
            id: v["Id"].as_str().unwrap_or_default().to_string(),
            operating_system: v["OperatingSystem"].as_str().map(|s| s.to_string()),
            architecture: v["SystemArchitecture"]
                .as_str()
                .or(v["Architecture"].as_str())
                .map(|s| s.to_string()),
            local_address: v["LocalAddress"].as_str().map(|s| s.to_string()),
            wan_address: v["WanAddress"].as_str().map(|s| s.to_string()),
            web_socket_port_number: v["WebSocketPortNumber"].as_i64().map(|x| x as i32),
            has_pending_restart: v["HasPendingRestart"].as_bool(),
            can_self_restart: v["CanSelfRestart"].as_bool(),
        })
    }

    pub async fn fetch_typed_virtual_folders(
        &self,
        server_url: &str,
        token: &str,
    ) -> Result<Vec<ServerVirtualFolder>> {
        let raw = self.get_virtual_folders(server_url, token).await?;
        Ok(raw
            .into_iter()
            .map(|v| ServerVirtualFolder {
                name: v["Name"].as_str().unwrap_or("Library").to_string(),
                locations: v["Locations"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default(),
                collection_type: v["CollectionType"].as_str().map(|s| s.to_string()),
                item_id: v["ItemId"].as_str().map(|s| s.to_string()),
                primary_image_item_id: v["PrimaryImageItemId"].as_str().map(|s| s.to_string()),
            })
            .collect())
    }

    /// Fetch the raw BaseItemDto for editing all metadata fields & provider IDs.
    pub async fn fetch_editable_metadata(
        &self,
        server_url: &str,
        user_id: &str,
        item_id: &str,
        token: &str,
    ) -> Result<EditableItemMetadata> {
        let clean = normalize_server_url(server_url);
        let url = format!("{}/Users/{}/Items/{}", clean, user_id, item_id);
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(anyhow::anyhow!("HTTP {}: {}", status.as_u16(), body));
        }
        let dto: serde_json::Value = resp.json().await?;
        Ok(EditableItemMetadata::from_dto(dto))
    }

    /// Persist edited metadata back to Jellyfin via `POST /Items/{itemId}`.
    pub async fn save_item_metadata(
        &self,
        server_url: &str,
        item_id: &str,
        metadata: &EditableItemMetadata,
        token: &str,
    ) -> Result<()> {
        let clean = normalize_server_url(server_url);
        let patched = metadata
            .into_patched_dto()
            .map_err(|e| anyhow::anyhow!(e))?;
        let url = format!("{}/Items/{}", clean, item_id);
        let resp = self
            .client
            .post(&url)
            .timeout(Duration::from_secs(45))
            .headers(Self::auth_headers(server_url, Some(token)))
            .json(&patched)
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(anyhow::anyhow!(
                "Failed to save metadata (HTTP {}): {}",
                status.as_u16(),
                body
            ));
        }
        Ok(())
    }

    /// Trigger a metadata refresh on an item with configurable replace flags.
    pub async fn refresh_item_metadata_with_options(
        &self,
        server_url: &str,
        item_id: &str,
        replace_all_metadata: bool,
        replace_all_images: bool,
        token: &str,
    ) -> Result<()> {
        let meta_mode = if replace_all_metadata {
            "FullRefresh"
        } else {
            "Default"
        };
        let img_mode = if replace_all_images {
            "FullRefresh"
        } else {
            "Default"
        };
        self.send_refresh_metadata_request(
            server_url,
            item_id,
            meta_mode,
            img_mode,
            replace_all_metadata,
            replace_all_images,
            token,
        )
        .await
    }

    async fn send_refresh_metadata_request(
        &self,
        server_url: &str,
        item_id: &str,
        metadata_mode: &str,
        image_mode: &str,
        replace_all_metadata: bool,
        replace_all_images: bool,
        token: &str,
    ) -> Result<()> {
        let clean = normalize_server_url(server_url);
        let url = format!(
            "{}/Items/{}/Refresh?MetadataRefreshMode={}&ImageRefreshMode={}&ReplaceAllMetadata={}&ReplaceAllImages={}",
            clean, item_id, metadata_mode, image_mode, replace_all_metadata, replace_all_images
        );
        let resp = self
            .client
            .post(&url)
            .timeout(Duration::from_secs(60))
            .headers(Self::auth_headers(server_url, Some(token)))
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(anyhow::anyhow!(
                "Failed to refresh metadata (HTTP {}): {}",
                status.as_u16(),
                body
            ));
        }
        Ok(())
    }

    /// Query Jellyfin metadata providers (`/Items/RemoteSearch/{Type}`).
    /// Returns `(target_item_id, targeting_parent_series, results)`.
    pub async fn remote_search_metadata(
        &self,
        server_url: &str,
        query: &RemoteMetadataSearchQuery,
        token: &str,
    ) -> Result<(String, bool, Vec<RemoteMetadataSearchResult>)> {
        let clean = normalize_server_url(server_url);
        let (endpoint, target_id, targeting_parent_series) =
            remote_search_target(&query.item_id, &query.item_type, query.series_id.as_deref());

        let mut provider_ids = serde_json::Map::new();
        for (k, v) in [
            ("Imdb", query.imdb_id.trim()),
            ("Tmdb", query.tmdb_id.trim()),
            ("Tvdb", query.tvdb_id.trim()),
        ] {
            if !v.is_empty() {
                provider_ids.insert(k.to_string(), serde_json::Value::String(v.to_string()));
            }
        }

        let mut search_info = serde_json::Map::new();
        let trimmed_name = query.name.trim();
        if !trimmed_name.is_empty() {
            search_info.insert(
                "Name".to_string(),
                serde_json::Value::String(trimmed_name.to_string()),
            );
        }
        if let Some(y) = query.year {
            search_info.insert("Year".to_string(), serde_json::Value::Number((y as i64).into()));
        }
        if !provider_ids.is_empty() {
            search_info.insert(
                "ProviderIds".to_string(),
                serde_json::Value::Object(provider_ids),
            );
        }

        let body = serde_json::json!({
            "SearchInfo": serde_json::Value::Object(search_info),
            "ItemId": target_id,
            "IncludeDisabledProviders": false
        });

        let url = format!("{}/Items/RemoteSearch/{}", clean, endpoint);
        let resp = self
            .client
            .post(&url)
            .timeout(Duration::from_secs(45))
            .headers(Self::auth_headers(server_url, Some(token)))
            .json(&body)
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    anyhow::anyhow!("Remote metadata search timed out after 45s")
                } else {
                    anyhow::Error::new(e)
                }
            })?;
        let status = resp.status();
        if !status.is_success() {
            let err_body = resp.text().await.unwrap_or_default();
            return Err(anyhow::anyhow!(
                "Identify search failed (HTTP {}): {}",
                status.as_u16(),
                err_body
            ));
        }
        let arr: Vec<serde_json::Value> = resp.json().await.unwrap_or_default();
        Ok((
            target_id.to_string(),
            targeting_parent_series,
            rank_and_filter_remote_search_results(parse_remote_search_results(&arr), query),
        ))
    }

    /// Apply a chosen `RemoteSearchResult` via `POST /Items/RemoteSearch/Apply/{targetItemId}`.
    pub async fn apply_remote_search_result(
        &self,
        server_url: &str,
        target_item_id: &str,
        result: &RemoteMetadataSearchResult,
        replace_all_images: bool,
        token: &str,
    ) -> Result<()> {
        let clean = normalize_server_url(server_url);
        let url = format!(
            "{}/Items/RemoteSearch/Apply/{}?replaceAllImages={}",
            clean, target_item_id, replace_all_images
        );
        let resp = self
            .client
            .post(&url)
            .timeout(Duration::from_secs(120))
            .headers(Self::auth_headers(server_url, Some(token)))
            .json(&result.raw_json)
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    anyhow::anyhow!(
                        "Timed out after 120s waiting for Jellyfin to finish applying metadata"
                    )
                } else {
                    anyhow::Error::new(e)
                }
            })?;
        let status = resp.status();
        if !status.is_success() {
            let err_body = resp.text().await.unwrap_or_default();
            return Err(anyhow::anyhow!(
                "Failed to apply identification (HTTP {}): {}",
                status.as_u16(),
                err_body
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_info_server(name: &'static str, id: &'static str) -> (String, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            for _ in 0..4 {
                if let Ok((mut sock, _)) = listener.accept().await {
                    let mut buf = [0u8; 1024];
                    let _ = sock.read(&mut buf).await;
                    let body = format!(
                        r#"{{"ServerName":"{}","Version":"12.4.0","Id":"{}","LocalAddress":"http://{}"}}"#,
                        name, id, addr
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                }
            }
        });
        (format!("http://{}", addr), handle)
    }

    #[tokio::test]
    async fn resolve_best_endpoint_prioritizes_local_and_fails_over_to_remote() {
        let jf = JellyfinService::new();
        let (local_url, h_loc) = spawn_mock_info_server("CreamPi", "srv-1").await;
        let (remote_url, h_rem) = spawn_mock_info_server("CreamPi", "srv-1").await;

        // 1. Both reachable -> prioritizes Local
        let res_both = jf
            .resolve_best_endpoint(Some(&local_url), Some(&remote_url))
            .await
            .expect("should pick local");
        assert_eq!(res_both.url, local_url);
        assert!(res_both.is_local);

        // 2. Local closed/unreachable -> seamlessly fails over to Remote
        let closed_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let closed_addr = closed_listener.local_addr().unwrap();
        drop(closed_listener);
        let dead_local = format!("http://{}", closed_addr);

        let res_failover = jf
            .resolve_best_endpoint(Some(&dead_local), Some(&remote_url))
            .await
            .expect("should fall back to remote");
        assert_eq!(res_failover.url, remote_url);

        h_loc.abort();
        h_rem.abort();
    }

    #[tokio::test]
    async fn refresh_metadata_uses_full_refresh_enum_values_and_succeeds_on_204() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel::<String>();

        let srv = tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let _ = tx.send(req);
                let _ = sock
                    .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                    .await;
            }
        });

        let jf = JellyfinService::new();
        let base_url = format!("http://{}/", addr);
        jf.refresh_metadata(&base_url, "item-wire-1", "tok-123")
            .await
            .expect("refresh_metadata should accept 204 No Content");

        let raw_req = rx.await.expect("mock server should receive request");
        let first_line = raw_req.lines().next().unwrap_or("");
        assert!(first_line.starts_with("POST /Items/item-wire-1/Refresh?"), "{first_line}");
        assert!(first_line.contains("MetadataRefreshMode=FullRefresh"), "{first_line}");
        assert!(first_line.contains("ImageRefreshMode=FullRefresh"), "{first_line}");
        assert!(!first_line.contains("MetadataRefreshMode=Full&"), "{first_line}");
        assert!(!first_line.contains("ImageRefreshMode=Full&"), "{first_line}");

        srv.abort();
    }
}

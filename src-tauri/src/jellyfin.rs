use anyhow::Result;
use reqwest::header::{HeaderMap, HeaderValue};
use serde::{Deserialize, Serialize};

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
pub struct JellyfinPublicUser {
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

impl JellyfinService {
    pub fn new() -> Self {
        Self {
            client: reqwest::Client::new(),
        }
    }

    fn auth_headers(token: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        let auth_str = format!(
            "MediaBrowser Client=\"CrustyFin\", Device=\"Windows Desktop\", DeviceId=\"crustyfin-win-01\", Version=\"0.1.0\"{}",
            token.map(|t| format!(", Token=\"{}\"", t)).unwrap_or_default()
        );
        if let Ok(val) = HeaderValue::from_str(&auth_str) {
            headers.insert("Authorization", val.clone());
            headers.insert("X-Emby-Authorization", val);
        }
        headers
    }

    /// Ping Jellyfin public info to verify server is reachable
    pub async fn test_connection(&self, server_url: &str) -> Result<PublicServerInfo> {
        let url = format!("{}/System/Info/Public", server_url.trim_end_matches('/'));
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(None))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Server returned HTTP {}", resp.status());
        }
        let res: PublicServerInfo = resp.json().await?;
        Ok(res)
    }

    /// Fetch all public users on the Jellyfin server
    pub async fn get_public_users(&self, server_url: &str) -> Result<Vec<JellyfinPublicUser>> {
        let url = format!("{}/Users/Public", server_url.trim_end_matches('/'));
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(None))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Server returned HTTP {}", resp.status());
        }
        let users: Vec<JellyfinPublicUser> = resp.json().await?;
        Ok(users)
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
            .headers(Self::auth_headers(None))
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
            user_id
        );
        let res: JellyfinViewsResult = self
            .client
            .get(&url)
            .headers(Self::auth_headers(Some(token)))
            .send()
            .await?
            .json()
            .await?;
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
            user_id
        );
        let res: JellyfinItemsResult = self
            .client
            .get(&url)
            .headers(Self::auth_headers(Some(token)))
            .send()
            .await?
            .json()
            .await?;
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
            user_id
        );
        let res: JellyfinItemsResult = self
            .client
            .get(&url)
            .headers(Self::auth_headers(Some(token)))
            .send()
            .await?
            .json()
            .await?;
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

        let url = format!("{}/Users/{}/Items", clean_url, user_id);
        let res: JellyfinItemsResult = self
            .client
            .get(&url)
            .query(&query_params)
            .headers(Self::auth_headers(Some(token)))
            .send()
            .await?
            .json()
            .await?;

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
            "{}/Shows/{}/Episodes?userId={}&Fields=Overview,Genres,MediaStreams,MediaSources,ProductionLocations,OriginalTitle,CommunityRating,OfficialRating,PrimaryImageAspectRatio,UserData,BackdropImageTags,ParentBackdropItemId,ParentBackdropImageTags,ParentLogoItemId,ParentLogoImageTag,ParentThumbItemId,ParentThumbImageTag,SeriesThumbImageTag,ImageTags",
            server_url.trim_end_matches('/'),
            series_id,
            user_id
        );
        let res: JellyfinItemsResult = self
            .client
            .get(&url)
            .headers(Self::auth_headers(Some(token)))
            .send()
            .await?
            .json()
            .await?;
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
            series_id,
            user_id,
            lim
        );
        let res: serde_json::Value = self
            .client
            .get(&url)
            .headers(Self::auth_headers(Some(token)))
            .send()
            .await?
            .json()
            .await?;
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
            .headers(Self::auth_headers(Some(token)))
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
            .headers(Self::auth_headers(Some(token)))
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
            "{}/Users/{}/Items/{}?Fields=Overview,Genres,MediaStreams,MediaSources,ProductionLocations,OriginalTitle,CommunityRating,OfficialRating,PrimaryImageAspectRatio,UserData,AlbumArtist,DateCreated,People,Studios,Taglines,Chapters,BackdropImageTags,ParentBackdropItemId,ParentBackdropImageTags,ParentLogoItemId,ParentLogoImageTag,ParentThumbItemId,ParentThumbImageTag,SeriesThumbImageTag,ImageTags",
            server_url.trim_end_matches('/'),
            user_id,
            item_id
        );
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(Some(token)))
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
            .headers(Self::auth_headers(Some(token)))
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
            "{}/Shows/{}/Episodes?seasonId={}&userId={}&Fields=Overview,Genres,MediaStreams,MediaSources,ProductionLocations,OriginalTitle,CommunityRating,OfficialRating,PrimaryImageAspectRatio,UserData,BackdropImageTags,ParentBackdropItemId,ParentBackdropImageTags,ParentLogoItemId,ParentLogoImageTag,ParentThumbItemId,ParentThumbImageTag,SeriesThumbImageTag,ImageTags",
            server_url.trim_end_matches('/'),
            series_id,
            season_id,
            user_id
        );
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(Some(token)))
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
            .query(&query)
            .headers(Self::auth_headers(Some(token)))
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
                .headers(Self::auth_headers(Some(token)))
                .send()
                .await?
        } else {
            self.client
                .delete(&url)
                .headers(Self::auth_headers(Some(token)))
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
            .headers(Self::auth_headers(Some(token)))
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
        token: &str,
    ) -> Result<serde_json::Value> {
        let mut query = Vec::new();
        if let Some(t) = image_type {
            query.push(("type", t.to_string()));
        }
        let url = format!("{}/Items/{}/RemoteImages", server_url.trim_end_matches('/'), item_id);
        let resp = self
            .client
            .get(&url)
            .query(&query)
            .headers(Self::auth_headers(Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to fetch remote images: HTTP {}", resp.status());
        }
        let data: serde_json::Value = resp.json().await?;
        Ok(data)
    }

    /// Download and set remote image
    pub async fn download_remote_image(
        &self,
        server_url: &str,
        item_id: &str,
        image_type: &str,
        image_url: &str,
        token: &str,
    ) -> Result<()> {
        let url = format!("{}/Items/{}/RemoteImages/Download", server_url.trim_end_matches('/'), item_id);
        let resp = self
            .client
            .post(&url)
            .query(&[("Type", image_type), ("ImageUrl", image_url)])
            .headers(Self::auth_headers(Some(token)))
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
            .headers(Self::auth_headers(Some(token)))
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
            .headers(Self::auth_headers(Some(token)))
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
            .headers(Self::auth_headers(Some(token)))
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
            .headers(Self::auth_headers(Some(token)))
            .json(&body)
            .send()
            .await;
        Ok(())
    }

    /// Fetch active sessions on the server
    pub async fn get_server_sessions(
        &self,
        server_url: &str,
        token: &str,
    ) -> Result<Vec<serde_json::Value>> {
        let url = format!("{}/Sessions", server_url.trim_end_matches('/'));
        let resp = self
            .client
            .get(&url)
            .headers(Self::auth_headers(Some(token)))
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
            .headers(Self::auth_headers(Some(token)))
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
            .headers(Self::auth_headers(Some(token)))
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
            .headers(Self::auth_headers(Some(token)))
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
            .headers(Self::auth_headers(Some(token)))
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
            .headers(Self::auth_headers(Some(token)))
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
            .headers(Self::auth_headers(Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to fetch virtual folders: HTTP {}", resp.status());
        }
        let data: Vec<serde_json::Value> = resp.json().await?;
        Ok(data)
    }

    /// Trigger metadata refresh
    pub async fn refresh_metadata(
        &self,
        server_url: &str,
        item_id: &str,
        token: &str,
    ) -> Result<()> {
        let url = format!("{}/Items/{}/Refresh", server_url.trim_end_matches('/'), item_id);
        let resp = self
            .client
            .post(&url)
            .query(&[
                ("MetadataRefreshMode", "Full"),
                ("ImageRefreshMode", "Full"),
                ("ReplaceAllMetadata", "true"),
                ("ReplaceAllImages", "true"),
            ])
            .headers(Self::auth_headers(Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to refresh metadata: HTTP {}", resp.status());
        }
        Ok(())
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
            .headers(Self::auth_headers(Some(token)))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Failed to refresh library: HTTP {}", resp.status());
        }
        Ok(())
    }
}

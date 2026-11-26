#![allow(dead_code)]

use gpui::{Context, Pixels, Point, WeakEntity};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::backend::{
    audio_ranker,
    cache::{CacheManager, default_cache_dir},
    jellyfin::JellyfinService,
    models::{
        JellyfinPublicUser, JellyfinServer, JellyfinSession, LibraryView, MediaItem,
        MpvEngineSettings, MusicArtist, MusicGenreItem, SeasonItem, UserMediaPreferences,
    },
    mpv_runner,
    normalizer::{build_stream_url, normalize_jellyfin_item, normalize_server_url},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogFilterMode {
    All,
    Unwatched,
    Favorites,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogSortBy {
    TitleAsc,
    TitleDesc,
    RatingDesc,
    YearDesc,
    YearAsc,
    DurationDesc,
}

impl CatalogSortBy {
    pub fn label(self) -> &'static str {
        match self {
            Self::TitleAsc => "Title (A–Z)",
            Self::TitleDesc => "Title (Z–A)",
            Self::RatingDesc => "Highest Rated",
            Self::YearDesc => "Release Year (New)",
            Self::YearAsc => "Release Year (Old)",
            Self::DurationDesc => "Longest Duration",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::TitleAsc => Self::TitleDesc,
            Self::TitleDesc => Self::RatingDesc,
            Self::RatingDesc => Self::YearDesc,
            Self::YearDesc => Self::YearAsc,
            Self::YearAsc => Self::DurationDesc,
            Self::DurationDesc => Self::TitleAsc,
        }
    }

    pub fn all() -> [Self; 6] {
        [
            Self::TitleAsc,
            Self::TitleDesc,
            Self::RatingDesc,
            Self::YearDesc,
            Self::YearAsc,
            Self::DurationDesc,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MusicSubView {
    Albums,
    Suggestions,
    AlbumArtists,
    Artists,
    Playlists,
    Songs,
    Genres,
    Collections,
}

impl MusicSubView {
    pub fn label(self) -> &'static str {
        match self {
            Self::Albums => "Albums",
            Self::Suggestions => "Suggestions",
            Self::AlbumArtists => "Album artists",
            Self::Artists => "Artists",
            Self::Playlists => "Playlists",
            Self::Songs => "Songs",
            Self::Genres => "Genres",
            Self::Collections => "Collections",
        }
    }

    pub fn all() -> [Self; 8] {
        [
            Self::Albums,
            Self::Suggestions,
            Self::AlbumArtists,
            Self::Artists,
            Self::Playlists,
            Self::Songs,
            Self::Genres,
            Self::Collections,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewCategory {
    Home,
    Movies,
    TvShows,
    YouTube,
    Music,
    Playlists,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActiveModal {
    StartupWizard,
    ProfileSwitcher { initial_tab_servers: bool },
    Settings(SettingsTab),
    QuickSearch,
    ServerDashboard,
    EditImages {
        item_id: String,
        item_name: String,
        item_type: Option<String>,
    },
    MediaInfo(String), // item_id
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Servers,
    Preferences,
    Engine,
}

#[derive(Debug, Clone)]
pub struct ContextMenuState {
    pub item: MediaItem,
    pub position: Point<Pixels>,
}

#[derive(Debug, Clone)]
pub struct ToastMessage {
    pub id: u64,
    pub message: String,
    pub is_error: bool,
}

pub fn classify_library(view: &LibraryView) -> ViewCategory {
    let ct = view
        .collection_type
        .as_deref()
        .unwrap_or("")
        .to_lowercase();
    let name_l = view.name.to_lowercase();
    if name_l.contains("youtube") {
        ViewCategory::YouTube
    } else if ct == "movies" || name_l.contains("movie") {
        ViewCategory::Movies
    } else if ct == "tvshows" || name_l.contains("tv") || name_l.contains("show") || name_l.contains("series") || name_l.contains("anime") {
        ViewCategory::TvShows
    } else if ct == "music" || name_l.contains("music") {
        ViewCategory::Music
    } else if ct == "playlists" || name_l.contains("playlist") {
        ViewCategory::Playlists
    } else {
        ViewCategory::Other
    }
}

pub struct CrustyFinState {
    pub cache: Arc<CacheManager>,
    pub jellyfin: Arc<JellyfinService>,

    // Auth / Servers / Profiles
    pub saved_servers: Vec<JellyfinServer>,
    pub saved_profiles: Vec<JellyfinSession>,
    pub active_session: Option<JellyfinSession>,
    pub public_users_cache: Vec<JellyfinPublicUser>,
    pub is_initializing: bool,
    pub session_auth_failed: bool,
    pub server_online: bool,
    pub server_ping_ms: Option<u64>,
    pub server_version: Option<String>,

    // Settings
    pub media_prefs: UserMediaPreferences,
    pub mpv_settings: MpvEngineSettings,

    // Navigation
    pub library_views: Vec<LibraryView>,
    pub active_view_id: String, // "home" or LibraryView.id
    pub selected_media_for_details: Option<MediaItem>,
    pub details_loading: bool,
    pub details_seasons: Vec<SeasonItem>,
    pub selected_season_id: Option<String>,
    pub details_episodes: Vec<MediaItem>,
    pub details_episodes_loading: bool,
    pub selected_media_source_id: Option<String>,
    pub selected_audio_stream_index: Option<i32>,
    pub selected_subtitle_stream_index: Option<Option<i32>>, // None = auto, Some(None) = off, Some(Some(idx)) = explicit
    pub details_more_menu_open: bool,

    // Home / Catalog state
    pub launch_seed: u64,
    pub is_loading_content: bool,
    pub hero_items: Vec<MediaItem>,
    pub hero_index: usize,
    pub hero_hovered: bool,
    pub continue_watching: Vec<MediaItem>,
    pub next_up_shows: Vec<MediaItem>,
    pub recently_added: Vec<MediaItem>,
    pub recently_added_movies: Vec<MediaItem>,
    pub recently_added_shows: Vec<MediaItem>,
    pub movies_catalog: Vec<MediaItem>,
    pub shows_catalog: Vec<MediaItem>,
    pub youtube_catalog: Vec<MediaItem>,
    pub playlists_catalog: Vec<MediaItem>,
    pub playlists_loading: bool,

    // Catalog filter state (Movies & Shows)
    pub movies_filter: CatalogFilterMode,
    pub movies_sort: CatalogSortBy,
    pub movies_genre: Option<String>,
    pub movies_search: String,
    pub movies_visible_limit: usize,
    pub shows_filter: CatalogFilterMode,
    pub shows_sort: CatalogSortBy,
    pub shows_genre: Option<String>,
    pub shows_search: String,
    pub shows_visible_limit: usize,
    pub youtube_search: String,

    // Music Catalog state
    pub music_sub_view: MusicSubView,
    pub music_albums: Vec<MediaItem>,
    pub music_suggestions: Vec<MediaItem>,
    pub music_artists: Vec<MusicArtist>,
    pub music_album_artists: Vec<MusicArtist>,
    pub music_playlists: Vec<MediaItem>,
    pub music_songs: Vec<MediaItem>,
    pub music_genres: Vec<MusicGenreItem>,
    pub music_collections: Vec<MediaItem>,
    pub music_loading: bool,
    pub music_search: String,
    pub music_drill_title: Option<String>,
    pub music_drill_subtitle: Option<String>,
    pub music_drill_items: Vec<MediaItem>,
    pub music_view_popover_open: bool,

    // Overlay / Modal / Toast state
    pub active_modal: Option<ActiveModal>,
    pub context_menu: Option<ContextMenuState>,
    pub toast: Option<ToastMessage>,
    pub next_toast_id: u64,
    pub recent_scroll_offset: f32,
}

impl CrustyFinState {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let cache_dir = default_cache_dir();
        let cache = Arc::new(
            CacheManager::new(&cache_dir).expect("Failed to open CrustyFin SQLite cache"),
        );
        let jellyfin = Arc::new(JellyfinService::new());

        let saved_servers = cache.get_saved_servers().unwrap_or_default();
        let saved_profiles = cache.get_saved_profiles().unwrap_or_default();
        let active_session = cache.get_active_session();
        let media_prefs = cache.get_media_prefs();
        let mpv_settings = cache.get_mpv_settings();

        let launch_seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0xCAFEBABE);

        let initial_modal = if saved_servers.is_empty() {
            Some(ActiveModal::StartupWizard)
        } else if active_session.is_none() {
            Some(ActiveModal::ProfileSwitcher {
                initial_tab_servers: true,
            })
        } else {
            None
        };

        let mut state = Self {
            cache,
            jellyfin,
            saved_servers,
            saved_profiles,
            active_session,
            public_users_cache: Vec::new(),
            is_initializing: true,
            session_auth_failed: false,
            server_online: false,
            server_ping_ms: None,
            server_version: None,
            media_prefs,
            mpv_settings,
            library_views: Vec::new(),
            active_view_id: "home".to_string(),
            selected_media_for_details: None,
            details_loading: false,
            details_seasons: Vec::new(),
            selected_season_id: None,
            details_episodes: Vec::new(),
            details_episodes_loading: false,
            selected_media_source_id: None,
            selected_audio_stream_index: None,
            selected_subtitle_stream_index: None,
            details_more_menu_open: false,
            launch_seed,
            is_loading_content: false,
            hero_items: Vec::new(),
            hero_index: 0,
            hero_hovered: false,
            continue_watching: Vec::new(),
            next_up_shows: Vec::new(),
            recently_added: Vec::new(),
            recently_added_movies: Vec::new(),
            recently_added_shows: Vec::new(),
            movies_catalog: Vec::new(),
            shows_catalog: Vec::new(),
            youtube_catalog: Vec::new(),
            playlists_catalog: Vec::new(),
            playlists_loading: false,
            movies_filter: CatalogFilterMode::All,
            movies_sort: CatalogSortBy::TitleAsc,
            movies_genre: None,
            movies_search: String::new(),
            movies_visible_limit: 80,
            shows_filter: CatalogFilterMode::All,
            shows_sort: CatalogSortBy::TitleAsc,
            shows_genre: None,
            shows_search: String::new(),
            shows_visible_limit: 80,
            youtube_search: String::new(),
            music_sub_view: MusicSubView::Albums,
            music_albums: Vec::new(),
            music_suggestions: Vec::new(),
            music_artists: Vec::new(),
            music_album_artists: Vec::new(),
            music_playlists: Vec::new(),
            music_songs: Vec::new(),
            music_genres: Vec::new(),
            music_collections: Vec::new(),
            music_loading: false,
            music_search: String::new(),
            music_drill_title: None,
            music_drill_subtitle: None,
            music_drill_items: Vec::new(),
            music_view_popover_open: false,
            active_modal: initial_modal,
            context_menu: None,
            toast: None,
            next_toast_id: 1,
            recent_scroll_offset: 0.0,
        };

        state.start_background_tasks(cx);
        state
    }

    fn start_background_tasks(&mut self, cx: &mut Context<Self>) {
        // Validate saved session & load content if present
        if let Some(session) = self.active_session.clone() {
            self.validate_and_boot_session(session, cx);
        } else {
            self.is_initializing = false;
        }

        // Start Hero auto-advance timer (every 6 seconds)
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(6))
                    .await;
                let ok = this.update(cx, |state, cx| {
                    if state.active_view_id == "home"
                        && state.selected_media_for_details.is_none()
                        && state.active_modal.is_none()
                        && !state.hero_hovered
                        && state.hero_items.len() > 1
                    {
                        state.hero_index = (state.hero_index + 1) % state.hero_items.len();
                        cx.notify();
                    }
                });
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn active_view_category(&self) -> ViewCategory {
        if self.active_view_id == "home" {
            return ViewCategory::Home;
        }
        if let Some(v) = self
            .library_views
            .iter()
            .find(|v| v.id == self.active_view_id)
        {
            classify_library(v)
        } else {
            ViewCategory::Home
        }
    }

    pub fn show_toast(&mut self, message: impl Into<String>, is_error: bool, cx: &mut Context<Self>) {
        self.next_toast_id += 1;
        let toast_id = self.next_toast_id;
        self.toast = Some(ToastMessage {
            id: toast_id,
            message: message.into(),
            is_error,
        });
        cx.notify();

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(3500))
                .await;
            let _ = this.update(cx, |state, cx| {
                if state.toast.as_ref().map(|t| t.id) == Some(toast_id) {
                    state.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn persist_from_cache(&mut self) {
        self.saved_servers = self.cache.get_saved_servers().unwrap_or_default();
        self.saved_profiles = self.cache.get_saved_profiles().unwrap_or_default();
    }

    pub fn validate_and_boot_session(
        &mut self,
        session: JellyfinSession,
        cx: &mut Context<Self>,
    ) {
        self.is_initializing = true;
        self.session_auth_failed = false;
        let jf = self.jellyfin.clone();
        let cache = self.cache.clone();
        let url = session.server_url.clone();
        let tok = session.token.clone();

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let ping_fut = {
                let jf = jf.clone();
                let u = url.clone();
                crate::tokio_rt::run_tokio(async move { jf.ping_server(&u).await })
            };
            let auth_fut = {
                let jf = jf.clone();
                let u = url.clone();
                let t = tok.clone();
                crate::tokio_rt::run_tokio(async move { jf.validate_session(&u, &t).await })
            };

            let (ping_res, auth_res) = futures::future::join(ping_fut, auth_fut).await;

            let _ = this.update(cx, |state, cx| {
                state.is_initializing = false;
                if let Ok((info, ms)) = ping_res {
                    state.server_online = true;
                    state.server_ping_ms = Some(ms);
                    state.server_version = Some(info.version.clone());
                }

                match auth_res {
                    Ok(Some(user)) => {
                        state.session_auth_failed = false;
                        state.server_online = true;
                        let mut updated = session.clone();
                        if user.primary_image_tag.is_some() {
                            updated.primary_image_tag = user.primary_image_tag.clone();
                        }
                        let _ = cache.set_active_session(Some(&updated));
                        let _ = cache.save_profile(
                            &updated.server_url,
                            &updated.user_id,
                            &updated.username,
                            &updated.token,
                            updated.server_name.as_deref(),
                            updated.server_id.as_deref(),
                            updated.primary_image_tag.as_deref(),
                        );
                        state.active_session = Some(updated);
                        state.persist_from_cache();
                        state.load_content(cx);
                    }
                    Ok(None) => {
                        state.session_auth_failed = true;
                        state.server_online = true;
                    }
                    Err(e) => {
                        state.server_online = false;
                        state.show_toast(format!("Server unreachable: {}", e), true, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn activate_session(&mut self, session: JellyfinSession, cx: &mut Context<Self>) {
        let clean_url = normalize_server_url(&session.server_url);
        let mut norm_session = session;
        norm_session.server_url = clean_url.clone();

        let _ = self.cache.save_profile(
            &norm_session.server_url,
            &norm_session.user_id,
            &norm_session.username,
            &norm_session.token,
            norm_session.server_name.as_deref(),
            norm_session.server_id.as_deref(),
            norm_session.primary_image_tag.as_deref(),
        );
        let _ = self.cache.set_active_session(Some(&norm_session));

        // Update or insert saved server entry
        let server_id = norm_session
            .server_id
            .clone()
            .unwrap_or_else(|| clean_url.clone());
        let existing_server = self
            .saved_servers
            .iter()
            .find(|s| normalize_server_url(&s.url).eq_ignore_ascii_case(&clean_url) || s.id == server_id)
            .cloned();
        let now_iso = chrono::Utc::now().to_rfc3339();
        let server_entry = JellyfinServer {
            id: existing_server
                .as_ref()
                .map(|s| s.id.clone())
                .unwrap_or(server_id),
            name: norm_session
                .server_name
                .clone()
                .or_else(|| existing_server.as_ref().map(|s| s.name.clone()))
                .unwrap_or_else(|| "Jellyfin Server".to_string()),
            url: clean_url,
            last_connected: Some(now_iso),
            last_user_id: Some(norm_session.user_id.clone()),
            last_username: Some(norm_session.username.clone()),
            ping_ms: self.server_ping_ms.or_else(|| existing_server.as_ref().and_then(|s| s.ping_ms)),
            version: self.server_version.clone().or_else(|| existing_server.and_then(|s| s.version)),
        };
        let _ = self.cache.save_server(&server_entry);

        self.active_session = Some(norm_session);
        self.session_auth_failed = false;
        self.server_online = true;
        self.selected_media_for_details = None;
        self.active_view_id = "home".to_string();
        self.active_modal = None;
        self.persist_from_cache();
        self.load_content(cx);
        cx.notify();
    }

    pub fn sign_out(&mut self, cx: &mut Context<Self>) {
        if let Some(sess) = &self.active_session {
            let _ = self
                .cache
                .delete_profile(Some(&sess.server_url), &sess.user_id);
        }
        let _ = self.cache.set_active_session(None);
        self.active_session = None;
        self.session_auth_failed = false;
        self.library_views.clear();
        self.hero_items.clear();
        self.continue_watching.clear();
        self.next_up_shows.clear();
        self.recently_added.clear();
        self.movies_catalog.clear();
        self.shows_catalog.clear();
        self.youtube_catalog.clear();
        self.selected_media_for_details = None;
        self.persist_from_cache();
        self.active_modal = if self.saved_servers.is_empty() {
            Some(ActiveModal::StartupWizard)
        } else {
            Some(ActiveModal::ProfileSwitcher {
                initial_tab_servers: false,
            })
        };
        cx.notify();
    }

    pub fn load_content(&mut self, cx: &mut Context<Self>) {
        let Some(sess) = self.active_session.clone() else {
            return;
        };
        self.is_loading_content = true;
        let jf = self.jellyfin.clone();
        let url = sess.server_url.clone();
        let uid = sess.user_id.clone();
        let tok = sess.token.clone();
        let seed = self.launch_seed;

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let result = crate::tokio_rt::run_tokio(async move {
                let views_fut = jf.get_user_views(&url, &uid, &tok);
                let cw_fut = jf.fetch_continue_watching(&url, &uid, &tok);
                let next_fut = jf.fetch_next_up(&url, &uid, &tok);
                let rec_fut = jf.fetch_library_media(&url, &uid, &tok, None, Some("recently_added"), Some(32));
                let rec_m_fut = jf.fetch_library_media(&url, &uid, &tok, None, Some("recently_added_movies"), Some(24));
                let rec_s_fut = jf.fetch_library_media(&url, &uid, &tok, None, Some("recently_added_shows"), Some(24));
                let mov_fut = jf.fetch_library_media(&url, &uid, &tok, None, Some("movies"), Some(500));
                let shw_fut = jf.fetch_library_media(&url, &uid, &tok, None, Some("tvshows"), Some(500));
                let ping_fut = jf.ping_server(&url);

                let (views_r, cw_r, next_r, rec_r, rec_m_r, rec_s_r, mov_r, shw_r, ping_r) = tokio::join!(
                    views_fut, cw_fut, next_fut, rec_fut, rec_m_fut, rec_s_fut, mov_fut, shw_fut, ping_fut
                );

                let views: Vec<LibraryView> = views_r
                    .unwrap_or_default()
                    .into_iter()
                    .map(|v| LibraryView {
                        id: v.id,
                        name: v.name,
                        collection_type: v.collection_type,
                    })
                    .collect();

                let yt_view_id = views
                    .iter()
                    .find(|v| classify_library(v) == ViewCategory::YouTube)
                    .map(|v| v.id.clone());

                let youtube_items = if let Some(pid) = yt_view_id.as_deref() {
                    jf.fetch_library_media(&url, &uid, &tok, Some(pid), Some("youtube"), Some(500))
                        .await
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };

                (
                    views,
                    cw_r.unwrap_or_default(),
                    next_r.unwrap_or_default(),
                    rec_r.unwrap_or_default(),
                    rec_m_r.unwrap_or_default(),
                    rec_s_r.unwrap_or_default(),
                    mov_r.unwrap_or_default(),
                    shw_r.unwrap_or_default(),
                    youtube_items,
                    ping_r.ok(),
                )
            })
            .await;

            let _ = this.update(cx, |state, cx| {
                let (
                    views,
                    cw,
                    next_up,
                    recent,
                    recent_m,
                    recent_s,
                    raw_movies,
                    shows,
                    youtube,
                    ping_opt,
                ) = result;

                let yt_ids: HashSet<String> = youtube.iter().map(|y| y.id.clone()).collect();
                let movies: Vec<MediaItem> = raw_movies
                    .into_iter()
                    .filter(|m| !yt_ids.contains(&m.id))
                    .collect();

                state.library_views = views;
                state.continue_watching = cw;
                state.next_up_shows = next_up;
                state.recently_added = recent
                    .into_iter()
                    .filter(|r| !yt_ids.contains(&r.id))
                    .collect();
                state.recently_added_movies = recent_m
                    .into_iter()
                    .filter(|r| !yt_ids.contains(&r.id))
                    .collect();
                state.recently_added_shows = recent_s;
                state.movies_catalog = movies;
                state.shows_catalog = shows;
                state.youtube_catalog = youtube;
                state.hero_items = build_hero_spotlight(
                    &state.recently_added,
                    &state.movies_catalog,
                    &state.shows_catalog,
                    seed,
                );
                if state.hero_index >= state.hero_items.len() {
                    state.hero_index = 0;
                }
                if let Some((info, ms)) = ping_opt {
                    state.server_online = true;
                    state.server_ping_ms = Some(ms);
                    state.server_version = Some(info.version);
                }
                state.is_loading_content = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn load_music_catalog(&mut self, cx: &mut Context<Self>) {
        let Some(sess) = self.active_session.clone() else {
            return;
        };
        let music_view_id = self
            .library_views
            .iter()
            .find(|v| classify_library(v) == ViewCategory::Music)
            .map(|v| v.id.clone());

        self.music_loading = true;
        cx.notify();

        let jf = self.jellyfin.clone();
        let url = sess.server_url;
        let uid = sess.user_id;
        let tok = sess.token;

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let pid = music_view_id.as_deref().map(|s| s.to_string());
            let out = crate::tokio_rt::run_tokio(async move {
                let p = pid.as_deref();
                let albums_f = jf.fetch_library_media(&url, &uid, &tok, p, Some("music_albums"), Some(500));
                let sug_f = jf.fetch_latest_media(&url, &uid, &tok, p, 32);
                let art_f = jf.fetch_music_artists_typed(&url, &uid, p, false, &tok);
                let aart_f = jf.fetch_music_artists_typed(&url, &uid, p, true, &tok);
                let pl_f = jf.fetch_library_media(&url, &uid, &tok, None, Some("playlists"), Some(200));
                let song_f = jf.fetch_library_media(&url, &uid, &tok, p, Some("music_songs"), Some(500));
                let gen_f = jf.fetch_music_genres(&url, &uid, p, &tok);
                let col_f = jf.fetch_library_media(&url, &uid, &tok, None, Some("collections"), Some(200));

                let (albums, sug, art, aart, pl, songs, genres, cols) =
                    tokio::join!(albums_f, sug_f, art_f, aart_f, pl_f, song_f, gen_f, col_f);

                (
                    albums.unwrap_or_default(),
                    sug.unwrap_or_default(),
                    art.unwrap_or_default(),
                    aart.unwrap_or_default(),
                    pl.unwrap_or_default(),
                    songs.unwrap_or_default(),
                    genres.unwrap_or_default(),
                    cols.unwrap_or_default(),
                )
            })
            .await;

            let _ = this.update(cx, |state, cx| {
                let (albums, sug, art, aart, pl, songs, genres, cols) = out;
                state.music_albums = albums;
                state.music_suggestions = sug;
                state.music_artists = art;
                state.music_album_artists = aart;
                state.music_playlists = pl;
                state.music_songs = songs;
                state.music_genres = genres;
                state.music_collections = cols;
                state.music_loading = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn load_playlists_catalog(&mut self, cx: &mut Context<Self>) {
        let Some(sess) = self.active_session.clone() else {
            return;
        };
        let pl_view_id = self
            .library_views
            .iter()
            .find(|v| classify_library(v) == ViewCategory::Playlists)
            .map(|v| v.id.clone());

        self.playlists_loading = true;
        cx.notify();

        let jf = self.jellyfin.clone();
        let url = sess.server_url;
        let uid = sess.user_id;
        let tok = sess.token;

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let res = crate::tokio_rt::run_tokio(async move {
                jf.fetch_library_media(
                    &url,
                    &uid,
                    &tok,
                    pl_view_id.as_deref(),
                    Some("playlists"),
                    Some(200),
                )
                .await
                .unwrap_or_default()
            })
            .await;

            let _ = this.update(cx, |state, cx| {
                state.playlists_catalog = res;
                state.playlists_loading = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn select_nav_view(&mut self, view_id: impl Into<String>, cx: &mut Context<Self>) {
        let id = view_id.into();
        self.active_view_id = id;
        self.selected_media_for_details = None;
        self.details_more_menu_open = false;
        self.context_menu = None;
        match self.active_view_category() {
            ViewCategory::Movies => {
                self.movies_visible_limit = 80;
            }
            ViewCategory::TvShows => {
                self.shows_visible_limit = 80;
            }
            ViewCategory::Music => {
                if self.music_albums.is_empty()
                    && self.music_songs.is_empty()
                    && !self.music_loading
                {
                    self.load_music_catalog(cx);
                }
            }
            ViewCategory::Playlists => {
                if self.playlists_catalog.is_empty() && !self.playlists_loading {
                    self.load_playlists_catalog(cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    pub fn open_details(&mut self, item: MediaItem, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.details_more_menu_open = false;
        self.selected_media_source_id = item
            .media_sources
            .as_ref()
            .and_then(|s| s.first())
            .map(|s| s.id.clone());
        self.selected_audio_stream_index = None;
        self.selected_subtitle_stream_index = None;
        self.selected_media_for_details = Some(item.clone());
        self.details_seasons.clear();
        self.details_episodes.clear();
        self.selected_season_id = None;
        self.details_loading = true;
        cx.notify();

        let Some(sess) = self.active_session.clone() else {
            return;
        };
        let target_id = if item
            .media_type
            .as_deref()
            .map(|t| t.eq_ignore_ascii_case("Episode"))
            .unwrap_or(false)
        {
            item.id.clone()
        } else {
            item.id.clone()
        };

        let jf = self.jellyfin.clone();
        let url = sess.server_url;
        let uid = sess.user_id;
        let tok = sess.token;

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let id_clone = target_id.clone();
            let fetched = crate::tokio_rt::run_tokio(async move {
                let details = jf
                    .fetch_typed_item_details(&url, &uid, &id_clone, &tok)
                    .await?;
                let is_series = details
                    .media_type
                    .as_deref()
                    .map(|t| t.eq_ignore_ascii_case("Series"))
                    .unwrap_or(false);
                if is_series {
                    let seasons = jf
                        .fetch_typed_show_seasons(&url, &uid, &details.id, &tok)
                        .await
                        .unwrap_or_default();
                    let first_season_id = seasons.first().map(|s| s.id.clone());
                    let episodes = if let Some(sid) = first_season_id.as_deref() {
                        jf.fetch_typed_season_episodes(&url, &uid, &details.id, sid, &tok)
                            .await
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    anyhow::Ok((details, seasons, first_season_id, episodes))
                } else {
                    anyhow::Ok((details, Vec::new(), None, Vec::new()))
                }
            })
            .await;

            let _ = this.update(cx, |state, cx| {
                state.details_loading = false;
                if let Ok((details, seasons, first_sid, episodes)) = fetched {
                    if state
                        .selected_media_for_details
                        .as_ref()
                        .map(|m| m.id == target_id)
                        .unwrap_or(false)
                    {
                        if let Some(first_src) = details.media_sources.as_ref().and_then(|s| s.first())
                        {
                            state.selected_media_source_id = Some(first_src.id.clone());
                        }
                        state.selected_media_for_details = Some(details.clone());
                        state.details_seasons = seasons;
                        state.selected_season_id = first_sid;
                        state.details_episodes = episodes;
                        // Preselect ranked audio/subtitle for details UI
                        let tracks = details
                            .media_sources
                            .as_ref()
                            .and_then(|srcs| {
                                state
                                    .selected_media_source_id
                                    .as_deref()
                                    .and_then(|sid| srcs.iter().find(|s| s.id == sid))
                                    .or_else(|| srcs.first())
                            })
                            .map(|s| s.media_streams.as_slice())
                            .or(details.media_streams.as_deref())
                            .unwrap_or(&[]);

                        let ranked = audio_ranker::score_and_rank_audio_tracks(
                            &details,
                            tracks,
                            &state.media_prefs.preferred_audio_language,
                        );
                        state.selected_audio_stream_index = ranked.first().map(|r| r.track.index);
                        let sel_audio_lang = ranked
                            .first()
                            .and_then(|r| r.track.language.as_deref());
                        let sub_idx = audio_ranker::select_preferred_subtitle_track(
                            tracks,
                            &state.media_prefs.default_subtitle_mode,
                            &state.media_prefs.preferred_subtitle_language,
                            sel_audio_lang,
                        );
                        state.selected_subtitle_stream_index = Some(sub_idx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn select_season(&mut self, series_id: String, season_id: String, cx: &mut Context<Self>) {
        self.selected_season_id = Some(season_id.clone());
        self.details_episodes_loading = true;
        cx.notify();

        let Some(sess) = self.active_session.clone() else {
            return;
        };
        let jf = self.jellyfin.clone();
        let url = sess.server_url;
        let uid = sess.user_id;
        let tok = sess.token;

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let eps = crate::tokio_rt::run_tokio(async move {
                jf.fetch_typed_season_episodes(&url, &uid, &series_id, &season_id, &tok)
                    .await
            })
            .await;

            let _ = this.update(cx, |state, cx| {
                state.details_episodes_loading = false;
                if let Ok(list) = eps {
                    state.details_episodes = list;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn close_details(&mut self, cx: &mut Context<Self>) {
        self.selected_media_for_details = None;
        self.details_more_menu_open = false;
        cx.notify();
    }

    pub fn toggle_watched(&mut self, item: MediaItem, cx: &mut Context<Self>) {
        let Some(sess) = self.active_session.clone() else {
            return;
        };
        let next_played = !item.is_played.unwrap_or(false);
        self.apply_watched_locally(&item.id, next_played);
        cx.notify();

        let jf = self.jellyfin.clone();
        let url = sess.server_url;
        let uid = sess.user_id;
        let tok = sess.token;
        let item_id = item.id.clone();

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let res = crate::tokio_rt::run_tokio(async move {
                if next_played {
                    jf.mark_played(&url, &uid, &item_id, &tok).await
                } else {
                    jf.mark_unplayed(&url, &uid, &item_id, &tok).await
                }
            })
            .await;

            let _ = this.update(cx, |state, cx| {
                if let Err(e) = res {
                    state.apply_watched_locally(&item.id, !next_played);
                    state.show_toast(format!("Failed to update watched state: {}", e), true, cx);
                } else {
                    state.show_toast(
                        if next_played {
                            format!("Marked \"{}\" as watched", item.title)
                        } else {
                            format!("Marked \"{}\" as unwatched", item.title)
                        },
                        false,
                        cx,
                    );
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn toggle_favorite(&mut self, item: MediaItem, cx: &mut Context<Self>) {
        let Some(sess) = self.active_session.clone() else {
            return;
        };
        let next_fav = !item.is_favorite.unwrap_or(false);
        self.apply_favorite_locally(&item.id, next_fav);
        cx.notify();

        let jf = self.jellyfin.clone();
        let url = sess.server_url;
        let uid = sess.user_id;
        let tok = sess.token;
        let item_id = item.id.clone();

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let res = crate::tokio_rt::run_tokio(async move {
                jf.set_favorite(&url, &uid, &item_id, next_fav, &tok).await
            })
            .await;

            let _ = this.update(cx, |state, cx| {
                if let Err(e) = res {
                    state.apply_favorite_locally(&item.id, !next_fav);
                    state.show_toast(format!("Failed to toggle favorite: {}", e), true, cx);
                } else {
                    state.show_toast(
                        if next_fav {
                            format!("Added \"{}\" to favorites", item.title)
                        } else {
                            format!("Removed \"{}\" from favorites", item.title)
                        },
                        false,
                        cx,
                    );
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_watched_locally(&mut self, item_id: &str, is_played: bool) {
        let update_vec = |items: &mut Vec<MediaItem>| {
            for m in items.iter_mut() {
                if m.id == item_id {
                    m.is_played = Some(is_played);
                    if is_played {
                        m.playback_position_seconds = Some(0);
                    }
                }
            }
        };
        update_vec(&mut self.continue_watching);
        if is_played {
            self.continue_watching.retain(|m| m.id != item_id);
        }
        update_vec(&mut self.next_up_shows);
        update_vec(&mut self.recently_added);
        update_vec(&mut self.recently_added_movies);
        update_vec(&mut self.recently_added_shows);
        update_vec(&mut self.movies_catalog);
        update_vec(&mut self.shows_catalog);
        update_vec(&mut self.youtube_catalog);
        update_vec(&mut self.hero_items);
        update_vec(&mut self.details_episodes);
        for s in self.details_seasons.iter_mut() {
            if s.id == item_id {
                s.is_played = Some(is_played);
            }
        }
        if let Some(d) = self.selected_media_for_details.as_mut() {
            if d.id == item_id {
                d.is_played = Some(is_played);
            }
        }
    }

    fn apply_favorite_locally(&mut self, item_id: &str, is_favorite: bool) {
        let update_vec = |items: &mut Vec<MediaItem>| {
            for m in items.iter_mut() {
                if m.id == item_id {
                    m.is_favorite = Some(is_favorite);
                }
            }
        };
        update_vec(&mut self.continue_watching);
        update_vec(&mut self.next_up_shows);
        update_vec(&mut self.recently_added);
        update_vec(&mut self.recently_added_movies);
        update_vec(&mut self.recently_added_shows);
        update_vec(&mut self.movies_catalog);
        update_vec(&mut self.shows_catalog);
        update_vec(&mut self.youtube_catalog);
        update_vec(&mut self.hero_items);
        update_vec(&mut self.details_episodes);
        if let Some(d) = self.selected_media_for_details.as_mut() {
            if d.id == item_id {
                d.is_favorite = Some(is_favorite);
            }
        }
    }

    pub fn play_item(
        &mut self,
        item: MediaItem,
        source_override: Option<String>,
        audio_override: Option<i32>,
        subtitle_override: Option<Option<i32>>,
        resume: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(sess) = self.active_session.clone() else {
            self.show_toast("Connect to a server first", true, cx);
            return;
        };
        let is_series = item
            .media_type
            .as_deref()
            .map(|t| t.eq_ignore_ascii_case("Series"))
            .unwrap_or(false);

        if is_series {
            let jf = self.jellyfin.clone();
            let url = sess.server_url.clone();
            let uid = sess.user_id.clone();
            let tok = sess.token.clone();
            let series_id = item.id.clone();
            let prefs = self.media_prefs.clone();
            let mpv_cfg = self.mpv_settings.clone();

            self.show_toast(format!("Finding next episode for {}...", item.title), false, cx);

            cx.spawn(async move |this: WeakEntity<Self>, cx| {
                let target_ep: anyhow::Result<MediaItem> = crate::tokio_rt::run_tokio(async move {
                    if let Ok(next_eps) = jf.fetch_next_up(&url, &uid, &tok).await {
                        if let Some(found) = next_eps
                            .into_iter()
                            .find(|e| e.series_id.as_deref() == Some(series_id.as_str()))
                        {
                            return Ok(found);
                        }
                    }
                    let all_eps = jf
                        .get_series_episodes(&url, &series_id, &uid, &tok)
                        .await?;
                    let normalized: Vec<MediaItem> = all_eps
                        .into_iter()
                        .filter_map(|e| serde_json::to_value(e).ok())
                        .map(|v| normalize_jellyfin_item(&v, &url, Some(&tok)))
                        .collect();
                    let first = normalized
                        .iter()
                        .find(|e| !e.is_played.unwrap_or(false))
                        .cloned()
                        .or_else(|| normalized.into_iter().next())
                        .ok_or_else(|| anyhow::anyhow!("No playable episodes found for series"))?;
                    Ok(first)
                })
                .await;

                let _ = this.update(cx, |state, cx| match target_ep {
                    Ok(ep) => {
                        state.spawn_mpv_for_item(ep, None, None, None, true, prefs, mpv_cfg, cx);
                    }
                    Err(e) => {
                        state.show_toast(format!("Playback error: {}", e), true, cx);
                    }
                });
            })
            .detach();
            return;
        }

        let prefs = self.media_prefs.clone();
        let mpv_cfg = self.mpv_settings.clone();
        self.spawn_mpv_for_item(
            item,
            source_override,
            audio_override,
            subtitle_override,
            resume,
            prefs,
            mpv_cfg,
            cx,
        );
    }

    fn spawn_mpv_for_item(
        &mut self,
        item: MediaItem,
        source_override: Option<String>,
        audio_override: Option<i32>,
        subtitle_override: Option<Option<i32>>,
        resume: bool,
        prefs: UserMediaPreferences,
        mpv_cfg: MpvEngineSettings,
        cx: &mut Context<Self>,
    ) {
        let Some(sess) = self.active_session.clone() else {
            return;
        };

        let is_audio = item
            .media_type
            .as_deref()
            .map(|t| t.eq_ignore_ascii_case("Audio"))
            .unwrap_or(false);

        let tracks: &[crate::backend::models::MediaStreamTrack] = item
            .media_sources
            .as_ref()
            .and_then(|srcs| {
                source_override
                    .as_deref()
                    .and_then(|sid| srcs.iter().find(|s| s.id == sid))
                    .or_else(|| srcs.first())
            })
            .map(|s| s.media_streams.as_slice())
            .or(item.media_streams.as_deref())
            .unwrap_or(&[]);

        let chosen_audio_idx = audio_override.or_else(|| {
            audio_ranker::score_and_rank_audio_tracks(&item, tracks, &prefs.preferred_audio_language)
                .first()
                .map(|r| r.track.index)
        });
        let chosen_audio_lang = chosen_audio_idx.and_then(|idx| {
            tracks
                .iter()
                .find(|t| t.index == idx)
                .and_then(|t| t.language.as_deref())
        });

        let chosen_sub_idx = match subtitle_override {
            Some(explicit) => explicit,
            None => audio_ranker::select_preferred_subtitle_track(
                tracks,
                &prefs.default_subtitle_mode,
                &prefs.preferred_subtitle_language,
                chosen_audio_lang,
            ),
        };

        // Map Jellyfin stream indices to MPV relative track IDs (1-based within type!)
        let aid_arg = chosen_audio_idx.map(|jf_idx| {
            let pos = tracks
                .iter()
                .filter(|t| t.stream_type.eq_ignore_ascii_case("Audio"))
                .position(|t| t.index == jf_idx)
                .map(|p| p + 1)
                .unwrap_or(1);
            pos.to_string()
        });

        let sid_arg = match chosen_sub_idx {
            Some(jf_idx) => Some(
                tracks
                    .iter()
                    .filter(|t| t.stream_type.eq_ignore_ascii_case("Subtitle"))
                    .position(|t| t.index == jf_idx)
                    .map(|p| (p + 1).to_string())
                    .unwrap_or_else(|| "1".to_string()),
            ),
            None => Some("no".to_string()),
        };

        let alang_arg = if aid_arg.is_none() {
            let arg = audio_ranker::get_mpv_audio_lang_arg(&prefs.preferred_audio_language);
            if arg.is_empty() {
                None
            } else {
                Some(arg.to_string())
            }
        } else {
            None
        };

        let stream_url = if is_audio {
            format!(
                "{}/Audio/{}/stream?Static=true&api_key={}",
                normalize_server_url(&sess.server_url),
                item.id,
                sess.token
            )
        } else {
            build_stream_url(
                &sess.server_url,
                &item.id,
                source_override.as_deref(),
                &sess.token,
            )
        };

        let start_secs = if resume {
            item.playback_position_seconds.filter(|&s| s > 5).map(|s| s as u64)
        } else {
            None
        };

        let title = if let (Some(series), Some(sn), Some(en)) =
            (&item.series_title, item.season_number, item.episode_number)
        {
            format!("{} — S{:02}E{:02}: {}", series, sn, en, item.title)
        } else {
            item.title.clone()
        };

        let jf = self.jellyfin.clone();
        let url = sess.server_url;
        let tok = sess.token.clone();
        let tok_report = sess.token;
        let item_id = item.id.clone();

        self.show_toast(format!("Launching MPV for \"{}\"", title), false, cx);

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let spawn_res = cx
                .background_executor()
                .spawn({
                    let title = title.clone();
                    async move {
                        mpv_runner::spawn_mpv(
                            &stream_url,
                            &title,
                            start_secs,
                            Some(&mpv_cfg.hwdec),
                            Some(&tok),
                            aid_arg.as_deref(),
                            sid_arg.as_deref(),
                            alang_arg.as_deref(),
                            Some(&prefs.preferred_subtitle_language),
                            Some(&mpv_cfg.cache_size),
                            Some(mpv_cfg.audio_passthrough),
                        )
                    }
                })
                .await;

            match spawn_res {
                Ok(_) => {
                    crate::tokio_rt::run_tokio(async move {
                        let _ = jf.report_playback_start(&url, &item_id, &tok_report).await;
                    })
                    .await;
                }
                Err(err) => {
                    let _ = this.update(cx, |state, cx| {
                        state.show_toast(err, true, cx);
                    });
                }
            }
        })
        .detach();
    }

    pub fn refresh_metadata_for(&mut self, item: MediaItem, cx: &mut Context<Self>) {
        let Some(sess) = self.active_session.clone() else {
            return;
        };
        let jf = self.jellyfin.clone();
        let url = sess.server_url;
        let tok = sess.token;
        let item_id = item.id.clone();
        let title = item.title.clone();
        self.show_toast(format!("Refreshing metadata for \"{}\"...", title), false, cx);

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let res = crate::tokio_rt::run_tokio(async move {
                jf.refresh_metadata(&url, &item_id, &tok).await
            })
            .await;
            let _ = this.update(cx, |state, cx| {
                match res {
                    Ok(_) => state.show_toast(
                        format!("Metadata refresh queued for \"{}\"", title),
                        false,
                        cx,
                    ),
                    Err(e) => state.show_toast(format!("Refresh failed: {}", e), true, cx),
                }
            });
        })
        .detach();
    }

    pub fn trigger_library_scan(&mut self, cx: &mut Context<Self>) {
        let Some(sess) = self.active_session.clone() else {
            return;
        };
        let jf = self.jellyfin.clone();
        let url = sess.server_url;
        let tok = sess.token;

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let res = crate::tokio_rt::run_tokio(async move {
                jf.refresh_library(&url, &tok).await
            })
            .await;
            let _ = this.update(cx, |state, cx| match res {
                Ok(_) => state.show_toast("Library scan started on server", false, cx),
                Err(e) => state.show_toast(format!("Scan failed: {}", e), true, cx),
            });
        })
        .detach();
    }
}

pub fn build_hero_spotlight(
    recent: &[MediaItem],
    movies: &[MediaItem],
    shows: &[MediaItem],
    seed: u64,
) -> Vec<MediaItem> {
    let mut seen = HashSet::new();
    let mut pool = Vec::new();
    for item in recent.iter().chain(movies.iter()).chain(shows.iter()) {
        if item.is_played.unwrap_or(false) {
            continue;
        }
        if item.backdrop_url.is_empty() {
            continue;
        }
        if seen.insert(item.id.clone()) {
            pool.push(item.clone());
        }
    }

    // Prefer items whose backdrop differs from poster (genuine wide art)
    pool.sort_by_key(|m| {
        if m.backdrop_url != m.poster_url {
            0
        } else {
            1
        }
    });

    // Deterministic XorShift64 shuffle within tiers so each launch looks fresh but doesn't thrash
    let split_idx = pool
        .partition_point(|m| m.backdrop_url != m.poster_url);
    shuffle_slice_deterministic(&mut pool[..split_idx], seed);
    shuffle_slice_deterministic(&mut pool[split_idx..], seed ^ 0x9E3779B97F4A7C15);

    pool.into_iter().take(10).collect()
}

fn shuffle_slice_deterministic<T>(slice: &mut [T], seed: u64) {
    let n = slice.len();
    if n <= 1 {
        return;
    }
    let mut state = seed | 1;
    for i in (1..n).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let j = (state as usize) % (i + 1);
        slice.swap(i, j);
    }
}

pub fn filter_and_sort_catalog(
    items: &[MediaItem],
    filter: CatalogFilterMode,
    sort: CatalogSortBy,
    genre: Option<&str>,
    query: &str,
) -> Vec<MediaItem> {
    let q = query.trim().to_lowercase();
    let mut out: Vec<MediaItem> = items
        .iter()
        .filter(|m| match filter {
            CatalogFilterMode::All => true,
            CatalogFilterMode::Unwatched => !m.is_played.unwrap_or(false),
            CatalogFilterMode::Favorites => m.is_favorite.unwrap_or(false),
        })
        .filter(|m| {
            if let Some(g) = genre {
                m.genres.iter().any(|mg| mg.eq_ignore_ascii_case(g))
            } else {
                true
            }
        })
        .filter(|m| {
            if q.is_empty() {
                true
            } else {
                m.title.to_lowercase().contains(&q)
                    || m.genres.iter().any(|g| g.to_lowercase().contains(&q))
                    || m.series_title
                        .as_deref()
                        .map(|s| s.to_lowercase().contains(&q))
                        .unwrap_or(false)
            }
        })
        .cloned()
        .collect();

    match sort {
        CatalogSortBy::TitleAsc => {
            out.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
        }
        CatalogSortBy::TitleDesc => {
            out.sort_by(|a, b| b.title.to_lowercase().cmp(&a.title.to_lowercase()));
        }
        CatalogSortBy::RatingDesc => {
            out.sort_by(|a, b| {
                b.community_rating
                    .unwrap_or(0.0)
                    .partial_cmp(&a.community_rating.unwrap_or(0.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        CatalogSortBy::YearDesc => {
            out.sort_by(|a, b| b.year.cmp(&a.year));
        }
        CatalogSortBy::YearAsc => {
            out.sort_by(|a, b| a.year.cmp(&b.year));
        }
        CatalogSortBy::DurationDesc => {
            out.sort_by(|a, b| b.duration_minutes.cmp(&a.duration_minutes));
        }
    }

    out
}

pub fn collect_sorted_genres(items: &[MediaItem]) -> Vec<String> {
    let mut set = HashSet::new();
    for m in items {
        for g in &m.genres {
            if !g.trim().is_empty() {
                set.insert(g.clone());
            }
        }
    }
    let mut list: Vec<String> = set.into_iter().collect();
    list.sort();
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_item(id: &str, title: &str, year: i32, played: bool, fav: bool, rating: Option<f32>) -> MediaItem {
        MediaItem {
            id: id.into(),
            title: title.into(),
            series_title: None,
            series_id: None,
            season_id: None,
            season_number: None,
            episode_number: None,
            album_artist: None,
            year,
            rating: "NR".into(),
            resolution: "1080p".into(),
            audio_codec: "AAC".into(),
            duration_minutes: 90 + year as i64 - 2000,
            playback_position_seconds: None,
            total_duration_seconds: Some(5400),
            overview: String::new(),
            tagline: None,
            original_title: None,
            genres: vec!["Action".into()],
            backdrop_url: format!("http://example/{}_bd", id),
            poster_url: format!("http://example/{}_p", id),
            thumb_url: None,
            logo_url: None,
            parent_thumb_item_id: None,
            parent_thumb_image_tag: None,
            is_played: Some(played),
            is_favorite: Some(fav),
            direct_play_supported: true,
            media_type: Some("Movie".into()),
            stream_url: None,
            media_sources: None,
            media_streams: None,
            people: None,
            community_rating: rating,
            official_rating: None,
            production_locations: None,
            date_created: None,
            album: None,
            album_id: None,
            artists: None,
            child_count: None,
        }
    }

    #[test]
    fn catalog_filter_and_sort_works() {
        let items = vec![
            sample_item("1", "Zebra", 2020, true, false, Some(7.0)),
            sample_item("2", "Alpha", 2024, false, true, Some(9.2)),
            sample_item("3", "Middle", 2022, false, false, Some(8.1)),
        ];
        let unwatched = filter_and_sort_catalog(&items, CatalogFilterMode::Unwatched, CatalogSortBy::RatingDesc, None, "");
        assert_eq!(unwatched.len(), 2);
        assert_eq!(unwatched[0].id, "2");
        assert_eq!(unwatched[1].id, "3");

        let favs = filter_and_sort_catalog(&items, CatalogFilterMode::Favorites, CatalogSortBy::TitleAsc, Some("Action"), "alp");
        assert_eq!(favs.len(), 1);
        assert_eq!(favs[0].id, "2");
    }

    #[test]
    fn hero_spotlight_excludes_watched_and_caps_at_ten() {
        let mut list = Vec::new();
        for i in 0..15 {
            list.push(sample_item(&i.to_string(), &format!("M{}", i), 2024, i % 5 == 0, false, None));
        }
        let hero = build_hero_spotlight(&list, &[], &[], 42);
        assert_eq!(hero.len(), 10);
        assert!(hero.iter().all(|m| !m.is_played.unwrap_or(false)));
    }
}

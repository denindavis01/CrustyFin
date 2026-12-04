#![allow(dead_code)]

use gpui::{AppContext, Context, Entity, Pixels, Point, Subscription, WeakEntity};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::backend::{
    audio_ranker,
    cache::{CacheManager, default_cache_dir},
    inbuilt_player::{InbuiltMpvPlayer, InbuiltPlaybackRequest},
    jellyfin::JellyfinService,
    models::{
        HomeSectionKind, JellyfinPublicUser, JellyfinServer, JellyfinSession, LibraryView,
        MediaItem, MpvEngineSettings, MusicArtist, MusicGenreItem, PlaybackEngineMode,
        SeasonItem, SubtitleStyleSettings, UiScaleMode, UserHomePreferences, UserMediaPreferences,
    },
    mpv_runner,
    normalizer::{
        is_probable_local_url, normalize_jellyfin_item, normalize_server_url,
        server_host_label, server_urls_equal, set_client_device_id,
    },
};
use crate::ui::components::inbuilt_player_view::{
    InbuiltPlaybackSession, InbuiltPlayerView, PlaybackReportTracker,
};
use crate::ui::widgets::text_input::TextInputMenuRequest;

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
    ProfileSwitcher {
        initial_tab_servers: bool,
        initial_server_url: Option<String>,
    },
    Settings(SettingsTab),
    QuickSearch,
    ServerDashboard,
    EditImages {
        item_id: String,
        item_name: String,
        item_type: Option<String>,
    },
    EditMetadata {
        item_id: String,
        item_name: String,
        item_type: Option<String>,
        initial_identify: bool,
    },
    MediaInfo(String), // item_id
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Servers,
    HomeLayout,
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
    pub subtitle_settings: SubtitleStyleSettings,
    pub home_prefs: UserHomePreferences,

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
    pub details_show_season_posters: bool,
    pub details_season_dropdown_open: bool,
    pub details_episode_search: String,
    pub details_episodes_unwatched_only: bool,
    pub details_episode_chunk: Option<usize>,

    // Home / Catalog state
    pub content_generation: u64,
    pub launch_seed: u64,
    pub is_loading_content: bool,
    pub hero_items: Vec<MediaItem>,
    pub hero_index: usize,
    pub prev_hero_index: Option<usize>,
    pub hero_transition_epoch: u64,
    pub hero_elapsed_ms: u64,
    pub hero_anim_start_ms: u64,
    pub hero_resume_epoch: u64,
    pub hero_hover_mask: u8,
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

    // Overlay / Modal / Player / Toast state
    pub active_modal: Option<ActiveModal>,
    pub context_menu: Option<ContextMenuState>,
    pub text_input_menu: Option<TextInputMenuRequest>,
    pub active_inbuilt_player: Option<Entity<InbuiltPlayerView>>,
    pub active_pip_window: Option<gpui::AnyWindowHandle>,
    pub active_pip_session: Option<InbuiltPlaybackSession>,
    pub pip_release_sub: Option<Subscription>,
    pub main_window_handle: Option<gpui::AnyWindowHandle>,
    pub season_scroll_epoch: u64,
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
        let client_dev_id = cache.get_or_create_device_id();
        set_client_device_id(&client_dev_id);
        let jellyfin = Arc::new(JellyfinService::new());

        let saved_servers = cache.get_saved_servers().unwrap_or_default();
        let saved_profiles = cache.get_saved_profiles().unwrap_or_default();
        let active_session = cache.get_active_session();
        let (media_prefs, home_prefs) = if let Some(sess) = active_session.as_ref() {
            (
                cache.get_user_media_prefs(&sess.server_url, &sess.user_id),
                cache.get_user_home_prefs(&sess.server_url, &sess.user_id),
            )
        } else {
            (cache.get_media_prefs(), UserHomePreferences::default())
        };
        let mpv_settings = cache.get_mpv_settings();
        let subtitle_settings = cache.get_subtitle_settings();

        let launch_seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0xCAFEBABE);

        let initial_modal = if saved_servers.is_empty() {
            Some(ActiveModal::StartupWizard)
        } else if active_session.is_none() {
            Some(ActiveModal::ProfileSwitcher {
                initial_tab_servers: true,
                initial_server_url: None,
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
            subtitle_settings,
            home_prefs,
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
            details_show_season_posters: false,
            details_season_dropdown_open: false,
            details_episode_search: String::new(),
            details_episodes_unwatched_only: false,
            details_episode_chunk: None,
            content_generation: 0,
            launch_seed,
            is_loading_content: false,
            hero_items: Vec::new(),
            hero_index: 0,
            prev_hero_index: None,
            hero_transition_epoch: 0,
            hero_elapsed_ms: 0,
            hero_anim_start_ms: 0,
            hero_resume_epoch: 0,
            hero_hover_mask: 0,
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
            text_input_menu: None,
            active_inbuilt_player: None,
            active_pip_window: None,
            active_pip_session: None,
            pip_release_sub: None,
            main_window_handle: None,
            season_scroll_epoch: 0,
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

        // Start Hero auto-advance timer (50ms tick ensures smooth transitions without end-of-slide stall)
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                let ok = this.update(cx, |state, cx| {
                    if state.tick_hero_auto_advance(50) {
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
        let req_gen = self.content_generation;
        let jf = self.jellyfin.clone();
        let cache = self.cache.clone();
        let (local_ep, remote_ep) = self.endpoints_for_session(&session);

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let resolved_ep = {
                let jf = jf.clone();
                let l = local_ep.clone();
                let r = remote_ep.clone();
                crate::tokio_rt::run_tokio(async move {
                    jf.resolve_best_endpoint(l.as_deref(), r.as_deref()).await
                })
            }
            .await;

            match resolved_ep {
                Ok(ep) => {
                    let tok = session.token.clone();
                    let active_url = ep.url.clone();
                    let auth_res = {
                        let jf = jf.clone();
                        let u = active_url.clone();
                        crate::tokio_rt::run_tokio(async move {
                            jf.validate_session(&u, &tok).await
                        })
                    }
                    .await;

                    let _ = this.update(cx, |state, cx| {
                        if state.content_generation != req_gen {
                            return;
                        }
                        state.is_initializing = false;
                        state.server_online = true;
                        state.server_ping_ms = Some(ep.ping_ms);
                        state.server_version = Some(ep.info.version.clone());
                        let _ = cache.update_server_ping(&active_url, ep.ping_ms, &ep.info.version);

                        match auth_res {
                            Ok(Some(user)) => {
                                state.session_auth_failed = false;
                                let mut updated = session.clone();
                                updated.server_url = active_url.clone();
                                updated.local_url = local_ep.clone().or(updated.local_url);
                                updated.remote_url = remote_ep.clone().or(updated.remote_url);
                                if updated.server_id.is_none() && !ep.info.id.is_empty() {
                                    updated.server_id = Some(ep.info.id.clone());
                                }
                                if updated.server_name.is_none() && !ep.info.server_name.is_empty() {
                                    updated.server_name = Some(ep.info.server_name.clone());
                                }
                                if user.primary_image_tag.is_some() {
                                    updated.primary_image_tag = user.primary_image_tag.clone();
                                }
                                let upsert_srv = JellyfinServer {
                                    id: updated
                                        .server_id
                                        .clone()
                                        .unwrap_or_else(|| active_url.clone()),
                                    name: updated
                                        .server_name
                                        .clone()
                                        .unwrap_or_else(|| ep.info.server_name.clone()),
                                    url: active_url.clone(),
                                    local_url: updated.local_url.clone(),
                                    remote_url: updated.remote_url.clone(),
                                    last_connected: Some(chrono::Utc::now().to_rfc3339()),
                                    last_user_id: Some(updated.user_id.clone()),
                                    last_username: Some(updated.username.clone()),
                                    ping_ms: Some(ep.ping_ms),
                                    version: Some(ep.info.version.clone()),
                                };
                                if let Ok(saved) = cache.upsert_server_endpoints(
                                    &upsert_srv,
                                    updated.server_id.as_deref(),
                                    true,
                                ) {
                                    updated.server_name = Some(saved.name);
                                    updated.local_url = saved.local_url;
                                    updated.remote_url = saved.remote_url;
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
                                state.active_session = Some(updated.clone());
                                state.media_prefs =
                                    cache.get_user_media_prefs(&updated.server_url, &updated.user_id);
                                state.home_prefs =
                                    cache.get_user_home_prefs(&updated.server_url, &updated.user_id);
                                state.persist_from_cache();
                                state.load_content(cx);
                            }
                            Ok(None) => {
                                state.session_auth_failed = true;
                            }
                            Err(e) => {
                                state.server_online = false;
                                state.show_toast(format!("Server unreachable: {:#}", e), true, cx);
                            }
                        }
                        cx.notify();
                    });
                }
                Err(e) => {
                    let _ = this.update(cx, |state, cx| {
                        if state.content_generation != req_gen {
                            return;
                        }
                        state.is_initializing = false;
                        state.server_online = false;
                        state.show_toast(format!("{:#}", e), true, cx);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    pub fn endpoints_for_session(&self, session: &JellyfinSession) -> (Option<String>, Option<String>) {
        if let Some(srv) = self.saved_servers.iter().find(|s| s.matches_url(&session.server_url)) {
            let (mut l, mut r) = srv.normalized_endpoints();
            let active = normalize_server_url(&session.server_url);
            if !active.is_empty() && !srv.matches_url(&active) {
                if is_probable_local_url(&active) && l.is_none() {
                    l = Some(active);
                } else if r.is_none() {
                    r = Some(active);
                }
            }
            return (l, r);
        }
        let mut temp = JellyfinServer {
            id: session.server_id.clone().unwrap_or_default(),
            name: session.server_name.clone().unwrap_or_default(),
            url: session.server_url.clone(),
            local_url: session.local_url.clone(),
            remote_url: session.remote_url.clone(),
            last_connected: None,
            last_user_id: None,
            last_username: None,
            ping_ms: None,
            version: None,
        };
        if temp.local_url.is_none() && temp.remote_url.is_none() {
            let clean = normalize_server_url(&temp.url);
            if is_probable_local_url(&clean) {
                temp.local_url = Some(clean);
            } else if !clean.is_empty() {
                temp.remote_url = Some(clean);
            }
        }
        temp.normalized_endpoints()
    }

    pub fn open_profile_switcher(
        &mut self,
        initial_tab_servers: bool,
        initial_server_url: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.active_modal = Some(ActiveModal::ProfileSwitcher {
            initial_tab_servers,
            initial_server_url,
        });
        cx.notify();
    }

    pub fn preferred_profile_for_server(&self, server: &JellyfinServer) -> Option<JellyfinSession> {
        let candidates: Vec<&JellyfinSession> = self
            .saved_profiles
            .iter()
            .filter(|p| server.matches_url(&p.server_url))
            .collect();
        if candidates.is_empty() {
            return None;
        }
        if let Some(active) = self.active_session.as_ref() {
            if let Some(m) = candidates
                .iter()
                .find(|p| p.username.eq_ignore_ascii_case(&active.username))
            {
                return Some((*m).clone());
            }
        }
        if let Some(uid) = server.last_user_id.as_deref() {
            if let Some(m) = candidates.iter().find(|p| p.user_id == uid) {
                return Some((*m).clone());
            }
        }
        if let Some(uname) = server.last_username.as_deref() {
            if let Some(m) = candidates
                .iter()
                .find(|p| p.username.eq_ignore_ascii_case(uname))
            {
                return Some((*m).clone());
            }
        }
        Some(candidates[0].clone())
    }

    pub fn server_display_label(&self, server: &JellyfinServer) -> String {
        let duplicate_name = self
            .saved_servers
            .iter()
            .filter(|s| s.name.eq_ignore_ascii_case(&server.name))
            .count()
            > 1;
        if duplicate_name {
            let host = server_host_label(&server.url);
            if !host.is_empty() {
                return format!("{} ({})", server.name, host);
            }
        }
        server.name.clone()
    }

    pub fn active_server_display_label(&self) -> String {
        if let Some(sess) = self.active_session.as_ref() {
            if let Some(srv) = self
                .saved_servers
                .iter()
                .find(|s| s.matches_url(&sess.server_url))
            {
                let base = self.server_display_label(srv);
                if srv.has_dual_endpoints() {
                    let clean_base = base
                        .strip_suffix(" (Local)")
                        .or_else(|| base.strip_suffix(" (Remote)"))
                        .or_else(|| base.strip_suffix(" (local)"))
                        .or_else(|| base.strip_suffix(" (remote)"))
                        .unwrap_or(&base);
                    let route = if srv.is_endpoint_local(&sess.server_url) {
                        "Local"
                    } else {
                        "Remote"
                    };
                    return format!("{} · {}", clean_base, route);
                }
                return base;
            }
            let name = sess
                .server_name
                .clone()
                .unwrap_or_else(|| "Jellyfin".to_string());
            let duplicate_name = self
                .saved_servers
                .iter()
                .any(|s| !s.matches_url(&sess.server_url) && s.name.eq_ignore_ascii_case(&name));
            if duplicate_name {
                let host = server_host_label(&sess.server_url);
                if !host.is_empty() {
                    return format!("{} ({})", name, host);
                }
            }
            return name;
        }
        self.saved_servers
            .first()
            .map(|s| self.server_display_label(s))
            .unwrap_or_else(|| "Jellyfin".to_string())
    }

    pub fn clear_server_session_content(&mut self) {
        self.public_users_cache.clear();
        self.library_views.clear();
        self.hero_items.clear();
        self.hero_index = 0;
        self.prev_hero_index = None;
        self.hero_transition_epoch = 0;
        self.hero_elapsed_ms = 0;
        self.hero_anim_start_ms = 0;
        self.hero_resume_epoch = 0;
        self.hero_hover_mask = 0;
        self.hero_hovered = false;
        self.continue_watching.clear();
        self.next_up_shows.clear();
        self.recently_added.clear();
        self.recently_added_movies.clear();
        self.recently_added_shows.clear();
        self.movies_catalog.clear();
        self.shows_catalog.clear();
        self.youtube_catalog.clear();
        self.playlists_catalog.clear();
        self.playlists_loading = false;
        self.movies_filter = CatalogFilterMode::All;
        self.movies_genre = None;
        self.movies_search.clear();
        self.shows_filter = CatalogFilterMode::All;
        self.shows_genre = None;
        self.shows_search.clear();
        self.youtube_search.clear();
        self.music_albums.clear();
        self.music_suggestions.clear();
        self.music_artists.clear();
        self.music_album_artists.clear();
        self.music_playlists.clear();
        self.music_songs.clear();
        self.music_genres.clear();
        self.music_collections.clear();
        self.music_loading = false;
        self.music_search.clear();
        self.music_drill_title = None;
        self.music_drill_subtitle = None;
        self.music_drill_items.clear();
        self.music_view_popover_open = false;
        self.selected_media_for_details = None;
        self.details_loading = false;
        self.details_seasons.clear();
        self.selected_season_id = None;
        self.details_episodes.clear();
        self.details_episodes_loading = false;
        self.selected_media_source_id = None;
        self.selected_audio_stream_index = None;
        self.selected_subtitle_stream_index = None;
        self.details_more_menu_open = false;
        self.context_menu = None;
        self.recent_scroll_offset = 0.0;
    }

    pub fn activate_session(&mut self, session: JellyfinSession, cx: &mut Context<Self>) {
        self.content_generation = self.content_generation.wrapping_add(1);
        let clean_url = normalize_server_url(&session.server_url);
        let switching_endpoint = self
            .active_session
            .as_ref()
            .map(|prev| !server_urls_equal(&prev.server_url, &clean_url))
            .unwrap_or(true);

        let mut norm_session = session;
        norm_session.server_url = clean_url.clone();
        if let Some(existing_srv) = self.saved_servers.iter().find(|s| s.matches_url(&clean_url)) {
            let (l, r) = existing_srv.normalized_endpoints();
            if norm_session.local_url.is_none() {
                norm_session.local_url = l;
            }
            if norm_session.remote_url.is_none() {
                norm_session.remote_url = r;
            }
        }

        if switching_endpoint {
            self.server_ping_ms = None;
            self.server_version = None;
        }

        let now_iso = chrono::Utc::now().to_rfc3339();
        let candidate_server = JellyfinServer {
            id: norm_session
                .server_id
                .clone()
                .unwrap_or_else(|| clean_url.clone()),
            name: norm_session
                .server_name
                .clone()
                .unwrap_or_else(|| "Jellyfin Server".to_string()),
            url: clean_url.clone(),
            local_url: norm_session.local_url.clone(),
            remote_url: norm_session.remote_url.clone(),
            last_connected: Some(now_iso),
            last_user_id: Some(norm_session.user_id.clone()),
            last_username: Some(norm_session.username.clone()),
            ping_ms: None,
            version: None,
        };
        if let Ok(saved_server) = self.cache.upsert_server_endpoints(
            &candidate_server,
            norm_session.server_id.as_deref(),
            true,
        ) {
            norm_session.server_name = Some(saved_server.name);
            norm_session.local_url = saved_server.local_url;
            norm_session.remote_url = saved_server.remote_url;
            if self.server_version.is_none() {
                self.server_version = saved_server.version;
            }
        }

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

        self.clear_server_session_content();
        self.active_session = Some(norm_session.clone());
        self.session_auth_failed = false;
        self.server_online = true;
        self.media_prefs = self
            .cache
            .get_user_media_prefs(&norm_session.server_url, &norm_session.user_id);
        self.home_prefs = self
            .cache
            .get_user_home_prefs(&norm_session.server_url, &norm_session.user_id);
        self.active_view_id = "home".to_string();
        self.active_modal = None;
        self.persist_from_cache();
        self.load_content(cx);
        cx.notify();
    }

    pub fn sign_out(&mut self, cx: &mut Context<Self>) {
        self.content_generation = self.content_generation.wrapping_add(1);
        self.pip_release_sub = None;
        if let Some(prev_player) = self.active_inbuilt_player.take() {
            if let Some((prev_sess, pos)) = prev_player.update(cx, |v, cx| v.close_from_state(cx)) {
                self.report_session_stopped(&prev_sess, pos);
            }
        }
        if let Some(prev_pip) = self.active_pip_session.take() {
            prev_pip.player.shutdown();
        }
        if let Some(prev_win) = self.active_pip_window.take() {
            cx.defer(move |app| {
                let _ = prev_win.update(app, |_, win, _| {
                    win.remove_window();
                });
            });
        }
        if let Some(sess) = &self.active_session {
            let jf = self.jellyfin.clone();
            let u = sess.server_url.clone();
            let t = sess.token.clone();
            cx.spawn(async move |_: WeakEntity<Self>, _cx| {
                let _ = crate::tokio_rt::run_tokio(async move { jf.logout_session(&u, &t).await })
                    .await;
            })
            .detach();
            let _ = self
                .cache
                .delete_profile(Some(&sess.server_url), &sess.user_id);
        }
        let _ = self.cache.set_active_session(None);
        self.active_session = None;
        self.session_auth_failed = false;
        self.server_ping_ms = None;
        self.server_version = None;
        self.is_loading_content = false;
        self.clear_server_session_content();
        self.home_prefs = crate::backend::models::UserHomePreferences::default();
        self.persist_from_cache();
        if self.saved_servers.is_empty() {
            self.active_modal = Some(ActiveModal::StartupWizard);
            cx.notify();
        } else {
            self.open_profile_switcher(false, None, cx);
        }
    }

    pub fn load_content(&mut self, cx: &mut Context<Self>) {
        let Some(sess) = self.active_session.clone() else {
            return;
        };
        let req_gen = self.content_generation;
        self.is_loading_content = true;
        let jf = self.jellyfin.clone();
        let initial_url = sess.server_url.clone();
        let (local_ep, remote_ep) = self.endpoints_for_session(&sess);
        let uid = sess.user_id.clone();
        let tok = sess.token.clone();
        let seed = self.launch_seed;

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let result = crate::tokio_rt::run_tokio(async move {
                // Automatic mid-session Local <-> Remote failover: if current active URL is unreachable,
                // seamlessly resolve Local-first -> Remote HTTPS before loading content.
                let mut url = initial_url.clone();
                let initial_timeout = if is_probable_local_url(&url) {
                    Duration::from_millis(1400)
                } else {
                    Duration::from_secs(6)
                };
                if jf.ping_server_with_timeout(&url, initial_timeout).await.is_err() {
                    if let Ok(resolved) = jf
                        .resolve_best_endpoint(local_ep.as_deref(), remote_ep.as_deref())
                        .await
                    {
                        url = resolved.url;
                    }
                }

                let auth_fut = jf.validate_session(&url, &tok);
                let views_fut = jf.get_user_views(&url, &uid, &tok);
                let cw_fut = jf.fetch_continue_watching(&url, &uid, &tok);
                let next_fut = jf.fetch_next_up(&url, &uid, &tok);
                let rec_fut = jf.fetch_library_media(&url, &uid, &tok, None, Some("recently_added"), Some(32));
                let rec_m_fut = jf.fetch_library_media(&url, &uid, &tok, None, Some("recently_added_movies"), Some(24));
                let rec_s_fut = jf.fetch_library_media(&url, &uid, &tok, None, Some("recently_added_shows"), Some(24));
                let mov_fut = jf.fetch_library_media(&url, &uid, &tok, None, Some("movies"), Some(500));
                let shw_fut = jf.fetch_library_media(&url, &uid, &tok, None, Some("tvshows"), Some(500));
                let ping_fut = jf.ping_server(&url);

                let (auth_r, views_r, cw_r, next_r, rec_r, rec_m_r, rec_s_r, mov_r, shw_r, ping_r) = tokio::join!(
                    auth_fut, views_fut, cw_fut, next_fut, rec_fut, rec_m_fut, rec_s_fut, mov_fut, shw_fut, ping_fut
                );

                let views_err = views_r.as_ref().err().map(|e| format!("{:#}", e));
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
                    url,
                    matches!(auth_r, Ok(None)),
                    views_err,
                    views,
                    cw_r.unwrap_or_default(),
                    next_r.unwrap_or_default(),
                    rec_r.unwrap_or_default(),
                    rec_m_r.unwrap_or_default(),
                    rec_s_r.unwrap_or_default(),
                    mov_r.unwrap_or_default(),
                    shw_r.unwrap_or_default(),
                    youtube_items,
                    ping_r.map_err(|e| format!("{:#}", e)),
                )
            })
            .await;

            let _ = this.update(cx, |state, cx| {
                if state.content_generation != req_gen {
                    return;
                }
                let (
                    loaded_url,
                    auth_unauthorized,
                    views_err,
                    views,
                    cw,
                    next_up,
                    recent,
                    recent_m,
                    recent_s,
                    raw_movies,
                    shows,
                    youtube,
                    ping_res,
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
                let had_hero = !state.hero_items.is_empty();
                state.hero_items = build_hero_spotlight(
                    &state.recently_added,
                    &state.movies_catalog,
                    &state.shows_catalog,
                    seed,
                );
                if !had_hero && !state.hero_items.is_empty() {
                    state.hero_index = 0;
                    state.prev_hero_index = None;
                    state.hero_elapsed_ms = 0;
                    state.hero_anim_start_ms = 0;
                    state.hero_hover_mask = 0;
                    state.hero_hovered = false;
                    state.hero_resume_epoch = state.hero_resume_epoch.wrapping_add(1);
                } else if state.hero_index >= state.hero_items.len() {
                    state.hero_index = 0;
                }
                if state
                    .prev_hero_index
                    .map(|p| p >= state.hero_items.len())
                    .unwrap_or(false)
                {
                    state.prev_hero_index = None;
                }
                if auth_unauthorized {
                    state.session_auth_failed = true;
                }
                if !loaded_url.is_empty() {
                    if let Some(ref mut sess) = state.active_session {
                        if !server_urls_equal(&sess.server_url, &loaded_url) {
                            sess.server_url = loaded_url.clone();
                            let _ = state.cache.set_active_session(Some(sess));
                        }
                    }
                }
                match ping_res {
                    Ok((info, ms)) => {
                        state.server_online = true;
                        state.server_ping_ms = Some(ms);
                        state.server_version = Some(info.version.clone());
                        let _ = state.cache.update_server_ping(&loaded_url, ms, &info.version);
                        state.persist_from_cache();
                    }
                    Err(ping_err) => {
                        if state.library_views.is_empty() && state.movies_catalog.is_empty() && state.shows_catalog.is_empty() {
                            state.server_online = false;
                            state.server_ping_ms = None;
                            let detail = views_err.unwrap_or(ping_err);
                            state.show_toast(format!("Could not reach server: {}", detail), true, cx);
                        }
                    }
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
        let req_gen = self.content_generation;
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
                if state.content_generation != req_gen {
                    return;
                }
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
        let req_gen = self.content_generation;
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
                if state.content_generation != req_gen {
                    return;
                }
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
        self.clear_hero_hover();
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

    pub fn save_home_prefs(&self) {
        if let Some(sess) = &self.active_session {
            let _ = self
                .cache
                .set_user_home_prefs(&sess.server_url, &sess.user_id, &self.home_prefs);
        }
    }

    pub fn save_media_prefs(&self) {
        if let Some(sess) = &self.active_session {
            let _ = self
                .cache
                .set_user_media_prefs(&sess.server_url, &sess.user_id, &self.media_prefs);
        } else {
            let _ = self.cache.set_media_prefs(&self.media_prefs);
        }
    }

    pub fn set_home_section_enabled(
        &mut self,
        kind: HomeSectionKind,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        self.home_prefs = self.home_prefs.normalized();
        if let Some(sec) = self.home_prefs.sections.iter_mut().find(|s| s.kind == kind) {
            sec.enabled = enabled;
        }
        self.save_home_prefs();
        cx.notify();
    }

    pub fn move_home_section(&mut self, index: usize, delta: isize, cx: &mut Context<Self>) {
        self.home_prefs = self.home_prefs.normalized();
        let len = self.home_prefs.sections.len();
        if index >= len {
            return;
        }
        let target = index as isize + delta;
        if target < 0 || target >= len as isize {
            return;
        }
        self.move_home_section_to(index, target as usize, cx);
    }

    pub fn move_home_section_to(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        self.home_prefs = self.home_prefs.normalized();
        if reorder_home_sections(&mut self.home_prefs.sections, from, to) {
            self.save_home_prefs();
            cx.notify();
        }
    }

    pub fn reset_home_prefs(&mut self, cx: &mut Context<Self>) {
        let keep_scale = self.home_prefs.ui_scale;
        self.home_prefs = UserHomePreferences::default();
        self.home_prefs.ui_scale = keep_scale;
        self.save_home_prefs();
        cx.notify();
    }

    pub fn set_ui_scale(&mut self, scale: UiScaleMode, cx: &mut Context<Self>) {
        self.home_prefs.ui_scale = scale;
        self.save_home_prefs();
        cx.notify();
    }

    pub fn current_details_or_hero_item(&self) -> Option<MediaItem> {
        if let Some(item) = &self.selected_media_for_details {
            return Some(item.clone());
        }
        if self.active_view_category() == ViewCategory::Home && !self.hero_items.is_empty() {
            let idx = self.hero_index % self.hero_items.len();
            return Some(self.hero_items[idx].clone());
        }
        None
    }

    pub fn set_hero_index(&mut self, next_idx: usize) {
        if self.hero_items.is_empty() {
            self.hero_index = 0;
            self.prev_hero_index = None;
            self.hero_elapsed_ms = 0;
            self.hero_anim_start_ms = 0;
            return;
        }
        let target = next_idx % self.hero_items.len();
        self.hero_elapsed_ms = 0;
        self.hero_anim_start_ms = 0;
        self.hero_resume_epoch = self.hero_resume_epoch.wrapping_add(1);
        if target != self.hero_index {
            self.prev_hero_index = Some(self.hero_index % self.hero_items.len());
            self.hero_index = target;
            self.hero_transition_epoch = self.hero_transition_epoch.wrapping_add(1);
        }
    }

    pub fn apply_hero_control_hover(&mut self, control_bit: u8, hovered: bool) -> bool {
        let was_hovered = self.hero_hovered;
        if hovered {
            self.hero_hover_mask |= control_bit;
        } else {
            self.hero_hover_mask &= !control_bit;
        }
        let now_hovered = self.hero_hover_mask != 0;
        if was_hovered != now_hovered {
            self.hero_hovered = now_hovered;
            self.hero_anim_start_ms = self.hero_elapsed_ms.min(6500);
            if !now_hovered {
                self.hero_resume_epoch = self.hero_resume_epoch.wrapping_add(1);
            }
            return true;
        }
        false
    }

    pub fn set_hero_control_hovered(&mut self, control_bit: u8, hovered: bool, cx: &mut Context<Self>) {
        if self.apply_hero_control_hover(control_bit, hovered) {
            cx.notify();
        }
    }

    pub fn clear_hero_hover(&mut self) {
        if self.hero_hover_mask != 0 || self.hero_hovered {
            self.hero_hover_mask = 0;
            self.hero_hovered = false;
            self.hero_anim_start_ms = self.hero_elapsed_ms.min(6500);
            self.hero_resume_epoch = self.hero_resume_epoch.wrapping_add(1);
        }
    }

    pub fn tick_hero_auto_advance(&mut self, delta_ms: u64) -> bool {
        let home_visible = self.active_view_id == "home"
            && self.selected_media_for_details.is_none()
            && self.active_modal.is_none()
            && self.context_menu.is_none();
        if !home_visible {
            self.clear_hero_hover();
            return false;
        }
        if !self.hero_hovered && self.hero_items.len() > 1 {
            self.hero_elapsed_ms = self.hero_elapsed_ms.saturating_add(delta_ms);
            if self.hero_elapsed_ms >= 6500 {
                let next = self.hero_index + 1;
                self.set_hero_index(next);
                return true;
            }
        }
        false
    }

    pub fn hero_prev(&mut self, cx: &mut Context<Self>) {
        if self.hero_items.is_empty() {
            return;
        }
        let next = if self.hero_index == 0 {
            self.hero_items.len() - 1
        } else {
            self.hero_index - 1
        };
        self.set_hero_index(next);
        cx.notify();
    }

    pub fn hero_next(&mut self, cx: &mut Context<Self>) {
        if self.hero_items.is_empty() {
            return;
        }
        self.set_hero_index(self.hero_index + 1);
        cx.notify();
    }

    pub fn dismiss_settings_modal(&mut self, cx: &mut Context<Self>) {
        if self.active_session.is_some() {
            self.active_modal = None;
            cx.notify();
        } else if !self.saved_servers.is_empty() {
            self.open_profile_switcher(false, None, cx);
        } else {
            self.active_modal = Some(ActiveModal::StartupWizard);
            cx.notify();
        }
    }

    pub fn refresh_current_view(&mut self, cx: &mut Context<Self>) {
        if self.selected_media_for_details.is_some() {
            self.reload_active_item_after_edit(cx);
            return;
        }
        match self.active_view_category() {
            ViewCategory::Music => {
                self.load_music_catalog(cx);
                self.show_toast("Refreshing Music library...", false, cx);
            }
            ViewCategory::Playlists => {
                self.load_playlists_catalog(cx);
                self.show_toast("Refreshing Playlists...", false, cx);
            }
            _ => {
                self.load_content(cx);
                self.show_toast("Refreshing library feeds...", false, cx);
            }
        }
    }

    pub fn default_episode_chunk(episodes: &[MediaItem]) -> Option<usize> {
        if episodes.len() <= 12 {
            return None;
        }
        let target_idx = episodes
            .iter()
            .position(|e| e.playback_position_seconds.unwrap_or(0) > 15)
            .or_else(|| episodes.iter().position(|e| !e.is_played.unwrap_or(false)))
            .unwrap_or(0);
        Some(target_idx / 12)
    }

    pub fn open_details(&mut self, item: MediaItem, cx: &mut Context<Self>) {
        self.clear_hero_hover();
        self.context_menu = None;
        self.details_more_menu_open = false;
        self.details_show_season_posters = false;
        self.details_season_dropdown_open = false;
        self.details_episode_search.clear();
        self.details_episodes_unwatched_only = false;
        self.details_episode_chunk = None;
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
            self.details_loading = false;
            cx.notify();
            return;
        };
        let target_id = item.id.clone();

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
                        state.details_episode_chunk = Self::default_episode_chunk(&episodes);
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

    pub fn select_season_and_scroll(&mut self, series_id: String, season_id: String, cx: &mut Context<Self>) {
        self.season_scroll_epoch = self.season_scroll_epoch.wrapping_add(1);
        self.select_season(series_id, season_id, cx);
    }

    pub fn select_season(&mut self, series_id: String, season_id: String, cx: &mut Context<Self>) {
        self.selected_season_id = Some(season_id.clone());
        self.details_season_dropdown_open = false;
        self.details_episode_search.clear();
        self.details_episodes_unwatched_only = false;
        self.details_episode_chunk = None;
        self.details_episodes_loading = true;

        let Some(sess) = self.active_session.clone() else {
            self.details_episodes_loading = false;
            cx.notify();
            return;
        };
        cx.notify();
        let jf = self.jellyfin.clone();
        let url = sess.server_url;
        let uid = sess.user_id;
        let tok = sess.token;
        let expected_series_id = series_id.clone();
        let expected_season_id = season_id.clone();

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let eps = crate::tokio_rt::run_tokio(async move {
                jf.fetch_typed_season_episodes(&url, &uid, &series_id, &season_id, &tok)
                    .await
            })
            .await;

            let _ = this.update(cx, |state, cx| {
                let matches_series = state
                    .selected_media_for_details
                    .as_ref()
                    .map(|d| d.id == expected_series_id)
                    .unwrap_or(false);
                let matches_season =
                    state.selected_season_id.as_deref() == Some(expected_season_id.as_str());
                if !matches_series || !matches_season {
                    return;
                }
                state.details_episodes_loading = false;
                match eps {
                    Ok(list) => {
                        state.details_episode_chunk = Self::default_episode_chunk(&list);
                        state.details_episodes = list;
                    }
                    Err(err) => {
                        state.details_episodes.clear();
                        state.show_toast(format!("Failed loading season episodes: {err:#}"), true, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn close_details(&mut self, cx: &mut Context<Self>) {
        self.selected_media_for_details = None;
        self.details_more_menu_open = false;
        self.details_season_dropdown_open = false;
        self.clear_hero_hover();
        cx.notify();
    }

    pub fn reload_active_item_after_edit(&mut self, cx: &mut Context<Self>) {
        self.load_content(cx);
        match self.active_view_category() {
            ViewCategory::Music => self.load_music_catalog(cx),
            ViewCategory::Playlists => self.load_playlists_catalog(cx),
            _ => {}
        }

        let Some(sess) = self.active_session.clone() else {
            return;
        };
        let Some(current) = self.selected_media_for_details.clone() else {
            return;
        };
        let target_id = current.id.clone();
        let kept_season_id = self.selected_season_id.clone();
        let jf = self.jellyfin.clone();
        let url = sess.server_url;
        let uid = sess.user_id;
        let tok = sess.token;

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let fetched = crate::tokio_rt::run_tokio(async move {
                let details = jf
                    .fetch_typed_item_details(&url, &uid, &target_id, &tok)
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
                    let active_sid = kept_season_id
                        .filter(|k| seasons.iter().any(|s| &s.id == k))
                        .or_else(|| seasons.first().map(|s| s.id.clone()));
                    let episodes = if let Some(sid) = active_sid.as_deref() {
                        jf.fetch_typed_season_episodes(&url, &uid, &details.id, sid, &tok)
                            .await
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    anyhow::Ok((details, seasons, active_sid, episodes))
                } else {
                    anyhow::Ok((details, Vec::new(), None, Vec::new()))
                }
            })
            .await;

            let _ = this.update(cx, |state, cx| {
                if let Ok((details, seasons, sid, episodes)) = fetched {
                    if state
                        .selected_media_for_details
                        .as_ref()
                        .map(|m| m.id == details.id)
                        .unwrap_or(false)
                    {
                        state.selected_media_for_details = Some(details);
                        if !seasons.is_empty() {
                            state.details_seasons = seasons;
                            state.selected_season_id = sid;
                            state.details_episodes = episodes;
                        }
                        cx.notify();
                    }
                }
            });
        })
        .detach();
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

    pub fn apply_watched_locally(&mut self, item_id: &str, is_played: bool) {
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
                if is_played {
                    d.playback_position_seconds = Some(0);
                }
            }
        }
    }

    pub fn update_local_playback_position(&mut self, item_id: &str, secs: i64) {
        let update_vec = |items: &mut Vec<MediaItem>| {
            for m in items.iter_mut() {
                if m.id == item_id {
                    m.playback_position_seconds = Some(secs.max(0));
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
                d.playback_position_seconds = Some(secs.max(0));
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

    pub fn update_subtitle_settings(
        &mut self,
        settings: SubtitleStyleSettings,
        cx: &mut Context<Self>,
    ) {
        self.subtitle_settings = settings;
        let _ = self.cache.set_subtitle_settings(&settings);
        cx.notify();
    }

    pub fn close_active_pip_window(&mut self, report_stop: bool, cx: &mut Context<Self>) {
        self.pip_release_sub = None;
        if let Some(sess) = self.active_pip_session.take() {
            let pos = sess.player.snapshot().position_secs;
            if report_stop {
                self.report_session_stopped(&sess, pos);
            }
            sess.player.shutdown();
        }
        if let Some(handle) = self.active_pip_window.take() {
            cx.defer(move |app| {
                let _ = handle.update(app, |_, win, _| {
                    win.remove_window();
                });
            });
        }
        cx.notify();
    }

    pub fn report_session_stopped(&mut self, sess_info: &InbuiltPlaybackSession, pos_secs: f64) {
        let should_report = sess_info
            .report_tracker
            .lock()
            .map(|mut t| {
                if t.reported_stop {
                    false
                } else {
                    t.reported_stop = true;
                    true
                }
            })
            .unwrap_or(false);
        if !should_report {
            return;
        }
        self.update_local_playback_position(&sess_info.item.id, pos_secs.round() as i64);
        let Some(active_srv) = self.active_session.clone() else {
            return;
        };
        let jf = self.jellyfin.clone();
        let iid = sess_info.item.id.clone();
        let ticks = (pos_secs.max(0.0) * 10_000_000.0).round() as i64;
        crate::tokio_rt::runtime().spawn(async move {
            let _ = jf
                .report_playback_stopped(&active_srv.server_url, &iid, ticks, &active_srv.token)
                .await;
        });
    }

    pub fn activate_inbuilt_session(
        &mut self,
        session: InbuiltPlaybackSession,
        cx: &mut Context<Self>,
    ) {
        self.pip_release_sub = None;
        if let Some(prev_pip) = self.active_pip_session.take() {
            if !Arc::ptr_eq(&prev_pip.player, &session.player) {
                prev_pip.player.shutdown();
            }
        }
        if let Some(prev_win) = self.active_pip_window.take() {
            cx.defer(move |app| {
                let _ = prev_win.update(app, |_, win, _| {
                    win.remove_window();
                });
            });
        }
        if let Some(prev_player) = self.active_inbuilt_player.take() {
            if let Some((prev_sess, pos)) = prev_player.update(cx, |v, cx| v.close_from_state(cx)) {
                self.report_session_stopped(&prev_sess, pos);
            }
        }
        let state_entity = cx.entity();
        let view = cx.new(|p_cx| InbuiltPlayerView::open(state_entity, session, p_cx));
        self.active_inbuilt_player = Some(view);
        self.context_menu = None;
        self.text_input_menu = None;
        self.details_more_menu_open = false;
        if let Some(main_win) = self.main_window_handle {
            cx.defer(move |app| {
                let _ = main_win.update(app, |_, win, _| {
                    win.activate_window();
                });
            });
        }
        cx.notify();
    }

    pub fn build_inbuilt_playback_request(
        &self,
        item: &MediaItem,
        source_override: Option<&str>,
        audio_override: Option<i32>,
        subtitle_override: Option<Option<i32>>,
        resume: bool,
    ) -> Option<(InbuiltPlaybackRequest, Option<String>, bool, String)> {
        let sess = self.active_session.clone()?;
        let is_audio = item
            .media_type
            .as_deref()
            .map(|t| t.eq_ignore_ascii_case("Audio"))
            .unwrap_or(false);

        let selected_src = item.media_sources.as_ref().and_then(|srcs| {
            source_override
                .and_then(|sid| srcs.iter().find(|s| s.id == sid))
                .or_else(|| srcs.first())
        });
        let resolved_source_id = selected_src.map(|s| s.id.clone());

        let tracks: &[crate::backend::models::MediaStreamTrack] = selected_src
            .map(|s| s.media_streams.as_slice())
            .or(item.media_streams.as_deref())
            .unwrap_or(&[]);

        let prefs = &self.media_prefs;
        let mpv_cfg = &self.mpv_settings;

        let chosen_audio_idx = audio_override.or_else(|| {
            audio_ranker::score_and_rank_audio_tracks(item, tracks, &prefs.preferred_audio_language)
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

        let stream_url = crate::backend::normalizer::build_stream_url_with_options(
            &sess.server_url,
            &item.id,
            resolved_source_id.as_deref(),
            None,
            is_audio,
        );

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

        let method_label = if is_audio {
            "DirectPlay (Audio Stream)".to_string()
        } else {
            "DirectPlay".to_string()
        };

        let req = InbuiltPlaybackRequest {
            item_id: item.id.clone(),
            stream_url,
            title,
            start_seconds: start_secs,
            hwdec: mpv_cfg.hwdec.clone(),
            cache_size: mpv_cfg.cache_size.clone(),
            audio_passthrough: mpv_cfg.audio_passthrough,
            token: Some(sess.token),
            audio_id: aid_arg,
            subtitle_id: sid_arg,
            audio_lang: alang_arg,
            subtitle_lang: Some(prefs.preferred_subtitle_language.clone()),
            subtitle_style: self.subtitle_settings,
        };
        let is_local = is_probable_local_url(&sess.server_url);
        Some((req, resolved_source_id, is_local, method_label))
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

        if mpv_cfg.playback_mode == PlaybackEngineMode::Inbuilt {
            if mpv_runner::find_libmpv_library().is_none() {
                self.active_modal = Some(ActiveModal::Settings(SettingsTab::Engine));
                self.show_toast(
                    "Inbuilt player engine (libmpv) not installed — install it or switch to System Player in Engine settings",
                    true,
                    cx,
                );
                return;
            }
            if let Some(prev_player) = self.active_inbuilt_player.take() {
                if let Some((prev_sess, pos)) =
                    prev_player.update(cx, |v, cx| v.close_from_state(cx))
                {
                    self.report_session_stopped(&prev_sess, pos);
                }
            }
            if self.active_pip_session.is_some() || self.active_pip_window.is_some() {
                self.close_active_pip_window(true, cx);
            }
            let Some((req, resolved_source_id, is_local, method_label)) = self
                .build_inbuilt_playback_request(
                    &item,
                    source_override.as_deref(),
                    audio_override,
                    subtitle_override,
                    resume,
                )
            else {
                return;
            };
            let stream_url = req.stream_url.clone();
            let title = req.title.clone();
            match InbuiltMpvPlayer::start(req) {
                Ok(player) => {
                    let playback_sess = InbuiltPlaybackSession {
                        player: Arc::new(player),
                        item,
                        source_id: resolved_source_id,
                        stream_url,
                        stream_method_label: method_label,
                        server_is_local: is_local,
                        title,
                        report_tracker: Arc::new(Mutex::new(PlaybackReportTracker::default())),
                    };
                    self.activate_inbuilt_session(playback_sess, cx);
                }
                Err(e) => {
                    self.show_toast(format!("Failed starting inbuilt player: {:#}", e), true, cx);
                }
            }
            return;
        }

        let Some((req, _, _, _)) = self.build_inbuilt_playback_request(
            &item,
            source_override.as_deref(),
            audio_override,
            subtitle_override,
            resume,
        ) else {
            return;
        };
        let stream_url = req.stream_url;
        let title = req.title;
        let start_secs = req.start_seconds;
        let aid_arg = req.audio_id;
        let sid_arg = req.subtitle_id;
        let alang_arg = req.audio_lang;

        let jf = self.jellyfin.clone();
        let url = sess.server_url;
        let tok = sess.token.clone();
        let tok_report = sess.token;
        let item_id = item.id.clone();

        self.show_toast(format!("Launching external player for \"{}\"", title), false, cx);

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let spawn_res = cx
                .background_executor()
                .spawn({
                    let title = title.clone();
                    async move {
                        mpv_runner::spawn_external_player(
                            &mpv_cfg,
                            &stream_url,
                            &title,
                            start_secs,
                            Some(&tok),
                            aid_arg.as_deref(),
                            sid_arg.as_deref(),
                            alang_arg.as_deref(),
                            Some(&prefs.preferred_subtitle_language),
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
                    let needs_engine = err.contains("No system media player found")
                        || err.contains("Custom external player path");
                    let _ = this.update(cx, |state, cx| {
                        if needs_engine {
                            state.active_modal = Some(ActiveModal::Settings(SettingsTab::Engine));
                        }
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
            let is_ok = res.is_ok();
            let _ = this.update(cx, |state, cx| match res {
                Ok(_) => state.show_toast(
                    format!("Metadata refresh queued for \"{}\"", title),
                    false,
                    cx,
                ),
                Err(e) => state.show_toast(format!("Refresh failed: {}", e), true, cx),
            });
            if is_ok {
                crate::tokio_rt::run_tokio(async {
                    tokio::time::sleep(std::time::Duration::from_millis(1400)).await;
                })
                .await;
                let _ = this.update(cx, |state, cx| {
                    state.reload_active_item_after_edit(cx);
                });
            }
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

/// Moves a home section from `from` index to `to` index, shifting intermediate items.
pub fn reorder_home_sections<T>(sections: &mut Vec<T>, from: usize, to: usize) -> bool {
    let len = sections.len();
    if from >= len || to >= len || from == to {
        return false;
    }
    let item = sections.remove(from);
    sections.insert(to, item);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::models::HomeSectionConfig;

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
            premiere_date: None,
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

    #[test]
    fn reorder_home_sections_moves_target_cleanly() {
        let mut sections = vec![
            HomeSectionConfig { kind: HomeSectionKind::HeroSpotlight, enabled: true },
            HomeSectionConfig { kind: HomeSectionKind::ContinueWatching, enabled: true },
            HomeSectionConfig { kind: HomeSectionKind::RecentlyAddedMovies, enabled: true },
            HomeSectionConfig { kind: HomeSectionKind::RecentlyAddedShows, enabled: true },
        ];
        assert!(!reorder_home_sections(&mut sections, 1, 1));
        assert!(!reorder_home_sections(&mut sections, 0, 10));

        assert!(reorder_home_sections(&mut sections, 3, 1));
        assert_eq!(
            sections.iter().map(|s| s.kind).collect::<Vec<_>>(),
            vec![
                HomeSectionKind::HeroSpotlight,
                HomeSectionKind::RecentlyAddedShows,
                HomeSectionKind::ContinueWatching,
                HomeSectionKind::RecentlyAddedMovies,
            ]
        );
    }
}

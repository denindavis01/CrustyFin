#![allow(dead_code)]

use crate::i18n::{tr, trf};
use crate::backend::models::SourceKey;

use gpui::{App, AppContext, Context, Entity, Pixels, Point, Subscription, WeakEntity};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::backend::{
    audio_ranker,
    cache::{CacheManager, default_cache_dir},
    inbuilt_player::{
        AudioFile, ExternalSubtitle, InbuiltMpvPlayer, InbuiltPlaybackRequest, PlayerSnapshot,
        audio_file_refused, play_instead,
    },
    jellyfin::{
        JellyfinService, PlaybackReportMeta, PlaybackSessionReporter, ReporterPolicy,
        effective_playback_stop_secs,
    },
    models::{
        CastMember, ColorSchemeMode, CustomThemeSpec, FederationSettings, FontScaleMode, HERO_HEIGHT_PCT_MAX,
        HERO_HEIGHT_PCT_MIN, HiddenNextUp,
        HomeSectionKind, InterfaceFontMode, JellyfinPublicUser, JellyfinServer, JellyfinSession, LibraryView,
        LiveTvChannel, MediaItem, MediaSourceItem, MpvEngineSettings, MusicArtist, MusicGenreItem,
        PipPlacement, PlaybackEngineMode, SeasonItem, SubtitleStyleSettings, ThemePreferences, UiScaleMode,
        UserHomePreferences, UserMediaPreferences,
    },
    mpv_runner,
    lower_quality::{self, LimitedQuestion},
    track_map::TrackMap,
    normalizer::{
        is_probable_local_url, normalize_jellyfin_item, normalize_server_url,
        server_host_label, server_urls_equal, set_client_device_id,
    },
};
use crate::library::{
    LibraryRow, MemberSnapshot, RecentChoices, TrackChoice, TrackOverrides, UserChange, collect_sorted_genres_uncached,
    filter_and_sort_catalog_uncached, playback_selection,
};
// The UI has always taken these from here.
pub use crate::library::{
    CatalogFilterMode, CatalogSortBy, PoolView, ViewCategory, classify_library,
    reorder_home_sections,
};
use crate::ui::components::inbuilt_player_view::{
    InbuiltPlaybackSession, InbuiltPlayerView,
};
use crustyfin_core::live_channel::TunedChannel;
use crustyfin_core::downloads::{Account, Downloads};
use crustyfin_core::progress::{Heard, PlayedTitle, Progress, place_to_show};
use crustyfin_core::upcoming::{self, UpcomingEpisode};
use crustyfin_core::{playback, quality};
use futures::FutureExt as _;
use crate::ui::stream_change::AskedStream;
use crate::ui::widgets::text_input::TextInputMenuRequest;

pub mod download_list;
pub use download_list::{DOWNLOADS_VIEW, DownloadList, DownloadLook, DownloadRow, Leaving};
pub mod downloads;
mod federation;
pub use federation::FederatedEndpointState;
mod home_rows;
pub use home_rows::HomeRow;
pub mod remote;
mod startup;
use startup::Wait;
mod video_volume;
use video_volume::VideoVolume;

/// What asked for a title, where that changes how it plays.
enum PlayedAs {
    Chosen,
    /// A Live TV channel the server has tuned.
    Channel(TunedChannel),
    /// A phone sent it, with the place to begin.
    Remote { start_secs: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MusicRepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl MusicRepeatMode {
    pub fn cycle(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

pub struct MusicPlayerState {
    pub player: Arc<InbuiltMpvPlayer>,
    pub reporter: PlaybackSessionReporter,
    pub current_item: MediaItem,
    pub queue: Vec<MediaItem>,
    pub current_index: usize,
    pub shuffle: bool,
    pub shuffle_order: Vec<usize>,
    pub repeat: MusicRepeatMode,
    pub art_expanded: bool,
    pub queue_open: bool,
    pub report_started: bool,
    pub last_report_at: Instant,
    pub last_report_paused: Option<bool>,
    pub last_report_secs: f64,
}

#[derive(Debug, Clone)]
pub struct MusicDrillSnapshot {
    pub title: String,
    pub subtitle: Option<String>,
    pub item: Option<MediaItem>,
    pub items: Vec<MediaItem>,
}

#[derive(Debug, Clone)]
pub struct NavHistoryEntry {
    pub active_view_id: String,
    pub details_item: Option<MediaItem>,
    pub selected_season_id: Option<String>,
    pub music_sub_view: MusicSubView,
    pub music_drill: Option<MusicDrillSnapshot>,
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
            Self::Albums => tr("Albums"),
            Self::Suggestions => tr("Suggestions"),
            Self::AlbumArtists => tr("Album artists"),
            Self::Artists => tr("Artists"),
            Self::Playlists => tr("Playlists"),
            Self::Songs => tr("Songs"),
            Self::Genres => tr("Genres"),
            Self::Collections => tr("Collections"),
        }
    }

    pub fn all() -> [Self; 8] {
        [
            Self::Albums,
            Self::AlbumArtists,
            Self::Artists,
            Self::Playlists,
            Self::Songs,
            Self::Genres,
            Self::Collections,
            Self::Suggestions,
        ]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActiveModal {
    StartupWizard,
    /// `sign_in_to`: open on signing in to that saved server rather than the overview.
    ProfileSwitcher { sign_in_to: Option<String> },
    Settings(SettingsTab),
    QuickSearch,
    ServerDashboard,
    /// `origin`: the server the item is on (`None` for the signed-in server).
    EditImages {
        item_id: String,
        item_name: String,
        item_type: Option<String>,
        origin: Option<String>,
    },
    EditMetadata {
        item_id: String,
        item_name: String,
        item_type: Option<String>,
        initial_identify: bool,
        origin: Option<String>,
    },
    /// Item id and the server it is on.
    MediaInfo(String, Option<String>),
    Leave(Leaving),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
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
    /// A button on the toast, such as Undo.
    pub action: Option<ToastAction>,
}

/// What a toast's button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastAction {
    /// Put back what a removal (by its id) took off Continue Watching or Next Up.
    UndoRemoval(u64),
    /// See [`CrustyFinState::remote_news`].
    CloseRemoteNews,
}

impl ToastAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::UndoRemoval(_) => tr("Undo"),
            Self::CloseRemoteNews => tr("Close"),
        }
    }
}

/// A library's own list that is on its way.
pub struct LibraryLoad {
    /// Tells it from an older one for the same library.
    number: u64,
    /// Changes made meanwhile, by server and title.
    changes: Vec<(String, String, UserChange)>,
}

pub struct CrustyFinState {
    pub cache: Arc<CacheManager>,
    pub jellyfin: Arc<JellyfinService>,
    /// What was watched, until its server has it.
    pub progress: Progress,
    /// `None`: this computer keeps none.
    pub downloads: Option<Downloads>,
    pub download_list: DownloadList,

    // Auth / Servers / Profiles
    pub saved_servers: Vec<JellyfinServer>,
    pub saved_profiles: Vec<JellyfinSession>,
    pub active_session: Option<JellyfinSession>,
    pub public_users_cache: Vec<JellyfinPublicUser>,
    pub is_initializing: bool,
    pub session_auth_failed: bool,
    /// From the signed-in user's policy; `None` until known (admin-only actions stay visible).
    pub user_is_admin: Option<bool>,
    pub server_online: bool,
    load_epoch: u64,
    pub(super) catalog_revision: u64,
    availability_epoch: u64,
    pub view_epoch: u64,
    details_epoch: u64,
    /// From how many copies the open page was asked for last.
    details_asked: usize,
    /// The last `load_content` could not reach the server; reload once it is back.
    content_load_failed: bool,
    /// The open details page could not be fetched; re-fetch once the server is back.
    details_fetch_failed: bool,
    pub server_ping_ms: Option<u64>,
    pub server_version: Option<String>,
    /// Unified Library: which other servers are shown with the signed-in one.
    pub federation_settings: FederationSettings,
    /// The servers being shown (the signed-in one first) and how each is doing.
    pub federated_sessions: Vec<FederatedEndpointState>,
    /// Each server's last Home/catalog load, kept so one server can be reloaded and re-merged.
    federation_snapshots: HashMap<String, MemberSnapshot>,

    // Settings
    pub media_prefs: UserMediaPreferences,
    pub mpv_settings: MpvEngineSettings,
    pub subtitle_settings: SubtitleStyleSettings,
    /// The font the built-in player shows text subtitles in. `None`: their own.
    pub subtitle_font: Option<String>,
    pub home_prefs: UserHomePreferences,
    pub theme_prefs: ThemePreferences,
    pub system_is_light: bool,

    // Navigation
    pub library_views: Vec<LibraryView>,
    pub active_view_id: String, // "home" or LibraryView.id
    pub selected_media_for_details: Option<MediaItem>,
    /// The titles on the open page: what a person worked on, newest first, or what is in a
    /// collection. From every server.
    pub details_titles: Vec<MediaItem>,
    pub details_loading: bool,
    pub details_seasons: Vec<SeasonItem>,
    pub selected_season_id: Option<String>,
    pub details_episodes: Vec<MediaItem>,
    /// The open show's episodes that haven't come out yet, for [`upcoming::shown`].
    pub details_upcoming: Vec<UpcomingEpisode>,
    pub details_episodes_loading: bool,
    pub selected_source: Option<SourceKey>,
    /// The viewer picked that version, so the page shows the state of that copy alone.
    pub source_by_hand: bool,
    pub selected_audio_stream_index: Option<i32>,
    pub selected_subtitle_stream_index: Option<Option<i32>>, // None = auto, Some(None) = off, Some(Some(idx)) = explicit
    pub details_more_menu_open: bool,
    pub details_show_season_posters: bool,
    pub details_season_dropdown_open: bool,
    pub open_sort_dropdown: Option<&'static str>,
    pub details_episode_search: String,
    pub details_episodes_unwatched_only: bool,
    pub details_episode_chunk: Option<usize>,
    pub nav_back_stack: Vec<NavHistoryEntry>,
    pub nav_forward_stack: Vec<NavHistoryEntry>,

    // Home / Catalog state
    pub content_generation: u64,
    pub launch_seed: u64,
    pub is_loading_content: bool,
    pub hero_items: Vec<MediaItem>,
    pub hero_index: usize,
    pub prev_hero_index: Option<usize>,
    pub hero_transition_epoch: u64,
    /// When the hero last changed slide, for its change animations.
    pub hero_changed_at: Option<std::time::Instant>,
    pub hero_elapsed_ms: u64,
    pub hero_hover_mask: u8,
    pub hero_hovered: bool,
    pub continue_watching: Vec<MediaItem>,
    pub next_up_shows: Vec<MediaItem>,
    pub recently_added: Vec<MediaItem>,
    pub recently_added_movies: Vec<MediaItem>,
    pub recently_added_shows: Vec<MediaItem>,
    pub recent_libraries: Vec<LibraryRow>,
    pub movies_catalog: Vec<MediaItem>,
    pub shows_catalog: Vec<MediaItem>,
    pub youtube_catalog: Vec<MediaItem>,
    pub playlists_catalog: Vec<MediaItem>,
    pub playlists_loading: bool,
    pub live_tv_channels: Vec<LiveTvChannel>,
    pub live_tv_loading: bool,
    pub live_tv_error: Option<String>,
    pub live_tv_loaded_at: Option<Instant>,
    /// The channel being tuned, so a second click doesn't open a second tuner stream.
    pub live_tv_tuning: Option<String>,
    pub library_items: HashMap<String, Vec<MediaItem>>,
    pub library_loading: HashMap<String, LibraryLoad>,
    library_loads: u64,

    // Catalog filter state (Movies, Shows & Custom Collections)
    pub movies_filter: CatalogFilterMode,
    pub movies_sort: CatalogSortBy,
    pub movies_genre: Option<String>,
    pub movies_visible_limit: usize,
    pub shows_filter: CatalogFilterMode,
    pub shows_sort: CatalogSortBy,
    pub shows_genre: Option<String>,
    pub shows_visible_limit: usize,
    pub custom_filter: CatalogFilterMode,
    pub custom_sort: CatalogSortBy,
    pub custom_genre: Option<String>,
    pub custom_visible_limit: usize,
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
    pub music_drill_item: Option<MediaItem>,
    pub music_drill_items: Vec<MediaItem>,
    pub music_player: Option<MusicPlayerState>,
    video_volume: VideoVolume,
    pub music_volume: f64,
    pub music_muted: bool,

    // Overlay / Modal / Player / Toast state
    pub active_modal: Option<ActiveModal>,
    pub context_menu: Option<ContextMenuState>,
    pub text_input_menu: Option<TextInputMenuRequest>,
    pub active_inbuilt_player: Option<Entity<InbuiltPlayerView>>,
    pub active_pip_window: Option<gpui::AnyWindowHandle>,
    pub active_pip_session: Option<InbuiltPlaybackSession>,
    pub active_external_sessions: Vec<Arc<Mutex<ExternalPlaybackRecord>>>,
    pub pip_release_sub: Option<Subscription>,
    /// Where the picture-in-picture window was last left, to open it there again.
    pub pip_placement: Option<PipPlacement>,
    /// Counts changes to `pip_placement`, so only the last of a burst (a drag) is saved.
    pip_placement_gen: u64,
    pub main_window_handle: Option<gpui::AnyWindowHandle>,
    /// Whether the main window filled the screen before the player opened, while one is open.
    full_screen_before_player: Option<bool>,
    /// Full screen was asked for, and the window may not have it yet.
    entering_full_screen: bool,
    pub remote: remote::RemoteControl,
    pub season_scroll_epoch: u64,
    pub toast: Option<ToastMessage>,
    pub next_toast_id: u64,
    pub recent_scroll_offset: f32,
    /// Shows each account took off Next Up on this device.
    pub next_up_hidden: Vec<HiddenNextUp>,
    /// The last title taken off Continue Watching or Next Up, until its Undo is used or replaced.
    row_removal: Option<home_rows::RowRemoval>,
    next_removal_id: u64,
    /// Counts the changes to Continue Watching made by hand.
    row_edits: u64,
    /// Shared with each of them until its server has answered.
    row_writes: std::sync::Arc<()>,
    startup: startup::Startup,
}

/// The app setting holding the interface language's code.
const UI_LANGUAGE_KEY: &str = "ui_language";
const SUBTITLE_FONT_KEY: &str = "subtitle_font";

fn set_full_screen(window: gpui::AnyWindowHandle, full: bool, cx: &mut App) {
    let _ = window.update(cx, |_, window, _| {
        if window.is_fullscreen() != full {
            window.toggle_fullscreen();
        }
    });
}

impl CrustyFinState {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let cache_dir = default_cache_dir();
        let mut cache_open_error: Option<String> = None;
        let cache = Arc::new(
            match CacheManager::with_secrets(&cache_dir, crate::platform::secrets::store()) {
                Ok(c) => c,
                Err(err) => {
                    // Don't brick startup on a locked/corrupt/unwritable database: run with a
                    // temporary in-memory cache and tell the user their settings won't persist.
                    log::error!("Failed to open CrustyFin cache database: {err:#}");
                    cache_open_error = Some(format!("{err}"));
                    CacheManager::new_in_memory_with_secrets(
                        &cache_dir,
                        crate::platform::secrets::store(),
                    )
                    .expect("in-memory SQLite cache must always be constructible")
                }
            },
        );
        let client_dev_id = cache.get_or_create_device_id();
        set_client_device_id(&client_dev_id);
        // Until one is chosen in Settings, the interface follows the system. Tests compare English
        // text, whatever machine they run on.
        if let Some(lang) = cache
            .get_setting(UI_LANGUAGE_KEY)
            .ok()
            .flatten()
            .and_then(|code| crate::i18n::Language::from_code(&code))
            .or_else(|| if cfg!(test) { None } else { crate::i18n::Language::from_system() })
        {
            crate::i18n::set_language(lang);
        }
        let jellyfin = Arc::new(JellyfinService::new());
        // Before the first request, so that a server doesn't see one name and then the other.
        let remote = remote::RemoteControl::new(&cache);
        crustyfin_core::use_computer_name(remote.is_on());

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
        let mpv_settings = crate::platform::mpv_settings(&cache);
        let pip_placement = cache.get_pip_placement();
        let subtitle_settings = cache.get_subtitle_settings();
        let subtitle_font = cache.get_setting(SUBTITLE_FONT_KEY).ok().flatten();
        let subtitle_font = subtitle_font.filter(|font| !font.is_empty());
        let video_volume = VideoVolume::saved(&cache);
        let theme_prefs = cache.get_theme_preferences();
        let federation_settings = FederationSettings::default();
        crate::ui::theme::apply_theme_preferences(&theme_prefs, false);
        crate::ui::theme::set_active_font_scale(home_prefs.font_scale.factor());

        let launch_seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0xCAFEBABE);

        let initial_modal = if saved_servers.is_empty() {
            Some(ActiveModal::StartupWizard)
        } else if active_session.is_none() {
            Some(ActiveModal::ProfileSwitcher { sign_in_to: None })
        } else {
            None
        };

        let mut state = Self {
            progress: Progress::open(cache.clone()),
            downloads: downloads::open(&cache),
            download_list: DownloadList::default(),
            cache,
            jellyfin,
            saved_servers,
            saved_profiles,
            active_session,
            public_users_cache: Vec::new(),
            is_initializing: true,
            session_auth_failed: false,
            user_is_admin: None,
            server_online: false,
            load_epoch: 0,
            catalog_revision: 0,
            availability_epoch: 0,
            view_epoch: 0,
            details_epoch: 0,
            details_asked: 0,
            content_load_failed: false,
            details_fetch_failed: false,
            server_ping_ms: None,
            server_version: None,
            federation_settings,
            federated_sessions: Vec::new(),
            federation_snapshots: HashMap::new(),
            media_prefs,
            mpv_settings,
            subtitle_settings,
            subtitle_font,
            home_prefs,
            theme_prefs,
            system_is_light: false,
            library_views: Vec::new(),
            active_view_id: "home".to_string(),
            selected_media_for_details: None,
            details_titles: Vec::new(),
            details_loading: false,
            details_seasons: Vec::new(),
            selected_season_id: None,
            details_episodes: Vec::new(),
            details_upcoming: Vec::new(),
            details_episodes_loading: false,
            selected_source: None,
            source_by_hand: false,
            selected_audio_stream_index: None,
            selected_subtitle_stream_index: None,
            details_more_menu_open: false,
            details_show_season_posters: false,
            details_season_dropdown_open: false,
            open_sort_dropdown: None,
            details_episode_search: String::new(),
            details_episodes_unwatched_only: false,
            details_episode_chunk: None,
            nav_back_stack: Vec::new(),
            nav_forward_stack: Vec::new(),
            content_generation: 0,
            launch_seed,
            is_loading_content: false,
            hero_items: Vec::new(),
            hero_index: 0,
            prev_hero_index: None,
            hero_transition_epoch: 0,
            hero_changed_at: None,
            hero_elapsed_ms: 0,
            hero_hover_mask: 0,
            hero_hovered: false,
            continue_watching: Vec::new(),
            next_up_shows: Vec::new(),
            recently_added: Vec::new(),
            recently_added_movies: Vec::new(),
            recently_added_shows: Vec::new(),
            recent_libraries: Vec::new(),
            movies_catalog: Vec::new(),
            shows_catalog: Vec::new(),
            youtube_catalog: Vec::new(),
            playlists_catalog: Vec::new(),
            playlists_loading: false,
            live_tv_channels: Vec::new(),
            live_tv_loading: false,
            live_tv_error: None,
            live_tv_loaded_at: None,
            live_tv_tuning: None,
            library_items: HashMap::new(),
            library_loading: HashMap::new(),
            library_loads: 0,
            movies_filter: CatalogFilterMode::All,
            movies_sort: CatalogSortBy::TitleAsc,
            movies_genre: None,
            movies_visible_limit: 80,
            shows_filter: CatalogFilterMode::All,
            shows_sort: CatalogSortBy::TitleAsc,
            shows_genre: None,
            shows_visible_limit: 80,
            custom_filter: CatalogFilterMode::All,
            custom_sort: CatalogSortBy::TitleAsc,
            custom_genre: None,
            custom_visible_limit: 80,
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
            music_drill_item: None,
            music_drill_items: Vec::new(),
            music_player: None,
            video_volume,
            music_volume: 85.0,
            music_muted: false,
            active_modal: initial_modal,
            context_menu: None,
            text_input_menu: None,
            active_inbuilt_player: None,
            active_pip_window: None,
            active_pip_session: None,
            active_external_sessions: Vec::new(),
            pip_release_sub: None,
            pip_placement,
            pip_placement_gen: 0,
            main_window_handle: None,
            full_screen_before_player: None,
            entering_full_screen: false,
            remote,
            season_scroll_epoch: 0,
            toast: None,
            next_toast_id: 1,
            recent_scroll_offset: 0.0,
            next_up_hidden: Vec::new(),
            row_removal: None,
            next_removal_id: 1,
            row_edits: 0,
            row_writes: Default::default(),
            startup: Default::default(),
        };

        state.next_up_hidden = state.cache.get_hidden_next_up();
        state.read_profile_links();
        state.restore_home();
        state.start_background_tasks(cx);
        state.follow_downloads(cx);
        if let Some(err) = cache_open_error {
            state.show_toast(
                trf(
                    "Couldn't open the CrustyFin database ({}). Running with a temporary cache, so sign-ins and settings won't be saved this session.",
                    &[&err],
                ),
                true,
                cx,
            );
        }
        state
    }

    fn start_background_tasks(&mut self, cx: &mut Context<Self>) {
        // Validate saved session & load content if present
        if self.active_session.is_some() {
            self.load_content(cx);
        } else {
            self.is_initializing = false;
        }

        // Connectivity monitor. Free while everything works: it only probes the server after a
        // transport failure was reported, or every 10 s while the server is marked offline.
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                if this.update(cx, |state, cx| state.tick_connectivity_monitor(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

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
        if self.active_view_id == DOWNLOADS_VIEW {
            return ViewCategory::Downloads;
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
        self.push_toast(message.into(), is_error, None, cx);
    }

    /// A toast with a button. It stays up longer, to leave time to use it.
    pub fn show_toast_with_action(
        &mut self,
        message: impl Into<String>,
        action: ToastAction,
        cx: &mut Context<Self>,
    ) {
        self.push_toast(message.into(), false, Some(action), cx);
    }

    fn push_toast(
        &mut self,
        message: String,
        is_error: bool,
        action: Option<ToastAction>,
        cx: &mut Context<Self>,
    ) {
        self.next_toast_id += 1;
        let toast_id = self.next_toast_id;
        let message_len = message.chars().count();
        self.toast = Some(ToastMessage {
            id: toast_id,
            message,
            is_error,
            action,
        });
        cx.notify();

        // Longer when there is something to press, or two sentences to read.
        let shown_ms = if action.is_some() || message_len > 70 { 7000 } else { 3500 };
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(shown_ms))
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

    fn tick_connectivity_monitor(&mut self, cx: &mut Context<Self>) {
        self.sync_remote();
        if !self.is_loading_content && !self.is_initializing && self.active_session.is_some() {
            self.tick_federation_members(crate::http::take_network_trouble(), cx);
            self.save_homes(cx);
        }
    }

    pub fn persist_from_cache(&mut self) {
        self.saved_servers = self.cache.get_saved_servers().unwrap_or_default();
        self.saved_profiles = self.cache.get_saved_profiles().unwrap_or_default();
        // Removing a profile or server also drops the shows it took off Next Up.
        self.next_up_hidden = self.cache.get_hidden_next_up();
    }

    pub fn endpoints_for_session(
        &self,
        session: &JellyfinSession,
    ) -> (Option<String>, Option<String>) {
        crate::library::endpoints_for_session(&self.saved_servers, session)
    }

    /// Open Profiles & Servers, on signing in to `sign_in_to` (a saved server's address) if
    /// given.
    pub fn open_profile_switcher(&mut self, sign_in_to: Option<String>, cx: &mut Context<Self>) {
        self.active_modal = Some(ActiveModal::ProfileSwitcher { sign_in_to });
        cx.notify();
    }

    /// Whether the top bar says Offline: set by the connectivity monitor after failed probes
    /// (with several servers, only when none can be reached), and not while the first answer
    /// after signing in or switching is still on its way.
    pub fn shows_offline(&self) -> bool {
        self.active_session.is_some()
            && !self.any_server_online()
            && !self.is_initializing
            && !(self.is_loading_content && !self.content_load_failed)
    }

    pub fn server_display_label(&self, server: &JellyfinServer) -> String {
        crate::library::server_display_label(&self.saved_servers, server)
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
                        tr("Local")
                    } else {
                        tr("Remote")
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

    /// Close the player and the small window. Each tells its server where it was.
    pub fn stop_players(&mut self, cx: &mut Context<Self>) {
        self.pip_release_sub = None;
        if let Some(prev_player) = self.active_inbuilt_player.take()
            && let Some((prev_sess, live_snap)) =
                prev_player.update(cx, |v, cx| v.close_from_state(cx))
        {
            self.stop_inbuilt_session(&prev_sess, &live_snap, false, cx);
        }
        if let Some(prev_pip) = self.active_pip_session.take() {
            let live_snap = prev_pip.player.snapshot();
            prev_pip.player.shutdown();
            self.stop_inbuilt_session(&prev_pip, &live_snap, false, cx);
        }
        if let Some(prev_win) = self.active_pip_window.take() {
            cx.defer(move |app| {
                let _ = prev_win.update(app, |_, win, _| {
                    win.remove_window();
                });
            });
        }
    }

    pub fn clear_server_session_content(&mut self, cx: &mut Context<Self>) {
        // Closing players report to the original server without starting new writes.
        self.federated_sessions.clear();
        // The next profile doesn't wait for this one's removals.
        self.row_writes = Default::default();
        self.remote.call_off();
        self.sync_remote();
        self.stop_players(cx);
        self.server_online = false;
        self.server_ping_ms = None;
        self.user_is_admin = None;
        self.public_users_cache.clear();
        crate::ui::widgets::media_card::set_server_badges(false);
        self.live_tv_channels.clear();
        self.live_tv_loaded_at = None;
        self.live_tv_error = None;
        self.live_tv_tuning = None;
        self.live_tv_loading = false;
        self.is_initializing = false;
        self.details_fetch_failed = false;
        self.details_episode_search.clear();
        self.details_season_dropdown_open = false;
        self.content_load_failed = false;
        self.active_view_id = "home".to_owned();
        // Another profile's libraries must not stand in for this one's.
        self.federation_snapshots.clear();
        self.startup = Default::default();
        self.library_views.clear();
        self.hero_items.clear();
        self.hero_index = 0;
        self.prev_hero_index = None;
        self.hero_transition_epoch = 0;
        self.hero_changed_at = None;
        self.hero_elapsed_ms = 0;
        self.hero_hover_mask = 0;
        self.hero_hovered = false;
        self.continue_watching.clear();
        self.next_up_shows.clear();
        self.row_removal = None;
        self.recently_added.clear();
        self.recently_added_movies.clear();
        self.recently_added_shows.clear();
        self.recent_libraries.clear();
        self.movies_catalog.clear();
        self.shows_catalog.clear();
        self.youtube_catalog.clear();
        self.library_items.clear();
        self.library_loading.clear();
        self.movies_filter = CatalogFilterMode::All;
        self.movies_genre = None;
        self.shows_filter = CatalogFilterMode::All;
        self.shows_genre = None;
        self.custom_filter = CatalogFilterMode::All;
        self.custom_genre = None;
        self.youtube_search.clear();
        self.clear_scoped_catalogs();
        if let Some(mp) = self.music_player.take() {
            let snap = mp.player.snapshot();
            mp.player.shutdown();
            let pos = effective_playback_stop_secs(
                snap.position_secs,
                snap.duration_secs,
                snap.file_loaded,
                snap.eof_reached,
                mp.reporter.initial_position_secs(),
            );
            if let Some(fut) = mp.reporter.stop_future(pos) {
                crate::tokio_rt::runtime().spawn(async move {
                    let _ = fut.await;
                });
            }
        }
        self.selected_media_for_details = None;
        self.details_loading = false;
        self.details_seasons.clear();
        self.selected_season_id = None;
        self.details_episodes.clear();
        self.details_upcoming.clear();
        self.details_episodes_loading = false;
        self.selected_source = None;
        self.source_by_hand = false;
        self.selected_audio_stream_index = None;
        self.selected_subtitle_stream_index = None;
        self.details_more_menu_open = false;
        self.context_menu = None;
        self.open_sort_dropdown = None;
        self.nav_back_stack.clear();
        self.nav_forward_stack.clear();
        self.recent_scroll_offset = 0.0;
    }

    pub fn activate_session(&mut self, session: JellyfinSession, cx: &mut Context<Self>) {
        let clean_url = normalize_server_url(&session.server_url);
        let switching_endpoint = self
            .active_session
            .as_ref()
            .map(|prev| !server_urls_equal(&prev.server_url, &clean_url))
            .unwrap_or(true);

        let mut norm_session = session;
        norm_session.server_url = clean_url.clone();
        if let Some(existing_srv) = self
            .saved_servers
            .iter()
            .find(|s| s.matches_url(&clean_url))
        {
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
        } else {
            self.show_toast(
                tr("Could not verify the saved server. Check its addresses."),
                true,
                cx,
            );
            return;
        }

        if self
            .cache
            .save_profile(
                &norm_session.server_url,
                &norm_session.user_id,
                &norm_session.username,
                &norm_session.token,
                norm_session.server_name.as_deref(),
                norm_session.server_id.as_deref(),
                norm_session.primary_image_tag.as_deref(),
            )
            .is_err()
            || self.cache.set_active_session(Some(&norm_session)).is_err()
        {
            self.show_toast(tr("Could not save the signed-in profile"), true, cx);
            return;
        }

        self.content_generation = self.content_generation.wrapping_add(1);
        self.clear_server_session_content(cx);
        self.active_session = Some(norm_session.clone());
        self.read_profile_links();
        self.session_auth_failed = false;
        self.media_prefs = self
            .cache
            .get_user_media_prefs(&norm_session.server_url, &norm_session.user_id);
        self.home_prefs = self
            .cache
            .get_user_home_prefs(&norm_session.server_url, &norm_session.user_id);
        crate::ui::theme::set_active_font_scale(self.home_prefs.font_scale.factor());
        self.active_view_id = "home".to_string();
        self.active_modal = None;
        self.persist_from_cache();
        self.load_content(cx);
        cx.notify();
    }

    /// `keep`: what the server hasn't heard yet waits until the same user signs in again.
    pub(super) fn sign_out(&mut self, keep: bool, cx: &mut Context<Self>) {
        self.content_generation = self.content_generation.wrapping_add(1);
        let leaving = self.session_for_origin(None);
        let left = self.leaves(&Leaving::SignOut);
        // What plays ends first: its last report, and giving back a channel, need the sign-in.
        self.clear_server_session_content(cx);
        if let Some(sess) = leaving {
            let jf = self.jellyfin.clone();
            let u = sess.server_url.clone();
            let t = sess.token.clone();
            cx.spawn(async move |_: WeakEntity<Self>, _cx| {
                let _ = crate::tokio_rt::run_tokio(async move {
                    crustyfin_core::reporter::wait_for_stops(&t).await;
                    jf.logout_session(&u, &t).await
                })
                .await;
            })
            .detach();
        }
        if !keep
            && let Some((server, Some(user))) = &left
        {
            self.progress.forget_user(server, user);
        }
        let delete_failed = self.active_session.as_ref().is_some_and(|sess| {
            self.cache
                .delete_profile(Some(&sess.server_url), &sess.user_id)
                .is_err()
        });
        if self.cache.set_active_session(None).is_err() || delete_failed {
            self.show_toast(
                tr("Could not remove the saved sign-in from this device"),
                true,
                cx,
            );
        }
        self.active_session = None;
        self.read_profile_links();
        self.session_auth_failed = false;
        self.user_is_admin = None;
        self.server_ping_ms = None;
        self.server_version = None;
        self.is_loading_content = false;
        self.home_prefs = crate::backend::models::UserHomePreferences::default();
        self.persist_from_cache();
        if self.saved_servers.is_empty() {
            self.active_modal = Some(ActiveModal::StartupWizard);
            cx.notify();
        } else {
            self.open_profile_switcher(None, cx);
        }
    }

    /// Load the Home rows and catalogs from every server being shown (just the signed-in one
    /// unless the Unified Library is on), each failing over between its LAN and remote address.
    pub fn load_content(&mut self, cx: &mut Context<Self>) {
        if self.active_session.is_none() || self.session_auth_failed {
            return;
        }
        self.rebuild_federation_pool();
        self.sync_downloads();
        let req_gen = self.content_generation;
        self.is_loading_content = true;
        self.startup.given_up.clear();
        self.startup.early.clear();
        self.startup.changes.clear();
        let jf = self.jellyfin.clone();
        self.load_epoch = self.load_epoch.wrapping_add(1);
        let epoch = self.load_epoch;
        let edits = self.settled_edits();
        let targets = self.member_targets();
        // Each server tells of its Home rows first, then of everything.
        let mut left = targets.len();
        let (tell, mut arrived) = futures::channel::mpsc::unbounded();
        for target in targets {
            let (jf, tell) = (jf.clone(), tell.clone());
            crate::tokio_rt::runtime().spawn(async move {
                let first = tell.clone();
                let home = move |home| {
                    let _ = first.unbounded_send((false, home));
                };
                let whole = crate::library::load_member_telling(jf, target, home).await;
                let _ = tell.unbounded_send((true, whole));
            });
        }
        drop(tell);
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            use futures::StreamExt;
            while let Some((whole, snap)) = arrived.next().await {
                if !this
                    .update(cx, |state, cx| {
                        if state.content_generation != req_gen || state.load_epoch != epoch {
                            return false;
                        }
                        if whole {
                            left -= 1;
                            state.is_loading_content = left > 0;
                            state.apply_member_snapshot(state.caught_up(snap), edits, cx);
                        } else {
                            state.apply_home_snapshot(snap, edits, cx);
                        }
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
    }

    /// Load the Music tab from every server whose music library it shows.
    pub fn load_music_catalog(&mut self, cx: &mut Context<Self>) {
        if self.active_session.is_none() {
            return;
        }
        let req_gen = self.content_generation;
        let view_epoch = self.view_epoch;
        let Some(view) = self
            .active_library_view()
            .filter(|v| classify_library(v) == ViewCategory::Music)
        else {
            return;
        };
        let sources = view.targets();

        self.music_loading = true;
        cx.notify();

        let jf = self.jellyfin.clone();
        let pool = self.pool_view();

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let parts = crate::tokio_rt::run_tokio(async move {
                let futs: Vec<_> = sources
                    .into_iter()
                    .filter_map(|(server_id, view_id)| {
                        let (tag, sess) = pool.get(Some(&server_id))?.clone();
                        let jf = jf.clone();
                        Some(async move {
                            let (url, uid, tok) = (sess.server_url, sess.user_id, sess.token);
                            let p = Some(view_id.as_str());
                            let (albums, sug, art, aart, pl, songs, genres, cols) = tokio::join!(
                                jf.fetch_library_media(
                                    &url,
                                    &uid,
                                    &tok,
                                    p,
                                    Some("music_albums"),
                                    None
                                ),
                                jf.fetch_latest_media(&url, &uid, &tok, p, 32),
                                jf.fetch_music_artists_typed(&url, &uid, p, false, &tok),
                                jf.fetch_music_artists_typed(&url, &uid, p, true, &tok),
                                jf.fetch_library_media(
                                    &url,
                                    &uid,
                                    &tok,
                                    p,
                                    Some("playlists"),
                                    None
                                ),
                                jf.fetch_library_media(
                                    &url,
                                    &uid,
                                    &tok,
                                    p,
                                    Some("music_songs"),
                                    None
                                ),
                                jf.fetch_music_genres(&url, &uid, p, &tok),
                                jf.fetch_library_media(
                                    &url,
                                    &uid,
                                    &tok,
                                    p,
                                    Some("collections"),
                                    None
                                ),
                            );
                            let items = |r: anyhow::Result<Vec<MediaItem>>| {
                                let mut list = r.unwrap_or_default();
                                crate::backend::federation::tag_items(&mut list, &tag);
                                list
                            };
                            let artists = |r: anyhow::Result<Vec<MusicArtist>>| {
                                let mut list = r.unwrap_or_default();
                                crate::backend::federation::tag_artists(&mut list, &tag);
                                list
                            };
                            MusicPart {
                                albums: items(albums),
                                suggestions: items(sug),
                                artists: artists(art),
                                album_artists: artists(aart),
                                playlists: items(pl),
                                songs: items(songs),
                                genres: genres.unwrap_or_default(),
                                collections: items(cols),
                            }
                        })
                    })
                    .collect();
                futures::future::join_all(futs).await
            })
            .await;

            let _ = this.update(cx, |state, cx| {
                if state.content_generation != req_gen || state.view_epoch != view_epoch {
                    return;
                }
                use crate::backend::federation as fed;
                let titled = |lists: Vec<Vec<MediaItem>>| {
                    let mut all: Vec<MediaItem> = lists.into_iter().flatten().collect();
                    fed::sort_by_title(&mut all);
                    all
                };
                let by_name = |lists: Vec<Vec<MusicArtist>>| {
                    let mut all = fed::merge_artists(lists);
                    all.sort_by_cached_key(|a| a.name.to_lowercase());
                    all
                };
                let mut albums = Vec::new();
                let mut suggestions = Vec::new();
                let mut artists = Vec::new();
                let mut album_artists = Vec::new();
                let mut playlists = Vec::new();
                let mut songs = Vec::new();
                let mut genres = Vec::new();
                let mut collections = Vec::new();
                for part in parts {
                    albums.push(part.albums);
                    suggestions.push(part.suggestions);
                    artists.push(part.artists);
                    album_artists.push(part.album_artists);
                    playlists.push(part.playlists);
                    songs.push(part.songs);
                    genres.push(part.genres);
                    collections.push(part.collections);
                }
                state.music_albums = {
                    let multi = albums.len() > 1;
                    let mut m = fed::merge_catalog(albums);
                    if multi {
                        fed::sort_by_title(&mut m);
                    }
                    m
                };
                state.music_suggestions = fed::merge_recent(suggestions, 32);
                state.music_artists = crate::library::combine(artists, by_name);
                state.music_album_artists = crate::library::combine(album_artists, by_name);
                state.music_playlists = crate::library::combine(playlists, titled);
                state.music_songs = crate::library::combine(songs, titled);
                state.music_genres = crate::library::combine(genres, fed::merge_genres);
                state.music_collections = crate::library::combine(collections, titled);
                state.music_loading = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn clear_music_drill(&mut self) {
        self.music_drill_title = None;
        self.music_drill_subtitle = None;
        self.music_drill_item = None;
        self.music_drill_items.clear();
    }

    /// Load the Live TV guide from every server with Live TV.
    pub fn load_live_tv(&mut self, cx: &mut Context<Self>) {
        if self.active_session.is_none() {
            return;
        }
        let req_gen = self.content_generation;
        let availability_epoch = self.availability_epoch;
        self.live_tv_loading = true;
        cx.notify();
        let jf = self.jellyfin.clone();
        let pool = self.pool_view();
        // Servers with a Live TV library; every server while the libraries aren't known yet.
        let live_servers: HashSet<String> = self
            .library_views
            .iter()
            .filter(|v| classify_library(v) == ViewCategory::LiveTv)
            .flat_map(|v| {
                v.federated_sources
                    .iter()
                    .map(|s| s.server_id.clone())
                    .chain(v.origin_server_id.clone())
                    .collect::<Vec<_>>()
            })
            .collect();
        let targets: Vec<_> = pool
            .members()
            .iter()
            .filter(|(t, _)| {
                pool.members().len() == 1 || live_servers.is_empty() || live_servers.contains(&t.server_id)
            })
            .cloned()
            .collect();
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let res = crate::tokio_rt::run_tokio(async move {
                let results = futures::future::join_all(targets.into_iter().map(|(tag, sess)| {
                    let jf = jf.clone();
                    async move {
                        let mut channels = jf
                            .get_live_tv_channels(&sess.server_url, &sess.user_id, &sess.token)
                            .await?;
                        crate::backend::federation::tag_channels(&mut channels, &tag);
                        anyhow::Ok(channels)
                    }
                }))
                .await;
                let mut channels = Vec::new();
                let mut first_err = None;
                let mut any_ok = false;
                for r in results {
                    match r {
                        Ok(list) => {
                            any_ok = true;
                            channels.extend(list);
                        }
                        Err(e) if first_err.is_none() => first_err = Some(e),
                        Err(_) => {}
                    }
                }
                match first_err {
                    Some(e) if !any_ok => Err(e),
                    _ => Ok(channels),
                }
            })
            .await;
            let _ = this.update(cx, |state, cx| {
                if state.content_generation != req_gen || state.availability_epoch != availability_epoch {
                    return;
                }
                state.live_tv_loading = false;
                match res {
                    Ok(channels) => {
                        state.live_tv_channels = channels;
                        state.live_tv_error = None;
                        state.live_tv_loaded_at = Some(Instant::now());
                    }
                    Err(e) => {
                        state.live_tv_error =
                            Some(crate::backend::jellyfin::user_facing_error(&e));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks the server to tune `channel`, then plays it like any other video.
    pub fn play_live_channel(&mut self, channel: LiveTvChannel, cx: &mut Context<Self>) {
        let pool = self.pool_view();
        let Some((tag, sess)) = pool.get(channel.origin_server_id.as_deref()).cloned() else {
            self.show_toast(tr("Connect to a server first"), true, cx);
            return;
        };
        if self.live_tv_tuning.is_some() {
            return;
        }
        self.live_tv_tuning = Some(channel.ui_key());
        let order = self.remote.call_off();
        self.show_toast(trf("Tuning {}…", &[&channel.name]), false, cx);
        let jf = self.jellyfin.clone();
        let channel_id = channel.id.clone();
        let generation = self.content_generation;
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let server_url = sess.server_url.clone();
            let res = crate::tokio_rt::run_tokio(async move {
                jf.open_live_stream(&sess.server_url, &sess.user_id, &channel_id, &sess.token)
                    .await
            })
            .await;
            let _ = this.update(cx, |state, cx| {
                if state.content_generation != generation { return; }
                state.live_tv_tuning = None;
                cx.notify();
                if !state.remote.is_newest(order) { return; }
                match res {
                    Ok(tuned) => {
                        let mut item = normalize_jellyfin_item(
                            &serde_json::json!({
                                "Id": channel.id,
                                "Name": channel.name,
                                "Type": "TvChannel",
                                "Overview": channel.program.as_ref().map(|p| p.name.clone()).unwrap_or_default(),
                            }),
                            &server_url,
                        );
                        crate::backend::federation::tag_item(&mut item, &tag);
                        let prefs = state.media_prefs.clone();
                        let mpv_cfg = state.mpv_settings.clone();
                        state.spawn_mpv_for_item(
                            item, None, None, None, false, prefs, mpv_cfg,
                            PlayedAs::Channel(tuned), cx,
                        );
                    }
                    Err(e) => {
                        state.show_toast(crate::backend::jellyfin::user_facing_error(&e), true, cx);
                    }
                }
            });
        })
        .detach();
    }

    pub fn load_playlists_catalog(&mut self, cx: &mut Context<Self>) {
        if self.active_session.is_none() {
            return;
        }
        let req_gen = self.content_generation;
        let view_epoch = self.view_epoch;
        let pool = self.pool_view();
        let Some(view) = self
            .active_library_view()
            .filter(|v| classify_library(v) == ViewCategory::Playlists)
        else {
            return;
        };
        let sources = view.targets();

        self.playlists_loading = true;
        cx.notify();

        let jf = self.jellyfin.clone();

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let lists = crate::tokio_rt::run_tokio(async move {
                pool.fan_out(sources, move |_, sess, view_id| {
                    let jf = jf.clone();
                    async move {
                        let parent = Some(view_id.as_str()).filter(|v| !v.is_empty());
                        jf.fetch_library_media(
                            &sess.server_url,
                            &sess.user_id,
                            &sess.token,
                            parent,
                            Some("playlists"),
                            None,
                        )
                        .await
                    }
                })
                .await
            })
            .await;

            let _ = this.update(cx, |state, cx| {
                if state.content_generation != req_gen || state.view_epoch != view_epoch {
                    return;
                }
                state.playlists_catalog = crate::library::combine(lists, |l| {
                    let mut all: Vec<MediaItem> = l.into_iter().flatten().collect();
                    crate::backend::federation::sort_by_title(&mut all);
                    all
                });
                state.playlists_loading = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn active_library_view(&self) -> Option<&LibraryView> {
        self.library_views
            .iter()
            .find(|v| v.id == self.active_view_id)
    }

    pub fn active_view_title(&self, fallback: &str) -> String {
        self.active_library_view()
            .map(|v| v.name.clone())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| fallback.to_string())
    }

    pub fn active_movies_items(&self) -> &[MediaItem] {
        if let Some(items) = self.library_items.get(&self.active_view_id) {
            return items;
        }
        &self.movies_catalog
    }

    pub fn active_movies_loading(&self) -> bool {
        self.library_loading.contains_key(&self.active_view_id)
            || ((self.is_loading_content || self.is_initializing)
                && self.active_movies_items().is_empty())
    }

    pub fn active_shows_items(&self) -> &[MediaItem] {
        if let Some(items) = self.library_items.get(&self.active_view_id) {
            return items;
        }
        &self.shows_catalog
    }

    pub fn active_shows_loading(&self) -> bool {
        self.library_loading.contains_key(&self.active_view_id)
            || ((self.is_loading_content || self.is_initializing)
                && self.active_shows_items().is_empty())
    }

    pub fn active_youtube_items(&self) -> &[MediaItem] {
        if let Some(items) = self.library_items.get(&self.active_view_id) {
            return items;
        }
        // It holds the first library's videos, so another one waits for its own.
        if self.several_libraries(ViewCategory::YouTube) {
            return &[];
        }
        &self.youtube_catalog
    }

    fn several_libraries(&self, category: ViewCategory) -> bool {
        let views = self.library_views.iter();
        views.filter(|v| classify_library(v) == category).count() > 1
    }

    pub fn active_custom_items(&self) -> &[MediaItem] {
        self.library_items
            .get(&self.active_view_id)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    pub fn active_custom_loading(&self) -> bool {
        self.library_loading.contains_key(&self.active_view_id)
            || self
                .active_library_view()
                .is_some_and(|view| self.view_still_connecting(view))
    }

    pub fn ordered_nav_views(&self) -> Vec<(LibraryView, bool)> {
        let hidden: HashSet<&str> = self
            .home_prefs
            .hidden_nav_views
            .iter()
            .map(|s| s.as_str())
            .collect();
        let ordered = self.home_prefs.in_tab_order(&self.library_views).into_iter();
        ordered
            .map(|v| {
                let visible = !hidden.contains(v.id.as_str());
                (v, visible)
            })
            .collect()
    }

    pub fn visible_nav_views(&self) -> Vec<LibraryView> {
        self.ordered_nav_views()
            .into_iter()
            .filter_map(|(view, visible)| if visible { Some(view) } else { None })
            .collect()
    }

    pub fn set_nav_view_visible(&mut self, view_id: &str, visible: bool, cx: &mut Context<Self>) {
        self.home_prefs = self.home_prefs.normalized();
        if visible {
            self.home_prefs
                .hidden_nav_views
                .retain(|id| id != view_id);
        } else {
            if !self
                .home_prefs
                .hidden_nav_views
                .iter()
                .any(|id| id == view_id)
            {
                self.home_prefs.hidden_nav_views.push(view_id.to_string());
            }
            if self.active_view_id == view_id {
                self.active_view_id = "home".to_string();
            }
        }
        self.save_home_prefs();
        cx.notify();
    }

    pub fn move_nav_view(&mut self, view_id: &str, delta: isize, cx: &mut Context<Self>) {
        let mut order: Vec<String> = self
            .ordered_nav_views()
            .into_iter()
            .map(|(v, _)| v.id)
            .collect();
        let Some(pos) = order.iter().position(|id| id == view_id) else {
            return;
        };
        let target = pos as isize + delta;
        if target < 0 || target >= order.len() as isize {
            return;
        }
        let item = order.remove(pos);
        order.insert(target as usize, item);
        self.home_prefs.nav_view_order = order;
        self.home_prefs = self.home_prefs.normalized();
        self.save_home_prefs();
        cx.notify();
    }

    pub fn reset_nav_views(&mut self, cx: &mut Context<Self>) {
        self.home_prefs.hidden_nav_views.clear();
        self.home_prefs.nav_view_order.clear();
        self.home_prefs = self.home_prefs.normalized();
        self.save_home_prefs();
        cx.notify();
    }

    /// Load one library tab, from every server whose library it shows.
    pub fn load_library_view_items(&mut self, view: LibraryView, cx: &mut Context<Self>) {
        if self.active_session.is_none() {
            return;
        }
        if self.library_loading.contains_key(&view.id) {
            return;
        }
        let req_gen = self.content_generation;
        let availability_epoch = self.availability_epoch;
        self.library_loads += 1;
        let number = self.library_loads;
        let changes = Vec::new();
        self.library_loading.insert(view.id.clone(), LibraryLoad { number, changes });
        cx.notify();

        let jf = self.jellyfin.clone();
        let pool = self.pool_view();
        let kind = match classify_library(&view) {
            ViewCategory::YouTube => Some("youtube".to_string()),
            _ => view.collection_type.clone(),
        };
        let sources = view.targets();

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let failed = Arc::new(AtomicBool::new(false));
            let failure = failed.clone();
            let lists = crate::tokio_rt::run_tokio(async move {
                pool.fan_out(sources, move |_, sess, view_id| {
                    let jf = jf.clone();
                    let kind = kind.clone();
                    let failure = failure.clone();
                    async move {
                        jf.fetch_library_media(
                            &sess.server_url,
                            &sess.user_id,
                            &sess.token,
                            Some(&view_id),
                            kind.as_deref(),
                            None,
                        )
                        .await
                        .inspect_err(|_| failure.store(true, Ordering::Relaxed))
                    }
                })
                .await
            })
            .await;

            let _ = this.update(cx, |state, cx| {
                if state.content_generation != req_gen
                    || state.availability_epoch != availability_epoch
                {
                    return;
                }
                let loading = &mut state.library_loading;
                if loading.get(&view.id).is_none_or(|load| load.number != number) {
                    return;
                }
                let changes = loading.remove(&view.id).map(|load| load.changes);
                cx.notify();
                // What a refresh couldn't get stays as it was.
                if (failed.load(Ordering::Relaxed) || lists.is_empty())
                    && state.library_items.contains_key(&view.id)
                {
                    return;
                }
                let mut items = {
                    let multi = lists.len() > 1;
                    let mut merged = crate::backend::federation::merge_catalog(lists);
                    if multi {
                        crate::backend::federation::sort_by_title(&mut merged);
                    }
                    merged
                };
                for (server, id, change) in changes.into_iter().flatten() {
                    items.iter_mut().for_each(|m| change.apply_to(m, &server, &id));
                }
                forget_catalog_memos();
                state.library_items.insert(view.id.clone(), items);
            });
        })
        .detach();
    }

    /// Load the open library's own list again; it stays until the new one is there. Other
    /// libraries are loaded when they are opened.
    fn refresh_library_items(&mut self, cx: &mut Context<Self>) {
        let open = self.active_library_view().cloned().filter(|v| {
            self.library_items.contains_key(&v.id) || self.library_loading.contains_key(&v.id)
        });
        self.library_loading.clear();
        self.library_items
            .retain(|id, _| open.as_ref().is_some_and(|v| v.id == *id));
        if let Some(view) = open {
            self.load_library_view_items(view, cx);
        }
    }

    fn capture_nav_entry(&self) -> NavHistoryEntry {
        NavHistoryEntry {
            active_view_id: self.active_view_id.clone(),
            details_item: self.selected_media_for_details.clone(),
            selected_season_id: self.selected_season_id.clone(),
            music_sub_view: self.music_sub_view,
            music_drill: self.music_drill_title.as_ref().map(|title| MusicDrillSnapshot {
                title: title.clone(),
                subtitle: self.music_drill_subtitle.clone(),
                item: self.music_drill_item.clone(),
                items: self.music_drill_items.clone(),
            }),
        }
    }

    fn same_nav_location(a: &NavHistoryEntry, b: &NavHistoryEntry) -> bool {
        a.active_view_id == b.active_view_id
            && a.details_item
                .as_ref()
                .map(|m| (&m.origin_server_id, &m.id))
                == b.details_item
                    .as_ref()
                    .map(|m| (&m.origin_server_id, &m.id))
            && a.music_sub_view == b.music_sub_view
            && a.music_drill.as_ref().map(|d| d.title.as_str())
                == b.music_drill.as_ref().map(|d| d.title.as_str())
    }

    /// Record the current location onto the Back stack (and clear Forward) before navigating.
    pub fn push_nav_history(&mut self) {
        let snap = self.capture_nav_entry();
        nav_push_entry(&mut self.nav_back_stack, &mut self.nav_forward_stack, snap);
    }

    fn clear_scoped_catalogs(&mut self) {
        self.view_epoch = self.view_epoch.wrapping_add(1);
        self.playlists_catalog.clear();
        self.playlists_loading = false;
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
        self.clear_music_drill();
    }

    fn invalidate_scoped_views(&mut self, cx: &mut Context<Self>) {
        self.availability_epoch = self.availability_epoch.wrapping_add(1);
        self.clear_scoped_catalogs();
        self.library_items.clear();
        self.library_loading.clear();
        self.live_tv_channels.clear();
        self.live_tv_loaded_at = None;
        self.live_tv_loading = false;
        if self.active_view_id != "home" {
            self.ensure_active_view_loaded(cx);
        }
        if let Some(item) = self.selected_media_for_details.clone() {
            if self.still_connecting(&item) {
                // The page waits for its own server.
            } else if item.is_person() {
                // Every connected server is asked, by name when the person's own is offline.
                if self.pool_view().members().is_empty() {
                    self.close_details(cx);
                } else {
                    self.load_details_no_history(item, None, cx);
                }
            } else if self.pool_view().playback_target(&item, None).is_some()
                || self.is_on_disk(&item)
            {
                self.load_details_no_history(item, self.selected_season_id.clone(), cx);
            } else {
                self.close_details(cx);
            }
        }
    }

    fn ensure_active_view_loaded(&mut self, cx: &mut Context<Self>) {
        let active_view = self.active_library_view().cloned();
        let cat = self.active_view_category();
        if let Some(view) = active_view.as_ref().filter(|v| self.view_still_connecting(v)) {
            self.wait_to_load_view(view.id.clone(), cx);
            return;
        }
        match cat {
            ViewCategory::Movies | ViewCategory::TvShows | ViewCategory::YouTube => {
                let catalog_empty = match cat {
                    ViewCategory::Movies => self.movies_catalog.is_empty(),
                    ViewCategory::TvShows => self.shows_catalog.is_empty(),
                    // An only YouTube library comes with Home.
                    _ => false,
                };
                let multi_libraries = self.several_libraries(cat);
                // An only library is on its way with everything else while that loads.
                let on_its_way = !multi_libraries && self.is_loading_content;
                if let Some(view) = active_view
                    && (multi_libraries || catalog_empty)
                    && !on_its_way
                    && !self.library_items.contains_key(&view.id)
                {
                    self.load_library_view_items(view, cx);
                }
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
            ViewCategory::LiveTv => {
                // What's on changes all the time, so refresh the guide when it's a minute old.
                let stale = self
                    .live_tv_loaded_at
                    .is_none_or(|t| t.elapsed() > Duration::from_secs(60));
                if stale && !self.live_tv_loading {
                    self.load_live_tv(cx);
                }
            }
            ViewCategory::Other => {
                if let Some(view) = active_view
                    && !self.library_items.contains_key(&view.id)
                {
                    self.load_library_view_items(view, cx);
                }
            }
            _ => {}
        }
    }

    /// Show the open tab as loading until its server has answered, then load it.
    fn wait_to_load_view(&mut self, view_id: String, cx: &mut Context<Self>) {
        match self.active_view_category() {
            ViewCategory::Music => self.music_loading = true,
            ViewCategory::Playlists => self.playlists_loading = true,
            ViewCategory::LiveTv => self.live_tv_loading = true,
            // The others count as loading while `view_still_connecting`.
            _ => {}
        }
        let availability_epoch = self.availability_epoch;
        self.wait_for_server(Wait::View, move |state, cx| {
            // Every tab is loaded again when a server comes or goes.
            if state.availability_epoch != availability_epoch {
                return;
            }
            state.live_tv_loading = false;
            if state.active_view_id == view_id {
                state.music_loading = false;
                state.playlists_loading = false;
                state.ensure_active_view_loaded(cx);
            }
        });
        cx.notify();
    }

    fn apply_nav_entry(&mut self, entry: NavHistoryEntry, cx: &mut Context<Self>) {
        self.clear_hero_hover();
        self.context_menu = None;
        self.details_more_menu_open = false;
        self.details_season_dropdown_open = false;
        self.open_sort_dropdown = None;
        if self.active_view_id != entry.active_view_id {
            self.clear_scoped_catalogs();
        }
        self.active_view_id = entry.active_view_id;
        self.music_sub_view = entry.music_sub_view;
        if let Some(drill) = entry.music_drill {
            self.music_drill_title = Some(drill.title);
            self.music_drill_subtitle = drill.subtitle;
            self.music_drill_item = drill.item;
            self.music_drill_items = drill.items;
        } else {
            self.clear_music_drill();
        }
        self.ensure_active_view_loaded(cx);
        if let Some(item) = entry.details_item {
            self.load_details_no_history(item, entry.selected_season_id, cx);
        } else {
            self.selected_media_for_details = None;
            self.details_loading = false;
            self.details_fetch_failed = false;
            cx.notify();
        }
    }

    pub fn navigate_back(&mut self, cx: &mut Context<Self>) -> bool {
        let cur = self.capture_nav_entry();
        if let Some(prev) = nav_pop_back(&mut self.nav_back_stack, &mut self.nav_forward_stack, cur) {
            self.apply_nav_entry(prev, cx);
            return true;
        }
        if self.selected_media_for_details.is_some() {
            let cur = self.capture_nav_entry();
            self.nav_forward_stack.push(cur);
            self.close_details(cx);
            return true;
        }
        if self.music_drill_title.is_some() {
            let cur = self.capture_nav_entry();
            self.nav_forward_stack.push(cur);
            self.clear_music_drill();
            cx.notify();
            return true;
        }
        false
    }

    pub fn navigate_forward(&mut self, cx: &mut Context<Self>) -> bool {
        let cur = self.capture_nav_entry();
        if let Some(next) = nav_pop_forward(&mut self.nav_back_stack, &mut self.nav_forward_stack, cur) {
            self.apply_nav_entry(next, cx);
            return true;
        }
        false
    }

    pub fn select_nav_view(&mut self, view_id: impl Into<String>, cx: &mut Context<Self>) {
        let id = view_id.into();
        let already_there = self.active_view_id == id
            && self.selected_media_for_details.is_none()
            && self.music_drill_title.is_none();
        if !already_there {
            self.push_nav_history();
        }
        if self.active_view_id != id {
            self.clear_scoped_catalogs();
        }
        self.active_view_id = id;
        self.clear_hero_hover();
        self.selected_media_for_details = None;
        self.details_more_menu_open = false;
        self.context_menu = None;
        self.open_sort_dropdown = None;
        // A fresh visit starts each catalog from the top with no genre filter.
        match self.active_view_category() {
            ViewCategory::Movies => {
                self.movies_visible_limit = 80;
                self.movies_genre = None;
            }
            ViewCategory::TvShows => {
                self.shows_visible_limit = 80;
                self.shows_genre = None;
            }
            ViewCategory::Music => self.clear_music_drill(),
            ViewCategory::Other => {
                self.custom_visible_limit = 80;
                self.custom_genre = None;
                self.custom_filter = CatalogFilterMode::All;
            }
            _ => {}
        }
        self.ensure_active_view_loaded(cx);
        cx.notify();
    }

    pub fn save_home_prefs(&self) {
        if let Some(sess) = &self.active_session {
            let _ = self
                .cache
                .set_user_home_prefs(&sess.server_url, &sess.user_id, &self.home_prefs);
        }
    }

    /// Remembers where the picture-in-picture window now is. A move or resize reports every step,
    /// so it is saved once it has stayed put for a moment.
    pub fn note_pip_placement(&mut self, placement: PipPlacement, cx: &mut Context<Self>) {
        if !placement.is_usable() || self.pip_placement.as_ref() == Some(&placement) {
            return;
        }
        self.pip_placement = Some(placement);
        self.pip_placement_gen = self.pip_placement_gen.wrapping_add(1);
        let generation = self.pip_placement_gen;
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            let _ = this.update(cx, |state, _cx| {
                if state.pip_placement_gen != generation {
                    return;
                }
                if let Some(placement) = &state.pip_placement
                    && let Err(e) = state.cache.set_pip_placement(placement)
                {
                    log::warn!("could not save where the picture-in-picture window is: {e}");
                }
            });
        })
        .detach();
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
        let loaded = RecentChoices::of(&self.home_prefs);
        self.home_prefs = self.home_prefs.normalized();
        if let Some(sec) = self.home_prefs.sections.iter_mut().find(|s| s.kind == kind) {
            sec.enabled = enabled;
        }
        self.save_home_prefs();
        self.load_what_recent_lacks(loaded, cx);
        cx.notify();
    }

    pub fn set_hide_watched_recent(&mut self, hide: bool, cx: &mut Context<Self>) {
        let loaded = RecentChoices::of(&self.home_prefs);
        self.home_prefs.hide_watched_recent = hide;
        self.save_home_prefs();
        self.load_what_recent_lacks(loaded, cx);
        cx.notify();
    }

    /// Give a library its row under Recently Added by Library, or take it away.
    pub fn set_recent_library(&mut self, view: &LibraryView, shown: bool, cx: &mut Context<Self>) {
        self.home_prefs.set_recent_library(view, shown);
        self.save_home_prefs();
        cx.notify();
    }

    /// Give a library its card in Home's row of libraries, or take it away.
    pub fn set_home_library(&mut self, view: &LibraryView, shown: bool, cx: &mut Context<Self>) {
        self.home_prefs.set_home_library(view, shown);
        self.save_home_prefs();
        cx.notify();
    }

    /// Load Home again if the settings now want titles that weren't asked for with `loaded`.
    fn load_what_recent_lacks(&mut self, loaded: RecentChoices, cx: &mut Context<Self>) {
        if RecentChoices::of(&self.home_prefs).needs_reload(loaded) {
            self.load_content(cx);
        }
    }

    pub fn set_shows_next_up_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.home_prefs = self.home_prefs.normalized();
        self.home_prefs.shows_next_up = visible;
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
        let keep_font = self.home_prefs.font_scale;
        let keep_home_hero = self.home_prefs.home_hero_height_pct;
        let keep_details_hero = self.home_prefs.details_hero_height_pct;
        let keep_card_size = self.home_prefs.home_card_size_pct;
        let keep_hidden = self.home_prefs.hidden_nav_views.clone();
        let keep_order = self.home_prefs.nav_view_order.clone();
        let loaded = RecentChoices::of(&self.home_prefs);
        self.home_prefs = UserHomePreferences::default();
        self.home_prefs.ui_scale = keep_scale;
        self.home_prefs.font_scale = keep_font;
        self.home_prefs.home_hero_height_pct = keep_home_hero;
        self.home_prefs.details_hero_height_pct = keep_details_hero;
        self.home_prefs.home_card_size_pct = keep_card_size;
        self.home_prefs.hidden_nav_views = keep_hidden;
        self.home_prefs.nav_view_order = keep_order;
        crate::ui::theme::set_active_font_scale(keep_font.factor());
        self.save_home_prefs();
        self.load_what_recent_lacks(loaded, cx);
        cx.notify();
    }

    pub fn set_ui_scale(&mut self, scale: UiScaleMode, cx: &mut Context<Self>) {
        self.home_prefs.ui_scale = scale;
        self.save_home_prefs();
        cx.notify();
    }

    pub fn set_font_scale(&mut self, font_scale: FontScaleMode, cx: &mut Context<Self>) {
        self.home_prefs.font_scale = font_scale;
        crate::ui::theme::set_active_font_scale(font_scale.factor());
        self.save_home_prefs();
        cx.notify();
    }

    pub fn set_home_hero_height_pct(&mut self, pct: u8, cx: &mut Context<Self>) {
        self.home_prefs.home_hero_height_pct = pct.clamp(HERO_HEIGHT_PCT_MIN, HERO_HEIGHT_PCT_MAX);
        self.save_home_prefs();
        cx.notify();
    }

    /// Show the interface in `lang`, now and from the next start.
    pub fn set_ui_language(&mut self, lang: crate::i18n::Language, cx: &mut Context<Self>) {
        crate::i18n::set_language(lang);
        if let Err(err) = self.cache.set_setting(UI_LANGUAGE_KEY, lang.code()) {
            log::warn!("could not save the interface language: {err:#}");
        }
        // Unified tabs named by their kind ("Movies") take the new language's name.
        if self.federation_settings.enabled
            && self.federation_settings.combine_libraries_by_type
            && !self.federation_snapshots.is_empty()
        {
            self.rebuild_merged_content();
        }
        cx.refresh_windows();
        cx.notify();
    }

    pub fn set_home_hover_info(&mut self, on: bool, cx: &mut Context<Self>) {
        self.home_prefs = self.home_prefs.normalized();
        self.home_prefs.home_hover_info = on;
        self.save_home_prefs();
        cx.notify();
    }

    pub fn set_home_card_size_pct(&mut self, pct: u8, cx: &mut Context<Self>) {
        self.home_prefs.home_card_size_pct =
            crate::backend::models::normalize_home_card_pct(pct);
        self.save_home_prefs();
        cx.notify();
    }

    pub fn set_details_hero_height_pct(&mut self, pct: u8, cx: &mut Context<Self>) {
        self.home_prefs.details_hero_height_pct = pct.clamp(HERO_HEIGHT_PCT_MIN, HERO_HEIGHT_PCT_MAX);
        self.save_home_prefs();
        cx.notify();
    }

    pub fn apply_active_theme(&self) {
        crate::ui::theme::apply_theme_preferences(&self.theme_prefs, self.system_is_light);
        crate::ui::theme::set_active_font_scale(self.home_prefs.font_scale.factor());
    }

    fn save_and_apply_theme(&mut self, cx: &mut Context<Self>) {
        self.theme_prefs = self.theme_prefs.normalized();
        let _ = self.cache.set_theme_preferences(&self.theme_prefs);
        self.apply_active_theme();
        cx.notify();
    }

    pub fn set_system_is_light(&mut self, is_light: bool, cx: &mut Context<Self>) {
        if self.system_is_light != is_light {
            self.system_is_light = is_light;
            self.apply_active_theme();
            cx.notify();
        }
    }

    pub fn set_theme_color_scheme(&mut self, mode: ColorSchemeMode, cx: &mut Context<Self>) {
        self.theme_prefs.color_scheme = mode;
        self.save_and_apply_theme(cx);
    }

    pub fn set_theme_preset(&mut self, id: impl Into<String>, cx: &mut Context<Self>) {
        self.theme_prefs.theme_id = id.into();
        self.save_and_apply_theme(cx);
    }

    pub fn set_theme_contrast(&mut self, pct: u8, cx: &mut Context<Self>) {
        let clamped = pct.clamp(50, 125);
        if self.theme_prefs.contrast_pct != clamped {
            self.theme_prefs.contrast_pct = clamped;
            self.save_and_apply_theme(cx);
        }
    }

    pub fn set_theme_glass_opacity(&mut self, pct: u8, cx: &mut Context<Self>) {
        let clamped = pct.clamp(35, 100);
        if self.theme_prefs.glass_opacity_pct != clamped {
            self.theme_prefs.glass_opacity_pct = clamped;
            self.save_and_apply_theme(cx);
        }
    }

    pub fn set_inherit_details_backdrop(&mut self, inherit: bool, cx: &mut Context<Self>) {
        self.theme_prefs.inherit_details_backdrop = inherit;
        self.save_and_apply_theme(cx);
    }

    pub fn set_interface_font(&mut self, font: InterfaceFontMode, cx: &mut Context<Self>) {
        self.theme_prefs.interface_font = font;
        self.save_and_apply_theme(cx);
    }

    pub fn save_custom_theme(
        &mut self,
        spec: CustomThemeSpec,
        select_after: bool,
        cx: &mut Context<Self>,
    ) {
        self.theme_prefs
            .custom_themes
            .retain(|c| c.id != spec.id);
        let new_id = spec.id.clone();
        self.theme_prefs.custom_themes.push(spec);
        if select_after {
            self.theme_prefs.theme_id = new_id;
        }
        self.save_and_apply_theme(cx);
    }

    pub fn delete_custom_theme(&mut self, id: &str, cx: &mut Context<Self>) {
        self.theme_prefs.custom_themes.retain(|c| c.id != id);
        if self.theme_prefs.theme_id == id {
            self.theme_prefs.theme_id = "crustyfin".to_string();
        }
        self.save_and_apply_theme(cx);
    }

    /// The version the open details page shows of `item`: the one picked on it, else the first.
    pub fn details_source<'a>(&self, item: &'a MediaItem) -> Option<&'a MediaSourceItem> {
        shown_source(item, self.selected_source.as_ref())
    }

    /// The version of `item` that plays when none is picked: the one on the disk, unless the title
    /// goes on in a copy on a server that is there. `None` when it is neither here nor begun.
    fn source_to_go_on_with(&self, item: &MediaItem) -> Option<SourceKey> {
        let sources = || item.media_sources.iter().flatten();
        if let Some(download) = self.downloaded(item, None) {
            let key = key_of(download);
            if sources().any(|s| s.matches(&key)) {
                return Some(key);
            }
        }
        let copy = item.copy_in_progress()?;
        let source = sources().find(|s| s.is_of(copy))?;
        let pool = self.pool_view();
        pool.get(source.origin_server_id.as_deref()).map(|_| source.key())
    }

    /// Another copy may be the one that the open details page shows by now, and then that plays,
    /// unless a version or a track of one was picked by hand.
    fn follow_shown_copy(&mut self) {
        let by_hand = self.source_by_hand
            || self.selected_audio_stream_index.is_some()
            || self.selected_subtitle_stream_index.is_some();
        if by_hand {
            return;
        }
        let is_played_itself = |item: &&MediaItem| {
            let kind = item.media_type.as_deref().unwrap_or_default();
            ["Movie", "Episode"].iter().any(|k| kind.eq_ignore_ascii_case(k))
        };
        let open = self.selected_media_for_details.as_ref().filter(is_played_itself);
        let Some(source) = open.and_then(|item| self.source_to_go_on_with(item)) else {
            return;
        };
        self.selected_source = Some(source);
    }

    /// The sound and subtitles the open details page shows for `item`, and plays: the tracks
    /// picked by hand on it, the others as the settings choose them now.
    pub fn details_tracks(&self, item: &MediaItem) -> TrackChoice {
        let by_hand = TrackOverrides {
            audio: self.selected_audio_stream_index,
            subtitle: self.selected_subtitle_stream_index,
            // A sound file beside the video shows like any track. Whether the server streams it
            // is only asked when it plays.
            ..Default::default()
        };
        shown_tracks(item, self.selected_source.as_ref(), &self.media_prefs, by_hand)
    }

    /// Play the open details page's title with the version and tracks the page shows. `false`
    /// when no page with something to play is open.
    pub fn play_from_details(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(item) = self.selected_media_for_details.clone() else {
            return false;
        };
        if item.is_person() {
            return false;
        }
        let source = self.details_source(&item).map(|s| s.key());
        let chosen = source.as_ref().and_then(|s| s.server_id.as_deref());
        let waits = (self.still_connecting(&item) || chosen.is_some_and(|s| self.awaits(s)))
            && self.downloaded(&item, source.as_ref()).is_none();
        let (audio, subtitle) = if waits {
            // The file may be another by now, so only what was picked by hand counts.
            (self.selected_audio_stream_index, self.selected_subtitle_stream_index)
        } else {
            let tracks = self.details_tracks(&item);
            (tracks.audio, Some(tracks.subtitle))
        };
        let resume = self.source_by_hand || !self.starts_over(&item);
        self.play_item(item, source, audio, subtitle, resume, cx);
        true
    }

    /// `P` and Space: the open details page's title as the page shows it, else the Home banner's.
    /// `false` when there is nothing to play.
    pub fn play_current_title(&mut self, cx: &mut Context<Self>) -> bool {
        if self.selected_media_for_details.is_some() {
            return self.play_from_details(cx);
        }
        let Some(item) = self.current_details_or_hero_item() else {
            return false;
        };
        self.play_item(item, None, None, None, true, cx);
        true
    }

    pub fn current_details_or_hero_item(&self) -> Option<MediaItem> {
        if let Some(item) = &self.selected_media_for_details {
            // A person's page has nothing to play, favourite or mark watched.
            return (!item.is_person()).then(|| item.clone());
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
            return;
        }
        let target = next_idx % self.hero_items.len();
        self.hero_elapsed_ms = 0;
        if target != self.hero_index {
            self.prev_hero_index = Some(self.hero_index % self.hero_items.len());
            self.hero_index = target;
            self.hero_transition_epoch = self.hero_transition_epoch.wrapping_add(1);
            self.hero_changed_at = Some(std::time::Instant::now());
        }
    }

    /// Sets or clears the hover of the hero controls in `control_bit` (one or more
    /// `hero_banner::HOVER_*` bits). Returns whether the hero as a whole changed hover.
    pub fn apply_hero_control_hover(&mut self, control_bit: u8, hovered: bool) -> bool {
        let was_hovered = self.hero_hovered;
        if hovered {
            crate::ui::components::hero_banner::note_hovered(control_bit);
            self.hero_hover_mask |= control_bit;
        } else {
            self.hero_hover_mask &= !control_bit;
        }
        let now_hovered = self.hero_hover_mask != 0;
        if was_hovered != now_hovered {
            self.hero_hovered = now_hovered;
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
        }
    }

    /// Advances the hero carousel clock. Returns true when Home must redraw: on a slide change,
    /// and every `HERO_PILL_STEP_MS` while the progress pill fills on screen.
    pub fn tick_hero_auto_advance(&mut self, delta_ms: u64) -> bool {
        use crate::ui::components::hero_banner::{
            HERO_PILL_STEP_MS, HERO_ROTATE_MS, pill_on_screen, take_unbuilt_controls,
        };
        // A control some frame did not build (scrolled away, turned off in Settings, under the
        // player, or gone when one slide is left) can no longer be hovered: GPUI reports a
        // hover ending only to controls it builds.
        let unbuilt = take_unbuilt_controls();
        if unbuilt != 0 {
            self.apply_hero_control_hover(unbuilt, false);
        }
        let home_visible = self.active_view_id == "home"
            && self.selected_media_for_details.is_none()
            && self.active_modal.is_none()
            && self.context_menu.is_none()
            && self.active_inbuilt_player.is_none();
        // Under a modal or context menu the hero stays built, so GPUI still reports its hover
        // ending: clearing it here would let the carousel run on under a cursor still resting
        // on it once the modal closes (by keyboard, without a mouse move).
        if !home_visible {
            return false;
        }
        if !self.hero_hovered && self.hero_items.len() > 1 {
            let before = self.hero_elapsed_ms;
            self.hero_elapsed_ms = self.hero_elapsed_ms.saturating_add(delta_ms);
            if self.hero_elapsed_ms >= HERO_ROTATE_MS {
                let next = self.hero_index + 1;
                self.set_hero_index(next);
                return true;
            }
            return pill_on_screen() && before / HERO_PILL_STEP_MS != self.hero_elapsed_ms / HERO_PILL_STEP_MS;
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
            self.open_profile_switcher(None, cx);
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
                self.show_toast(tr("Refreshing Music library..."), false, cx);
            }
            ViewCategory::Playlists => {
                self.load_playlists_catalog(cx);
                self.show_toast(tr("Refreshing Playlists..."), false, cx);
            }
            ViewCategory::LiveTv => {
                self.load_live_tv(cx);
                self.show_toast(tr("Refreshing Live TV..."), false, cx);
            }
            _ => {
                self.load_content(cx);
                self.refresh_library_items(cx);
                self.show_toast(tr("Refreshing library feeds..."), false, cx);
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
            .or_else(|| episodes.iter().position(|e| !e.is_watched()))
            .unwrap_or(0);
        Some(target_idx / 12)
    }

    pub fn open_details(&mut self, item: MediaItem, cx: &mut Context<Self>) {
        self.open_details_on_season(item, None, cx);
    }

    /// Opens the show an episode belongs to, on that episode's season.
    pub fn open_series_of(&mut self, episode: &MediaItem, cx: &mut Context<Self>) {
        self.open_show_for(episode, true, cx);
    }

    /// Opens the show an episode belongs to where the show itself opens, on its next-up season.
    pub fn open_show_of(&mut self, episode: &MediaItem, cx: &mut Context<Self>) {
        self.open_show_for(episode, false, cx);
    }

    fn open_show_for(&mut self, episode: &MediaItem, on_its_season: bool, cx: &mut Context<Self>) {
        let Some(series_id) = episode.series_id.clone().filter(|s| !s.is_empty()) else {
            return;
        };
        // The show as the catalogs know it (with every server's copy), when loaded.
        let known = self
            .shows_catalog
            .iter()
            .chain(self.library_items.values().flatten())
            .find(|m| m.has_origin(episode.origin_server_id.as_deref(), &series_id))
            .cloned();
        let series = match known {
            Some(series) => series,
            None => {
                // Only image links use the server's address, and the page sets its own.
                let server_url = match self.session_for_item(episode) {
                    Some(sess) => sess.server_url,
                    None if self.still_connecting(episode) => String::new(),
                    None => return,
                };
                // A placeholder until the full details arrive (open_details fetches them by id).
                let mut series = crate::backend::normalizer::normalize_jellyfin_item(
                    &serde_json::json!({
                        "Id": series_id,
                        "Name": episode.series_title.clone().unwrap_or_default(),
                        "Type": "Series",
                    }),
                    &server_url,
                );
                series.origin_user_id = episode.origin_user_id.clone();
                series.origin_server_id = episode.origin_server_id.clone();
                series.origin_server_name = episode.origin_server_name.clone();
                series
            }
        };
        let key = episode
            .season_id
            .as_deref()
            .filter(|_| on_its_season)
            .map(|id| SeasonItem::key_for(episode.origin_server_id.as_deref(), id));
        self.open_details_on_season(series, key, cx);
    }

    /// Leaves a music drill-down for one of the Music tab's lists. Back returns to the drill-down.
    pub fn open_music_list(&mut self, view: MusicSubView, cx: &mut Context<Self>) {
        self.push_nav_history();
        self.music_sub_view = view;
        self.clear_music_drill();
        cx.notify();
    }

    /// Like `open_details`; for a show, `season_id` picks the season shown first.
    fn open_details_on_season(
        &mut self,
        item: MediaItem,
        season_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let opening_same = self
            .selected_media_for_details
            .as_ref()
            .is_some_and(|cur| cur.same_card(&item));
        if !opening_same {
            self.push_nav_history();
        }
        self.load_details_no_history(item, season_id, cx);
    }

    /// Rows such as Continue Watching can contain a subset of a title's versions. Collections are
    /// only in the library tabs.
    pub(super) fn full_card(&self, item: &MediaItem) -> Option<&MediaItem> {
        self.movies_catalog
            .iter()
            .chain(&self.shows_catalog)
            .chain(self.library_items.values().flatten())
            .find(|m| {
                m.merged_origins.len() > item.merged_origins.len()
                    && m.has_origin(item.origin_server_id.as_deref(), &item.id)
            })
    }

    fn load_details_no_history(
        &mut self,
        item: MediaItem,
        season_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.clear_hero_hover();
        self.context_menu = None;
        self.details_more_menu_open = false;
        self.details_show_season_posters = false;
        self.details_season_dropdown_open = false;
        self.open_sort_dropdown = None;
        self.details_episode_search.clear();
        self.details_episodes_unwatched_only = false;
        self.details_episode_chunk = None;
        // A card clicked inside a single library tab won't list copies from sibling libraries or
        // other servers; promote from the combined catalogs while keeping the clicked copy active.
        self.details_epoch = self.details_epoch.wrapping_add(1);
        self.details_episodes_loading = false;
        let details_epoch = self.details_epoch;
        if item.is_person() {
            self.load_person_page(item, details_epoch, cx);
            return;
        }
        let clicked_server = item.origin_server_id.clone();
        let preferred_item_id = item.id.clone();
        let merged = self.full_card(&item).cloned();
        let prefer_clicked = merged.is_some();
        let item = merged.unwrap_or(item);
        let available = self.pool_view();
        self.details_asked = available.copies(&item).len();
        let pick_source = move |state: &Self, media: &MediaItem| -> Option<SourceKey> {
            if let Some(source) = state.source_to_go_on_with(media) {
                return Some(source);
            }
            let sources = media.media_sources.as_ref()?;
            let mut online = sources
                .iter()
                .filter(|s| available.get(s.origin_server_id.as_deref()).is_some());
            if prefer_clicked
                && let Some(src) = online.clone().find(|s| {
                    s.origin_server_id == clicked_server
                        && s.origin_item_id.as_ref() == Some(&preferred_item_id)
                })
            {
                return Some(src.key());
            }
            online.next().map(|s| s.key())
        };
        self.selected_source = pick_source(self, &item);
        self.source_by_hand = false;
        self.selected_audio_stream_index = None;
        self.selected_subtitle_stream_index = None;
        self.selected_media_for_details = Some(item.clone());
        self.details_seasons.clear();
        self.details_episodes.clear();
        self.details_upcoming.clear();
        self.details_titles.clear();
        self.selected_season_id = None;
        self.details_loading = true;
        self.details_fetch_failed = false;
        cx.notify();

        // Shown until the server answers, if it does.
        let saved = self.pool_view().copies(&item).is_empty()
            && self.show_downloaded_details(&item, season_id.as_deref(), cx);
        if self.active_session.is_none() {
            self.details_loading = false;
            cx.notify();
            return;
        }
        if saved && !self.still_connecting(&item) {
            return;
        }
        if self.still_connecting(&item) {
            if !saved {
                self.selected_season_id = season_id.clone();
            }
            self.wait_for_server(Wait::Details, move |state, cx| {
                if state.details_epoch == details_epoch && state.details_show(&item) {
                    state.load_details_no_history(item, season_id, cx);
                }
            });
            return;
        }
        let target_id = item.id.clone();
        let target_server = item.origin_server_id.clone();
        let jf = self.jellyfin.clone();
        let pool = self.pool_view();

        let generation = self.content_generation;
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            // Every server holding the title is asked; a show's seasons are combined.
            let fetched = crate::tokio_rt::run_tokio(async move {
                let page = pool.fetch_details_bundle(&jf, &item, season_id).await?;
                let titles = if page.0.is_collection() {
                    pool.fetch_collection_titles(&jf, &page.0).await
                } else {
                    Ok(Vec::new())
                };
                anyhow::Ok((page, titles))
            })
            .await;

            let _ = this.update(cx, |state, cx| {
                if state.content_generation != generation {
                    return;
                }
                if state.details_epoch != details_epoch
                    || !state
                        .selected_media_for_details
                        .as_ref()
                        .is_some_and(|m| m.has_origin(target_server.as_deref(), &target_id))
                {
                    return;
                }
                state.details_loading = false;
                state.details_fetch_failed = fetched.is_err();
                if let Ok(((details, show), titles)) = fetched {
                    let details = state.with_downloaded_copy(details);
                    if state.drop_lost_source(&details) {
                        state.selected_source = pick_source(state, &details);
                    }
                    // The tracks are not chosen here: the page works out those not picked by
                    // hand from the settings each time it is drawn (`details_tracks`), so a
                    // change in Settings shows on it at once.
                    state.selected_media_for_details = Some(details);
                    state.follow_shown_copy();
                    state.details_seasons = show.seasons;
                    state.selected_season_id = show.season;
                    state.details_episode_chunk = Self::default_episode_chunk(&show.episodes);
                    state.details_episodes = show.episodes;
                    state.details_upcoming = show.upcoming;
                    state.details_fetch_failed = titles.is_err();
                    state.details_titles = titles.unwrap_or_default();
                }
                state.add_copies_to_details(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Forgets the picked file when `details` no longer has it, and tells whether it did.
    fn drop_lost_source(&mut self, details: &MediaItem) -> bool {
        let mut sources = details.media_sources.iter().flatten();
        let picked = self.selected_source.as_ref();
        if picked.is_some_and(|key| sources.any(|s| s.matches(key))) {
            return false;
        }
        self.selected_source = None;
        self.source_by_hand = false;
        // Track numbers mean nothing in another file.
        self.selected_audio_stream_index = None;
        self.selected_subtitle_stream_index = None;
        true
    }

    /// The open details page (or person's page), or what is in a collection, could not be fetched.
    pub fn details_fetch_failed(&self) -> bool {
        self.details_fetch_failed
    }

    /// Opens the page of someone credited on `from`: their photo and bio, and every movie and
    /// show they worked on, on every server. Back returns to `from`.
    pub fn open_person(&mut self, person: &CastMember, from: &MediaItem, cx: &mut Context<Self>) {
        if person.name.trim().is_empty() {
            return;
        }
        // Only image links use the server address, and the page sets its own photo.
        let server_url = self
            .session_for_item(from)
            .map(|s| s.server_url)
            .unwrap_or_default();
        let mut page = crate::backend::normalizer::normalize_jellyfin_item(
            &serde_json::json!({ "Id": person.id.trim(), "Name": person.name.trim(), "Type": "Person" }),
            &server_url,
        );
        page.origin_user_id = from.origin_user_id.clone();
        page.origin_server_id = from.origin_server_id.clone();
        page.origin_server_name = from.origin_server_name.clone();
        page.poster_url = person.image_url.clone().unwrap_or_default();
        page.backdrop_url = String::new();
        self.open_details(page, cx);
    }

    fn load_person_page(&mut self, person: MediaItem, details_epoch: u64, cx: &mut Context<Self>) {
        self.selected_source = None;
        self.source_by_hand = false;
        self.selected_audio_stream_index = None;
        self.selected_subtitle_stream_index = None;
        self.details_seasons.clear();
        self.details_episodes.clear();
        self.details_upcoming.clear();
        self.selected_season_id = None;
        self.details_titles.clear();
        self.selected_media_for_details = Some(person.clone());
        self.details_loading = true;
        self.details_fetch_failed = false;
        cx.notify();

        if self.active_session.is_none() {
            self.details_loading = false;
            cx.notify();
            return;
        }
        if self.still_connecting(&person) {
            self.wait_for_server(Wait::Details, move |state, cx| {
                if state.details_epoch == details_epoch && state.details_show(&person) {
                    state.load_details_no_history(person, None, cx);
                }
            });
            return;
        }
        let target_id = person.id.clone();
        let target_server = person.origin_server_id.clone();
        let photo = person.poster_url.clone();
        let jf = self.jellyfin.clone();
        let pool = self.pool_view();
        let generation = self.content_generation;
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let fetched = crate::tokio_rt::run_tokio(async move {
                pool.fetch_person_page(&jf, &person).await
            })
            .await;
            let _ = this.update(cx, |state, cx| {
                if state.content_generation != generation
                    || state.details_epoch != details_epoch
                    || !state.selected_media_for_details.as_ref().is_some_and(|m| {
                        m.is_person() && m.has_origin(target_server.as_deref(), &target_id)
                    })
                {
                    return;
                }
                state.details_loading = false;
                state.details_fetch_failed = fetched.is_err();
                if let Ok((bio, titles)) = fetched {
                    if let Some(mut bio) = bio.filter(|b| b.id == target_id) {
                        // The credit's photo is known to exist; the person's own may not.
                        bio.media_type = Some("Person".into());
                        bio.poster_url = photo;
                        bio.backdrop_url = String::new();
                        state.selected_media_for_details = Some(bio);
                    }
                    state.details_titles = titles;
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
        self.open_sort_dropdown = None;
        self.details_episode_search.clear();
        self.details_episodes_unwatched_only = false;
        self.details_episode_chunk = None;
        if upcoming::unreleased_season(&season_id).is_some() {
            // No server has anything of it. What is still loading is for another season.
            self.details_epoch = self.details_epoch.wrapping_add(1);
            self.details_episodes_loading = false;
            self.details_episodes.clear();
            self.add_copies_to_details(cx);
            cx.notify();
            return;
        }
        self.details_episodes_loading = true;

        if let Some(show) = self.selected_media_for_details.clone()
            && self.pool_view().copies(&show).is_empty()
            && let Some((_, _, episodes)) = self.downloaded_seasons(&show, Some(&season_id))
        {
            self.details_episodes_loading = false;
            self.details_episode_chunk = Self::default_episode_chunk(&episodes);
            self.details_episodes = episodes;
            cx.notify();
            return;
        }
        if self.active_session.is_none() {
            self.details_episodes_loading = false;
            cx.notify();
            return;
        }
        cx.notify();
        let jf = self.jellyfin.clone();
        let pool = self.pool_view();
        let expected_series_id = series_id.clone();
        let expected_season_id = season_id.clone();
        // Every server's copy of the season (merged shows list several).
        let series_origins = self
            .selected_media_for_details
            .as_ref()
            .map(crate::backend::federation::item_origins)
            .unwrap_or_default();
        let Some(season) = self.details_seasons.iter().find(|s| s.key() == season_id) else {
            self.details_episodes_loading = false;
            return;
        };
        let season_origins = crate::backend::federation::season_origins(season);

        let generation = self.content_generation;
        self.details_epoch = self.details_epoch.wrapping_add(1);
        let epoch = self.details_epoch;
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let eps = crate::tokio_rt::run_tokio(async move {
                pool.fetch_merged_episodes(&jf, &season_origins, &series_origins)
                    .await
            })
            .await;

            let _ = this.update(cx, |state, cx| {
                if state.content_generation != generation || state.details_epoch != epoch {
                    return;
                }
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
                        upcoming::drop_loaded(&mut state.details_upcoming, &list);
                        state.details_episodes = list;
                    }
                    Err(err) => {
                        state.details_episodes.clear();
                        state.show_toast(
                            trf("Failed loading season episodes: {}", &[&format!("{err:#}")]),
                            true,
                            cx,
                        );
                    }
                }
                state.add_copies_to_details(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The details page is open, and about `item`.
    fn details_show(&self, item: &MediaItem) -> bool {
        let shown = self.selected_media_for_details.as_ref();
        shown.is_some_and(|m| m.same_card(item))
    }

    pub fn close_details(&mut self, cx: &mut Context<Self>) {
        self.selected_media_for_details = None;
        self.details_titles.clear();
        self.details_more_menu_open = false;
        self.details_season_dropdown_open = false;
        self.open_sort_dropdown = None;
        self.clear_hero_hover();
        cx.notify();
    }

    pub fn set_catalog_sort(
        &mut self,
        scope: &'static str,
        sort: CatalogSortBy,
        cx: &mut Context<Self>,
    ) {
        match scope {
            "movies" => self.movies_sort = sort,
            "shows" => self.shows_sort = sort,
            "custom" => self.custom_sort = sort,
            _ => {}
        }
        self.open_sort_dropdown = None;
        cx.notify();
    }

    pub fn reload_active_item_after_edit(&mut self, cx: &mut Context<Self>) {
        self.load_content(cx);
        match self.active_view_category() {
            ViewCategory::Music => self.load_music_catalog(cx),
            ViewCategory::Playlists => self.load_playlists_catalog(cx),
            _ => {}
        }

        if self.active_session.is_none() {
            return;
        }
        let Some(current) = self.selected_media_for_details.clone() else {
            return;
        };
        if current.is_person() {
            self.load_details_no_history(current, None, cx);
            return;
        }
        self.refresh_details(current, cx);
    }

    /// A server whose library came after the open page can have the title too, and with it what
    /// the page still waits for.
    pub(super) fn add_copies_to_details(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.selected_media_for_details.as_ref() else {
            return;
        };
        // What is loading looks for them when it is done, or it could replace them.
        if self.details_loading || self.details_episodes_loading || item.is_person() {
            return;
        }
        let pool = self.pool_view();
        let full = self.full_card(item);
        let more = full.filter(|full| pool.copies(full).len() > self.details_asked);
        if let Some(full) = more.cloned() {
            self.refresh_details(full, cx);
        }
    }

    /// Loads the open page again while it stays on screen.
    fn refresh_details(&mut self, current: MediaItem, cx: &mut Context<Self>) {
        let kept_season_id = self.selected_season_id.clone();
        let jf = self.jellyfin.clone();
        let pool = self.pool_view();
        let copies = pool.copies(&current).len();
        self.details_asked = copies;

        let generation = self.content_generation;
        let epoch = self.details_epoch;
        let asked = current.clone();
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let fetched = crate::tokio_rt::run_tokio(async move {
                let page = pool.fetch_details_bundle(&jf, &current, kept_season_id).await?;
                let titles = if page.0.is_collection() {
                    pool.fetch_collection_titles(&jf, &page.0).await.ok()
                } else {
                    None
                };
                anyhow::Ok((page, titles))
            })
            .await;

            let _ = this.update(cx, |state, cx| {
                if state.content_generation != generation {
                    return;
                }
                if state.details_epoch != epoch {
                    // Another season was chosen meanwhile.
                    if state.details_show(&asked) && state.details_asked <= copies {
                        state.details_asked = 0;
                        state.add_copies_to_details(cx);
                    }
                    return;
                }
                if state.details_asked > copies {
                    // More copies were asked since.
                    return;
                }
                // The copy on screen can have failed while another one answered.
                if let Ok(((details, show), titles)) = fetched
                    && state.details_show(&asked)
                {
                    let details = state.with_downloaded_copy(details);
                    if state.drop_lost_source(&details) {
                        state.selected_source = shown_source(&details, None).map(|s| s.key());
                    }
                    state.selected_media_for_details = Some(details);
                    state.follow_shown_copy();
                    state.details_upcoming = show.upcoming;
                    if !show.seasons.is_empty() {
                        state.details_seasons = show.seasons;
                        state.selected_season_id = show.season;
                        state.details_episodes = show.episodes;
                    }
                    if let Some(titles) = titles {
                        state.details_titles = titles;
                        state.details_fetch_failed = false;
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn toggle_watched(&mut self, item: MediaItem, cx: &mut Context<Self>) {
        let (mut origin, mut id) = self.admin_target(&item);
        // The mark goes to the copy that makes the title show as it does, or nothing would change
        // on it.
        let shown = item.shown_copy().filter(|_| !self.is_version_picked(&item));
        let played = !self.shown_state(&item).is_watched();
        // It can be marked as watched on another copy, but not unmarked.
        let counts = |server: &str| !played || self.pool_view().get(Some(server)).is_some();
        if let Some(copy) = shown.filter(|c| counts(&c.server_id)) {
            (origin, id) = (Some(copy.server_id.clone()), copy.item_id.clone());
        }
        let server = origin.as_deref().unwrap_or_default();
        self.write_copies(&item, server, &id, UserChange::Watched(played), false, cx);
    }

    pub fn toggle_favorite(&mut self, item: MediaItem, cx: &mut Context<Self>) {
        let (origin, id) = self.admin_target(&item);
        let current = if self.federation_settings.sync_favorites {
            item.is_favorite
        } else {
            item.state_for(origin.as_deref(), &id).favorite
        };
        let favorite = !current.unwrap_or(false);
        self.write_copies(
            &item,
            origin.as_deref().unwrap_or_default(),
            &id,
            UserChange::Favorite(favorite),
            false,
            cx,
        );
    }

    fn mirror_completed(&mut self, item: &MediaItem, cx: &mut Context<Self>) {
        let server = item.origin_server_id.as_deref().unwrap_or_default();
        self.apply_user_change(server, &item.id, UserChange::Watched(true));
        self.follow_shown_copy();
        if self.session_for_item(item).is_none() {
            // The reporter keeps this for its own server.
            self.mark_copies_later(server, &item.id, true, cx);
            return;
        }
        self.write_copies(item, server, &item.id, UserChange::Watched(true), true, cx);
    }

    /// Keep same-server siblings together and respect this profile’s cross-server choices.
    fn write_copies(
        &mut self,
        item: &MediaItem,
        server: &str,
        id: &str,
        change: UserChange,
        skip_current: bool,
        cx: &mut Context<Self>,
    ) {
        if self.copies_still_connecting(item) {
            if !skip_current {
                self.show_toast(tr("Connecting"), false, cx);
            }
            let (item, server, id) = (item.clone(), server.to_owned(), id.to_owned());
            self.wait_for_server(Wait::Change, move |state, cx| {
                state.write_copies(&item, &server, &id, change, skip_current, cx);
            });
            return;
        }
        let pool = self.pool_view();
        let Some((tag, _)) = pool.get(Some(server)) else {
            if let UserChange::Watched(watched) = change
                && self.mark_downloaded(server, id, watched, cx)
            {
                return;
            }
            self.show_toast(tr("This version's server is offline"), true, cx);
            return;
        };
        let cross = self.federation_active()
            && match change {
                UserChange::Favorite(_) => self.federation_settings.sync_favorites,
                UserChange::Watched(_) => self.federation_settings.sync_watched,
                UserChange::Progress(_) => false,
            };
        let card = self.full_card(item).unwrap_or(item);
        let targets = pool.write_targets(card, &tag.server_id, id, cross, skip_current);
        if targets.is_empty() {
            return;
        }
        let generation = self.content_generation;
        let jf = self.jellyfin.clone();
        let progress = self.progress.clone();
        let users: Vec<_> = targets.iter().map(|(_, _, s)| s.as_ref().map(|s| s.user_id.clone())).collect();
        let card = card.clone();
        let open = self.selected_media_for_details.as_ref();
        let listed = match open.is_some_and(|m| m.has_origin(Some(server), id)) {
            true => self.details_titles.clone(),
            false => Vec::new(),
        };
        cx.spawn(async move |this:WeakEntity<Self>,cx| {
            let (results, along) = crate::tokio_rt::run_tokio(async move {
                tokio::join!(
                    crate::library::send_changes(jf.clone(), targets, change, None),
                    pool.marked_along(&jf, &card, change, listed),
                )
            })
            .await;
            if let UserChange::Watched(_) = change {
                // Where it was left doesn't count any more, even if the server hasn't heard of it.
                for ((server, id, ok), user) in results.iter().zip(&users) {
                    let Some(user) = user.as_ref().filter(|_| *ok) else {
                        continue;
                    };
                    // Of a title that nobody confirmed, the server may still have to hear.
                    let sure = along.iter().filter(|a| a.confirmed && a.server_id == *server);
                    for id in sure.flat_map(|a| &a.ids).chain([id]) {
                        progress.forget(server, user, id);
                    }
                }
            }
            let _=this.update(cx,|state,cx| {
                if state.content_generation!=generation {return;}
                let total=results.len();
                let mut saved=0;
                for (server,id,ok) in results {
                    if ok {
                        state.apply_user_change(&server,&id,change);
                        // Jellyfin marks a collection with everything in it.
                        let along = along.iter().filter(|a| a.server_id == server);
                        for id in along.flat_map(|a| &a.ids) {
                            state.apply_user_change(&server, id, change);
                        }
                        saved+=1;
                    }
                }
                state.follow_shown_copy();
                if saved < total {
                    state.show_toast(trf("Updated {} of {} copies. Check server connections and sign-ins.", &[&saved, &total]),true,cx);
                } else if !skip_current {
                    let status=match change {
                        UserChange::Watched(true)=>tr("Marked as watched"),
                        UserChange::Watched(false)=>tr("Marked as unwatched"),
                        UserChange::Favorite(true)=>tr("Added to favorites"),
                        UserChange::Favorite(false)=>tr("Removed from favorites"),
                        UserChange::Progress(_)=>unreachable!(),
                    };
                    state.show_toast(status,false,cx);
                }
                cx.notify();
            });
        }).detach();
    }

    pub fn update_local_playback_position(&mut self, server: &str, id: &str, secs: i64) {
        self.apply_user_change(server, id, UserChange::Progress(secs.max(0)));
    }

    fn apply_user_change(&mut self, server: &str, id: &str, change: UserChange) {
        let snap = self.federation_snapshots.get(server);
        for episode in snap.map_or(Vec::new(), |s| s.watched_along(id, change)) {
            self.apply_user_change(server, &episode, change);
        }
        let update = |m: &mut MediaItem| change.apply_to(m, server, id);
        for items in [
            &mut self.continue_watching,
            &mut self.next_up_shows,
            &mut self.recently_added,
            &mut self.recently_added_movies,
            &mut self.recently_added_shows,
            &mut self.movies_catalog,
            &mut self.shows_catalog,
            &mut self.youtube_catalog,
            &mut self.hero_items,
            &mut self.details_episodes,
            &mut self.details_titles,
            &mut self.music_albums,
            &mut self.music_suggestions,
            &mut self.music_playlists,
            &mut self.music_songs,
            &mut self.music_collections,
            &mut self.music_drill_items,
            &mut self.playlists_catalog,
        ]
        .into_iter()
        .chain(self.recent_libraries.iter_mut().map(|row| &mut row.items))
        .chain(self.library_items.values_mut())
        {
            items.iter_mut().for_each(update);
        }
        for load in self.library_loading.values_mut() {
            load.changes.push((server.to_owned(), id.to_owned(), change));
        }
        if matches!(change, UserChange::Watched(true)) {
            let recent = [
                &mut self.recently_added,
                &mut self.recently_added_movies,
                &mut self.recently_added_shows,
            ];
            let of_libraries = self.recent_libraries.iter_mut().map(|row| &mut row.items);
            let cards = self.movies_catalog.iter().chain(&self.shows_catalog);
            crate::library::add_watched_copies(
                recent.into_iter().chain(of_libraries).flatten(),
                cards.filter(|m| m.has_origin(Some(server), id)),
            );
        }
        if let Some(s) = self.federation_snapshots.get_mut(server) {
            s.apply_change(id, change);
            self.startup.unsaved.insert(server.to_owned());
            if self.is_loading_content {
                let change = (server.to_owned(), id.to_owned(), change);
                self.startup.changes.push(change);
            }
        }
        self.selected_media_for_details
            .iter_mut()
            .chain(self.music_drill_item.iter_mut())
            .for_each(update);
        if let Some(mp) = self.music_player.as_mut() {
            update(&mut mp.current_item);
            mp.queue.iter_mut().for_each(update);
        }
        if let UserChange::Watched(played) = change {
            if played {
                self.continue_watching.retain(|m| {
                    !m.has_origin(Some(server), id) || m.playback_position_seconds.unwrap_or(0) > 0
                });
            }
            for s in &mut self.details_seasons {
                if s.id == id && s.origin_server_id.as_deref() == Some(server) {
                    s.is_played = Some(played);
                }
            }
        }
    }

    pub fn play_item(
        &mut self,
        item: MediaItem,
        source_override: Option<SourceKey>,
        audio_override: Option<i32>,
        subtitle_override: Option<Option<i32>>,
        resume: bool,
        cx: &mut Context<Self>,
    ) {
        // What is on the disk waits for nobody.
        let on_disk = self.downloaded(&item, source_override.as_ref()).is_some();
        // A version picked by hand goes on where that one was left.
        let resume = resume && (source_override.is_some() || !self.starts_over(&item));
        if self.active_session.is_none() && !on_disk {
            self.show_toast(tr("Connect to a server first"), true, cx);
            return;
        }
        let chosen = source_override.as_ref().and_then(|s| s.server_id.as_deref());
        let saved = self.still_connecting(&item);
        if !on_disk && (saved || chosen.is_some_and(|server| self.awaits(server))) {
            self.show_toast(tr("Connecting"), false, cx);
            self.play_when_connected(
                item,
                source_override,
                audio_override,
                subtitle_override,
                resume,
                saved,
            );
            return;
        }
        let order = self.remote.call_off();
        let is_series = item
            .media_type
            .as_deref()
            .map(|t| t.eq_ignore_ascii_case("Series"))
            .unwrap_or(false);

        let is_collection = item.is_collection();
        if is_series || is_collection {
            let item = self.full_card(&item).unwrap_or(&item);
            let pool = self.pool_view();
            let item = item.clone();
            if pool.copies(&item).is_empty() {
                let Some(episode) = self.downloaded_episode_of(&item) else {
                    let text = if is_series {
                        tr("The server this show is on isn't connected")
                    } else {
                        tr("The server this title is on isn't connected")
                    };
                    self.show_toast(text, true, cx);
                    return;
                };
                let (prefs, mpv_cfg) = (self.media_prefs.clone(), self.mpv_settings.clone());
                self.spawn_mpv_for_item(
                    episode, None, None, None, true, prefs, mpv_cfg, PlayedAs::Chosen, cx,
                );
                return;
            }
            let jf = self.jellyfin.clone();

            if is_series {
                self.show_toast(
                    trf("Finding next episode for {}...", &[&item.title]),
                    false,
                    cx,
                );
            }

            let generation = self.content_generation;
            cx.spawn(async move |this: WeakEntity<Self>, cx| {
                let target_ep: anyhow::Result<MediaItem> =
                    crate::tokio_rt::run_tokio(
                        async move { pool.next_to_play(&jf, &item).await },
                    )
                    .await;

                let _ = this.update(cx, |state, cx| {
                    if state.content_generation != generation || !state.remote.is_newest(order) {
                        return;
                    }
                    match target_ep {
                        Ok(ep) => {
                            // The settings as they are now, not as when the episode was asked for.
                            let prefs = state.media_prefs.clone();
                            let mpv_cfg = state.mpv_settings.clone();
                            let resume = !state.starts_over(&ep);
                            state.spawn_mpv_for_item(
                                ep, None, None, None, resume, prefs, mpv_cfg,
                                PlayedAs::Chosen, cx,
                            );
                        }
                        Err(e) => {
                            state.show_toast(trf("Playback error: {}", &[&e]), true, cx);
                        }
                    }
                });
            })
            .detach();
            return;
        }

        if is_audio(&item) {
            self.play_music_queue(vec![item], 0, false, cx);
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
            PlayedAs::Chosen,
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

    pub fn set_subtitle_font(&mut self, font: Option<String>, cx: &mut Context<Self>) {
        // Empty: their own.
        let saved = font.as_deref().unwrap_or_default();
        if let Err(err) = self.cache.set_setting(SUBTITLE_FONT_KEY, saved) {
            log::warn!("could not save the subtitle font: {err:#}");
        }
        self.subtitle_font = font;
        cx.notify();
    }

    pub fn close_active_pip_window(&mut self, report_stop: bool, cx: &mut Context<Self>) {
        self.pip_release_sub = None;
        if let Some(sess) = self.active_pip_session.take() {
            let snap = sess.player.snapshot();
            sess.player.shutdown();
            if report_stop {
                self.stop_inbuilt_session(&sess, &snap, true, cx);
            }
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

    /// Progress reporting for playing `item`, to the server it is streamed from, under
    /// `play_session_id` when the request named one.
    pub fn create_playback_reporter(
        &self,
        item: &MediaItem,
        media_source_id: Option<String>,
        initial_pos_secs: f64,
        play_session_id: Option<String>,
    ) -> PlaybackSessionReporter {
        let meta = PlaybackReportMeta::new(&item.id, media_source_id);
        let meta = match play_session_id {
            Some(play_session_id) => {
                PlaybackReportMeta { play_session_id, streams_sound: true, ..meta }
            }
            None => meta,
        };
        self.reporter_for(self.session_for_item(item).as_ref(), item, meta, initial_pos_secs)
    }

    fn reporter_for(
        &self,
        sess: Option<&JellyfinSession>,
        item: &MediaItem,
        meta: PlaybackReportMeta,
        initial_pos_secs: f64,
    ) -> PlaybackSessionReporter {
        let pool = self.pool_view();
        let server = pool.get(item.origin_server_id.as_deref());
        // Without a session it plays from the disk, and the server hears of it later.
        let account = match (sess, server) {
            (Some(sess), Some((tag, _))) => Some((tag.server_id.clone(), sess.user_id.clone())),
            _ => item.origin_server_id.clone().zip(item.origin_user_id.clone()),
        };
        // Music and channels aren't gone back to.
        let kept = account
            .filter(|_| !meta.live && !is_audio(item))
            .map(|(server_id, user_id)| {
                let heard = match sess {
                    Some(_) => Heard::Live(meta.play_session_id.clone()),
                    None => Heard::Nothing(self.downloads.as_ref().and_then(|d| {
                        let account = Account {
                            server_id: server_id.clone(),
                            user_id: user_id.clone(),
                        };
                        d.marks(&account, &item.id)
                    })),
                };
                let title = PlayedTitle {
                    server_id,
                    user_id,
                    item_id: item.id.clone(),
                    source_id: meta.media_source_id.clone(),
                    duration_secs: item.total_duration_seconds.unwrap_or(0) as f64,
                    was_played: item.is_played.unwrap_or(false),
                };
                self.progress.play(title, heard)
            });
        let (url, tok) = sess
            .map(|s| (s.server_url.clone(), s.token.clone()))
            .unwrap_or_default();
        PlaybackSessionReporter::spawn_kept(self.jellyfin.clone(), url, tok, meta, initial_pos_secs, kept)
    }

    pub fn stop_inbuilt_session(
        &mut self,
        sess_info: &InbuiltPlaybackSession,
        snap: &PlayerSnapshot,
        refresh_after_stop: bool,
        cx: &mut Context<Self>,
    ) {
        self.video_left_at(snap);
        let pos_secs = effective_playback_stop_secs(
            snap.position_secs,
            snap.duration_secs,
            snap.file_loaded,
            snap.eof_reached,
            sess_info.reporter.initial_position_secs(),
        );
        // A title a phone sent that never started keeps its place, here as on the server.
        if !sess_info.reporter.is_untold() {
            // One that never loaded keeps its place too.
            let place = match snap.file_loaded {
                true => {
                    let is_told = !sess_info.reporter.has_no_server();
                    place_to_show(pos_secs, snap.duration_secs, is_told)
                }
                false => pos_secs,
            };
            self.update_local_playback_position(
                sess_info
                    .item
                    .origin_server_id
                    .as_deref()
                    .unwrap_or_default(),
                &sess_info.item.id,
                place.round() as i64,
            );
            self.follow_shown_copy();
        }
        let completed = snap.eof_reached
            || (snap.duration_secs > 60.0 && pos_secs >= snap.duration_secs * 0.90);
        if completed {
            self.mirror_completed(&sess_info.item, cx);
        }

        sess_info.reporter.set_duration(snap.duration_secs);
        let Some(stop_fut) = sess_info.reporter.stop_with(pos_secs, false) else {
            if refresh_after_stop {
                self.reload_active_item_after_edit(cx);
            }
            return;
        };

        let generation = self.content_generation;
        let server = sess_info.item.origin_server_id.clone();
        let untold = sess_info.reporter.has_no_server();
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            // Without a server there is nothing to settle, but it may be there by now.
            let settled = crate::tokio_rt::run_tokio(stop_fut).await || untold;
            let _ = this.update(cx, |state, cx| {
                if state.content_generation != generation {
                    return;
                }
                if refresh_after_stop {
                    state.reload_active_item_after_edit(cx);
                }
                if settled {
                    // What waited because this one played.
                    state.send_waiting_progress(server.as_deref(), cx);
                }
            });
        })
        .detach();
    }

    pub fn flush_active_playback_on_app_close(
        &mut self,
        stopped_inbuilt: Option<(InbuiltPlaybackSession, PlayerSnapshot)>,
    ) {
        self.active_inbuilt_player = None;
        // The window is about to go.
        self.full_screen_before_player = None;
        if let Some((sess, snap)) = stopped_inbuilt {
            self.video_left_at(&snap);
            let pos_secs = effective_playback_stop_secs(
                snap.position_secs,
                snap.duration_secs,
                snap.file_loaded,
                snap.eof_reached,
                sess.reporter.initial_position_secs(),
            );
            sess.reporter.set_duration(snap.duration_secs);
            sess.reporter
                .stop_blocking(pos_secs, Duration::from_millis(1600));
        }
        if let Some(pip_sess) = self.active_pip_session.take() {
            let snap = pip_sess.player.snapshot();
            self.video_left_at(&snap);
            pip_sess.player.shutdown();
            let pos_secs = effective_playback_stop_secs(
                snap.position_secs,
                snap.duration_secs,
                snap.file_loaded,
                snap.eof_reached,
                pip_sess.reporter.initial_position_secs(),
            );
            pip_sess.reporter.set_duration(snap.duration_secs);
            pip_sess
                .reporter
                .stop_blocking(pos_secs, Duration::from_millis(1600));
        }
        self.pip_release_sub = None;
        self.active_pip_window = None;

        if let Some(mp) = self.music_player.take() {
            let snap = mp.player.snapshot();
            mp.player.shutdown();
            let pos = effective_playback_stop_secs(
                snap.position_secs,
                snap.duration_secs,
                snap.file_loaded,
                snap.eof_reached,
                mp.reporter.initial_position_secs(),
            );
            mp.reporter
                .stop_blocking(pos, Duration::from_millis(1200));
        }

        for rec in &self.active_external_sessions {
            let snapshot = rec.lock().ok().map(|g| {
                (
                    g.reporter.clone(),
                    g.last_pos_secs,
                    g.last_paused,
                    g.observed_valid_pos,
                    g.finished,
                )
            });
            if let Some((reporter, pos, paused, observed, finished)) = snapshot
                && !finished && observed {
                    reporter.report_progress_blocking(pos, paused, Duration::from_millis(1200));
                }
        }
    }

    pub fn activate_inbuilt_session(
        &mut self,
        session: InbuiltPlaybackSession,
        cx: &mut Context<Self>,
    ) {
        self.pip_release_sub = None;
        if let Some(prev_pip) = self.active_pip_session.take()
            && !Arc::ptr_eq(&prev_pip.player, &session.player) {
                let snap = prev_pip.player.snapshot();
                prev_pip.player.shutdown();
                self.stop_inbuilt_session(&prev_pip, &snap, false, cx);
            }
        if let Some(prev_win) = self.active_pip_window.take() {
            cx.defer(move |app| {
                let _ = prev_win.update(app, |_, win, _| {
                    win.remove_window();
                });
            });
        }
        if let Some(prev_player) = self.active_inbuilt_player.take()
            && let Some((prev_sess, live_snap)) =
                prev_player.update(cx, |v, cx| v.close_from_state(cx))
            {
                self.stop_inbuilt_session(&prev_sess, &live_snap, false, cx);
            }
        let state_entity = cx.entity();
        let view = cx.new(|p_cx| InbuiltPlayerView::open(state_entity, session, p_cx));
        self.active_inbuilt_player = Some(view);
        self.context_menu = None;
        self.text_input_menu = None;
        self.details_more_menu_open = false;
        if let Some(main_win) = self.main_window_handle {
            let state = cx.entity();
            cx.defer(move |app| {
                let full = main_win.update(app, |_, win, _| {
                    win.activate_window();
                    win.is_fullscreen()
                });
                state.update(app, |state, _| {
                    // Not for the next video in an open player.
                    if state.active_inbuilt_player.is_some()
                        && state.full_screen_before_player.is_none()
                    {
                        state.full_screen_before_player = full.ok();
                    }
                });
            });
        }
        cx.notify();
    }

    /// Fill the screen with the main window for the player that just opened.
    fn enter_full_screen(&self, cx: &mut Context<Self>) {
        let state = cx.entity();
        cx.defer(move |app| {
            let now = state.read(app);
            if now.active_inbuilt_player.is_none() {
                return;
            }
            let Some(main_win) = now.main_window_handle else {
                return;
            };
            set_full_screen(main_win, true, app);
            state.update(app, |state, cx| {
                state.entering_full_screen = true;
                // On Linux the window is full only once the desktop says so. Until then it can't be
                // told to go back, so a player that closes sooner leaves that to this.
                cx.spawn(async move |this, cx| {
                    for _ in 0..40 {
                        if !matches!(main_win.update(cx, |_, w, _| w.is_fullscreen()), Ok(false)) {
                            break;
                        }
                        cx.background_executor().timer(Duration::from_millis(50)).await;
                    }
                    let _ = this.update(cx, |state, cx| {
                        state.entering_full_screen = false;
                        Self::give_window_back(&cx.entity(), cx);
                    });
                })
                .detach();
            });
        });
    }

    /// Whether full screen was asked for and the window may not have it yet.
    pub fn entering_full_screen(&self) -> bool {
        self.entering_full_screen
    }

    /// The main window was made to fill the screen or not by hand, which stays with no player open.
    pub fn full_screen_changed_by_hand(&mut self) {
        if self.active_inbuilt_player.is_none() {
            self.full_screen_before_player = None;
        }
    }

    /// Once the current update is over, make the main window fill the screen or not, as it did
    /// before the player opened. Nothing changes if another video plays there by then.
    pub fn give_window_back(state: &Entity<Self>, cx: &mut App) {
        let state = state.clone();
        cx.defer(move |app| {
            let (before, main_win) = state.update(app, |state, _| {
                if state.active_inbuilt_player.is_some() || state.entering_full_screen {
                    return (None, None);
                }
                (state.full_screen_before_player.take(), state.main_window_handle)
            });
            if let (Some(before), Some(main_win)) = (before, main_win) {
                set_full_screen(main_win, before, app);
            }
        });
    }

    /// Everything mpv needs to play `item`, plus the version picked, whether the server is on the
    /// LAN, and the copy of `item` actually played (on the server its version is on, with that
    /// server's ids). A version over `limit` bits per second is asked for in a lower quality first.
    pub fn build_inbuilt_playback_request(
        &self,
        item: &MediaItem,
        source_override: Option<&SourceKey>,
        audio_override: Option<i32>,
        subtitle_override: Option<Option<i32>>,
        resume: bool,
        limit: Option<u32>,
    ) -> Option<(InbuiltPlaybackRequest, Option<String>, bool, MediaItem)> {
        self.build_inbuilt_playback_request_with_mode(
            item,
            source_override,
            audio_override,
            subtitle_override,
            resume,
            false,
            limit,
        )
    }

    fn build_inbuilt_playback_request_with_mode(
        &self,
        item: &MediaItem,
        source_override: Option<&SourceKey>,
        audio_override: Option<i32>,
        subtitle_override: Option<Option<i32>>,
        resume: bool,
        audio_only: bool,
        limit: Option<u32>,
    ) -> Option<(InbuiltPlaybackRequest, Option<String>, bool, MediaItem)> {
        let (target, sess, local) = if audio_only {
            let (target, sess) = self.playback_target(item, source_override)?;
            (target, Some(sess), None)
        } else {
            self.plays_from(item, source_override)?
        };
        // Only for what comes from the server.
        let sess = sess.filter(|_| local.is_none());
        let server_url = sess.as_ref().map(|s| s.server_url.clone()).unwrap_or_default();
        let item = &target;
        let is_audio = is_audio(item);

        let selected_src = item.media_sources.as_ref().and_then(|srcs| {
            source_override
                .and_then(|sid| srcs.iter().find(|s| s.matches(sid)))
                .or_else(|| srcs.first())
        });
        let resolved_source_id = selected_src.map(|s| s.id.clone());

        let tracks: &[crate::backend::models::MediaStreamTrack] = selected_src
            .map(|s| s.media_streams.as_slice())
            .or(item.media_streams.as_deref())
            .unwrap_or(&[]);

        let prefs = &self.media_prefs;
        let mpv_cfg = &self.mpv_settings;

        let overrides = TrackOverrides {
            // A sound file beside the video isn't downloaded: the best track inside plays.
            audio: audio_override
                .filter(|i| local.is_none() || tracks.iter().any(|t| t.index == *i)),
            subtitle: subtitle_override,
            audio_only,
            // Only the sound of a video plays here, from inside it.
            without_audio_files: audio_only,
        };
        let choice = playback_selection(item, tracks, prefs, overrides);
        let chosen_sub_idx = choice.subtitle;

        // mpv numbers only the tracks inside the stream. Files stored next to the video (which
        // Jellyfin lists first) are not part of it, so they are left out of the numbering.
        let is_sub = |t: &&crate::backend::models::MediaStreamTrack| t.stream_type.eq_ignore_ascii_case("Subtitle");
        let embedded_subs: Vec<_> = tracks.iter().filter(is_sub).filter(|t| !t.is_external).collect();
        let mut external_subtitles: Vec<ExternalSubtitle> = Vec::new();
        let mut track_map = TrackMap {
            audio: tracks
                .iter()
                .filter(|t| t.stream_type.eq_ignore_ascii_case("Audio") && !t.is_external)
                .map(|t| t.index)
                .collect(),
            subtitles: embedded_subs.iter().map(|t| t.index).collect(),
            files: Vec::new(),
            drawn: None,
        };
        if !is_audio && !audio_only {
            for t in tracks.iter().filter(is_sub).filter(|t| t.is_external) {
                let url = match &local {
                    Some(local) => {
                        let mut saved = local.subtitles.iter();
                        let file = saved.find(|(index, _)| *index == t.index);
                        file.map(|(_, file)| file.to_string_lossy().into_owned())
                    }
                    None => crate::backend::normalizer::build_subtitle_stream_url(
                        &server_url,
                        &item.id,
                        resolved_source_id.as_deref(),
                        t.index,
                        &t.codec,
                    ),
                };
                let Some(url) = url else {
                    continue;
                };
                let title = t
                    .display_title
                    .clone()
                    .or_else(|| t.title.clone())
                    .or_else(|| t.language.clone())
                    .unwrap_or_else(|| "External".to_string());
                track_map.files.push((url.clone(), t.index));
                external_subtitles.push(ExternalSubtitle {
                    url,
                    title,
                    lang: t.language.clone(),
                    mpv_track_id: embedded_subs.len() + external_subtitles.len() + 1,
                    select: chosen_sub_idx == Some(t.index),
                });
            }
        }

        // A dub saved next to the video as its own file never comes with the stream: the server
        // streams it apart, but only to an account it converts for. It is asked before loading,
        // and when it says no, the best tracks inside the stream play.
        let play_session_id = crate::library::audio_file(tracks, choice.audio)
            .map(|_| crustyfin_core::reporter::new_play_session_id());
        let audio_file = crate::library::audio_file(tracks, choice.audio)
            .zip(play_session_id.as_deref())
            .zip(sess.as_ref())
            .map(|((track, play_session), sess)| {
                let source = resolved_source_id.clone().unwrap_or_else(|| item.id.clone());
                let device = crate::backend::normalizer::client_device_id(&sess.server_url);
                let url = playback::audio_file_url(
                    &sess.server_url, &item.id, &source, track, play_session, &device,
                );
                track_map.files.push((url.clone(), track.index));
                let ask = {
                    let jf = self.jellyfin.clone();
                    let (server, user, token) =
                        (sess.server_url.clone(), sess.user_id.clone(), sess.token.clone());
                    let (item_id, index) = (item.id.clone(), track.index);
                    async move {
                        let question = playback::audio_file_question(&user, &source, index);
                        match jf.playback_info(&server, &item_id, &question, &token).await {
                            Ok(answer) => playback::streams_audio_file(&answer, &source),
                            Err(err) => {
                                log::warn!("Asking whether the server streams a sound file: {err:#}");
                                false
                            }
                        }
                    }
                    .boxed()
                };
                let without = TrackOverrides { without_audio_files: true, ..overrides };
                AudioFile {
                    url,
                    title: track
                        .display_title
                        .clone()
                        .or_else(|| track.title.clone())
                        .or_else(|| track.language.clone())
                        .unwrap_or_else(|| "External".to_string()),
                    lang: track.language.clone(),
                    ask,
                    otherwise: track_map
                        .start_tracks(&playback_selection(item, tracks, prefs, without)),
                    command_line_id: track_map.audio.len() + 1,
                }
            });

        let start = track_map.start_tracks(&choice);
        for sub in &mut external_subtitles {
            sub.select = start.subtitle_file.as_deref() == Some(sub.url.as_str());
        }
        let aid_arg = start.audio_id;
        let sid_arg = start.subtitle_id;
        let subtitle_hidden = start.subtitle_hidden;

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

        let stream_url = match &local {
            Some(local) => local.video.to_string_lossy().into_owned(),
            None => crate::backend::normalizer::build_stream_url_with_options(
                &server_url,
                &item.id,
                resolved_source_id.as_deref(),
                is_audio,
            ),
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

        let limit = limit.filter(|_| !is_audio && !audio_only);
        let limit = quality::limit_for(selected_src.and_then(|s| s.bitrate), limit);
        let limited = limit.zip(sess.as_ref()).map(|(limit, sess)| {
            let request = playback::StreamRequest {
                media_source_id: resolved_source_id.clone().unwrap_or_else(|| item.id.clone()),
                audio: choice.audio,
                subtitle: choice.subtitle,
                max_bitrate: Some(limit),
                ..Default::default()
            };
            let (jf, item_id, server) =
                (self.jellyfin.clone(), item.id.clone(), sess.server_url.clone());
            let sess = sess.clone();
            let ask = async move {
                let (profile, agent) = (playback::desktop_profile(), lower_quality::PLAYER_AGENT);
                quality::limited_stream(
                    &jf, &sess, &item_id, &request, profile, agent, quality::PATIENCE,
                )
                .await
            };
            LimitedQuestion {
                limit,
                server,
                ask: ask.boxed(),
                tracks: tracks.to_vec(),
                runtime_secs: selected_src
                    .map(|s| s.runtime_secs(item))
                    .unwrap_or(item.total_duration_seconds.unwrap_or(0) as f64),
                reporter: None,
            }
        });

        let req = InbuiltPlaybackRequest {
            item_id: item.id.clone(),
            stream_url,
            title,
            start_seconds: start_secs,
            hwdec: mpv_cfg.hwdec.clone(),
            cache_size: mpv_cfg.cache_size.clone(),
            audio_passthrough: mpv_cfg.audio_passthrough,
            token: sess.as_ref().map(|s| s.token.clone()),
            local: local.clone(),
            audio_id: aid_arg,
            subtitle_id: sid_arg,
            subtitle_hidden,
            audio_lang: alang_arg,
            subtitle_lang: Some(prefs.preferred_subtitle_language.clone()),
            subtitle_style: self.subtitle_settings,
            subtitle_font: self.subtitle_font.clone(),
            external_subtitles,
            audio_file,
            play_session_id,
            track_map,
            starts_with: (choice.audio, choice.subtitle),
            limited,
            audio_only,
            initial_volume: if audio_only {
                Some(self.music_volume)
            } else {
                self.video_volume.for_next_video()
            },
            initial_muted: audio_only && self.music_muted,
            initial_paused: false,
            initial_speed: None,
            initial_duration: 0.0,
            gpu_renderer: mpv_cfg.gpu_renderer,
        };
        let is_local = local.is_some() || is_probable_local_url(&server_url);
        Some((req, resolved_source_id, is_local, target))
    }

    pub fn play_music_queue(
        &mut self,
        queue: Vec<MediaItem>,
        start_index: usize,
        shuffle: bool,
        cx: &mut Context<Self>,
    ) {
        if queue.is_empty() {
            self.show_toast(tr("No playable tracks found"), true, cx);
            return;
        }
        self.remote.call_off();
        let idx = start_index.min(queue.len() - 1);
        let shuffle_order = if shuffle {
            build_shuffle_order(queue.len(), idx)
        } else {
            Vec::new()
        };
        let (repeat, art_expanded) = self
            .music_player
            .as_ref()
            .map(|mp| (mp.repeat, mp.art_expanded))
            .unwrap_or((MusicRepeatMode::Off, false));
        self.start_music_track_at(queue, idx, shuffle, shuffle_order, repeat, art_expanded, false, cx);
    }

    pub fn music_play_queue_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(mp) = self.music_player.as_ref() else {
            return;
        };
        if index >= mp.queue.len() {
            return;
        }
        self.remote.call_off();
        let queue = mp.queue.clone();
        let shuffle = mp.shuffle;
        let shuffle_order = if shuffle {
            build_shuffle_order(queue.len(), index)
        } else {
            Vec::new()
        };
        let repeat = mp.repeat;
        let art_expanded = mp.art_expanded;
        let queue_open = mp.queue_open;
        self.start_music_track_at(
            queue,
            index,
            shuffle,
            shuffle_order,
            repeat,
            art_expanded,
            queue_open,
            cx,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn start_music_track_at(
        &mut self,
        queue: Vec<MediaItem>,
        idx: usize,
        shuffle: bool,
        shuffle_order: Vec<usize>,
        repeat: MusicRepeatMode,
        art_expanded: bool,
        queue_open: bool,
        cx: &mut Context<Self>,
    ) {
        if self.active_session.is_none() {
            self.show_toast(tr("Connect to a server first"), true, cx);
            return;
        }
        if mpv_runner::find_libmpv_library().is_none() {
            self.active_modal = Some(ActiveModal::Settings(SettingsTab::Engine));
            self.show_toast(
                tr("Inbuilt player engine (libmpv) not installed — install it in Engine settings to play music"),
                true,
                cx,
            );
            return;
        }

        // Stop any fullscreen/PiP video session cleanly before starting inbuilt audio playback.
        if let Some(prev_player) = self.active_inbuilt_player.take()
            && let Some((prev_sess, live_snap)) =
                prev_player.update(cx, |v, cx| v.close_from_state(cx))
            {
                self.stop_inbuilt_session(&prev_sess, &live_snap, false, cx);
            }
        if self.active_pip_session.is_some() || self.active_pip_window.is_some() {
            self.close_active_pip_window(true, cx);
        }

        self.shutdown_active_music_session(cx);

        let Some(track) = queue.get(idx).cloned() else {
            return;
        };
        let Some((req, resolved_source_id, _, played)) = self
            .build_inbuilt_playback_request_with_mode(&track, None, None, None, false, true, None)
        else {
            self.show_toast(tr("The server this track is on isn't connected"), true, cx);
            return;
        };
        let reporter = self.create_playback_reporter(&played, resolved_source_id, 0.0, None);

        match InbuiltMpvPlayer::start(req) {
            Ok(player) => {
                self.music_player = Some(MusicPlayerState {
                    player: Arc::new(player),
                    reporter,
                    current_item: track,
                    queue,
                    current_index: idx,
                    shuffle,
                    shuffle_order,
                    repeat,
                    art_expanded,
                    queue_open,
                    report_started: false,
                    last_report_at: Instant::now(),
                    last_report_paused: None,
                    last_report_secs: 0.0,
                });
                cx.notify();
            }
            Err(e) => {
                self.show_toast(trf("Failed playing music track: {}", &[&crate::backend::jellyfin::user_facing_error(&e)]), true, cx);
            }
        }
    }

    fn shutdown_active_music_session(&mut self, cx: &mut Context<Self>) {
        if let Some(prev) = self.music_player.take() {
            let snap = prev.player.snapshot();
            prev.player.shutdown();
            let pos = effective_playback_stop_secs(
                snap.position_secs,
                snap.duration_secs,
                snap.file_loaded,
                snap.eof_reached,
                prev.reporter.initial_position_secs(),
            );
            if let Some(fut) = prev.reporter.stop_future(pos) {
                cx.spawn(async move |_: WeakEntity<Self>, _| {
                    crate::tokio_rt::run_tokio(fut).await;
                })
                .detach();
            }
        }
    }

    pub fn stop_music_player(&mut self, cx: &mut Context<Self>) {
        self.shutdown_active_music_session(cx);
        cx.notify();
    }

    pub fn music_toggle_pause(&mut self, cx: &mut Context<Self>) {
        if let Some(mp) = self.music_player.as_ref() {
            mp.player.toggle_pause();
            cx.notify();
        }
    }

    pub fn music_seek_absolute(&mut self, secs: f64, cx: &mut Context<Self>) {
        if let Some(mp) = self.music_player.as_ref() {
            mp.player.seek_absolute(secs.max(0.0));
            cx.notify();
        }
    }

    pub fn music_set_volume(&mut self, vol: f64, cx: &mut Context<Self>) {
        let clamped = vol.clamp(0.0, 100.0);
        self.music_volume = clamped;
        if clamped > 0.5 && self.music_muted {
            self.music_muted = false;
            if let Some(mp) = self.music_player.as_ref() {
                mp.player.set_muted(false);
            }
        }
        if let Some(mp) = self.music_player.as_ref() {
            mp.player.set_volume(clamped);
        }
        cx.notify();
    }

    pub fn music_adjust_volume(&mut self, delta: f64, cx: &mut Context<Self>) {
        if delta.abs() < f64::EPSILON || (self.music_muted && delta < 0.0) {
            return;
        }
        let base = if self.music_muted {
            0.0
        } else {
            self.music_volume
        };
        self.music_set_volume(base + delta, cx);
    }

    pub fn music_toggle_mute(&mut self, cx: &mut Context<Self>) {
        self.music_muted = !self.music_muted;
        if let Some(mp) = self.music_player.as_ref() {
            mp.player.set_muted(self.music_muted);
            cx.notify();
        }
    }

    pub fn music_toggle_shuffle(&mut self, cx: &mut Context<Self>) {
        if let Some(mp) = self.music_player.as_mut() {
            mp.shuffle = !mp.shuffle;
            mp.shuffle_order = if mp.shuffle {
                build_shuffle_order(mp.queue.len(), mp.current_index)
            } else {
                Vec::new()
            };
            cx.notify();
        }
    }

    pub fn music_cycle_repeat(&mut self, cx: &mut Context<Self>) {
        if let Some(mp) = self.music_player.as_mut() {
            mp.repeat = mp.repeat.cycle();
            cx.notify();
        }
    }

    pub fn music_toggle_art_expanded(&mut self, cx: &mut Context<Self>) {
        if let Some(mp) = self.music_player.as_mut() {
            mp.art_expanded = !mp.art_expanded;
            cx.notify();
        }
    }

    pub fn music_toggle_queue_open(&mut self, cx: &mut Context<Self>) {
        if let Some(mp) = self.music_player.as_mut() {
            mp.queue_open = !mp.queue_open;
            cx.notify();
        }
    }

    pub fn music_next_track(&mut self, auto_advanced: bool, cx: &mut Context<Self>) {
        let Some(mp) = self.music_player.as_ref() else {
            return;
        };
        let next = compute_next_music_index(
            mp.queue.len(),
            mp.current_index,
            mp.shuffle,
            &mp.shuffle_order,
            mp.repeat,
            auto_advanced,
        );
        let Some(next_idx) = next else {
            if auto_advanced {
                self.stop_music_player(cx);
            }
            return;
        };
        if !auto_advanced {
            self.remote.call_off();
        }
        let queue = mp.queue.clone();
        let shuffle = mp.shuffle;
        let shuffle_order = mp.shuffle_order.clone();
        let repeat = mp.repeat;
        let art_expanded = mp.art_expanded;
        let queue_open = mp.queue_open;
        self.start_music_track_at(
            queue,
            next_idx,
            shuffle,
            shuffle_order,
            repeat,
            art_expanded,
            queue_open,
            cx,
        );
    }

    pub fn music_prev_track(&mut self, cx: &mut Context<Self>) {
        let Some(mp) = self.music_player.as_ref() else {
            return;
        };
        let snap = mp.player.snapshot();
        if snap.position_secs > 4.0 {
            mp.player.seek_absolute(0.0);
            cx.notify();
            return;
        }
        let prev = compute_prev_music_index(
            mp.queue.len(),
            mp.current_index,
            mp.shuffle,
            &mp.shuffle_order,
            mp.repeat,
        );
        let Some(prev_idx) = prev else {
            mp.player.seek_absolute(0.0);
            cx.notify();
            return;
        };
        self.remote.call_off();
        let queue = mp.queue.clone();
        let shuffle = mp.shuffle;
        let shuffle_order = mp.shuffle_order.clone();
        let repeat = mp.repeat;
        let art_expanded = mp.art_expanded;
        let queue_open = mp.queue_open;
        self.start_music_track_at(
            queue,
            prev_idx,
            shuffle,
            shuffle_order,
            repeat,
            art_expanded,
            queue_open,
            cx,
        );
    }

    pub fn poll_music_player_tick(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(mp) = self.music_player.as_mut() else {
            return false;
        };
        let snap = mp.player.snapshot();

        if let Some(err) = snap.error.as_ref() {
            let msg = err.clone();
            self.stop_music_player(cx);
            self.show_toast(msg, true, cx);
            return false;
        }

        if snap.file_loaded && !mp.report_started {
            mp.report_started = true;
            mp.last_report_at = Instant::now();
            mp.last_report_paused = Some(snap.paused);
            mp.last_report_secs = snap.position_secs;
            mp.reporter.report_start(snap.position_secs, snap.paused);
        } else if snap.file_loaded && !snap.eof_reached {
            let elapsed = mp.last_report_at.elapsed();
            let pause_changed = mp.last_report_paused.map(|p| p != snap.paused).unwrap_or(false);
            let jumped = (snap.position_secs - mp.last_report_secs).abs() >= 6.0
                && elapsed >= Duration::from_secs(1);
            if pause_changed || jumped || elapsed >= Duration::from_secs(5) {
                let ev = if pause_changed {
                    if snap.paused { "pause" } else { "unpause" }
                } else {
                    "timeupdate"
                };
                mp.last_report_at = Instant::now();
                mp.last_report_paused = Some(snap.paused);
                mp.last_report_secs = snap.position_secs;
                mp.reporter.report_progress(snap.position_secs, snap.paused, ev);
            }
        }

        self.music_volume = snap.volume;
        self.music_muted = snap.muted;

        if snap.eof_reached {
            self.music_next_track(true, cx);
            return self.music_player.is_some();
        }

        cx.notify();
        true
    }

    /// The version of `item` that `failed` was to report about can't be opened: play the one that
    /// is on the disk, if there is one.
    pub fn play_download_instead(
        &mut self,
        item: MediaItem,
        resume: bool,
        failed: &PlaybackSessionReporter,
        cx: &mut Context<Self>,
    ) {
        // Someone closed the player meanwhile, or started something else.
        let Some(player) = self.active_inbuilt_player.clone().filter(|_| !failed.is_stopped())
        else {
            return;
        };
        let Some(download) = self.downloaded_anyway(&item) else {
            return;
        };
        if let Some(snap) = player.update(cx, |player, _| player.forget_failed()) {
            self.video_left_at(&snap);
        }
        let (source, prefs) = (Some(key_of(download)), self.media_prefs.clone());
        let mpv_cfg = self.mpv_settings.clone();
        self.spawn_mpv_for_item(
            item, source, None, None, resume, prefs, mpv_cfg, PlayedAs::Chosen, cx,
        );
        // Nothing plays there when it couldn't be started.
        if let Some(player) = self.active_inbuilt_player.clone() {
            let news = crustyfin_core::store::downloaded_one_plays();
            player.update(cx, |player, _| player.say_when_loaded(news));
        }
    }

    fn spawn_mpv_for_item(
        &mut self,
        item: MediaItem,
        source_override: Option<SourceKey>,
        audio_override: Option<i32>,
        subtitle_override: Option<Option<i32>>,
        resume: bool,
        prefs: UserMediaPreferences,
        mpv_cfg: MpvEngineSettings,
        played_as: PlayedAs,
        cx: &mut Context<Self>,
    ) {
        self.remote.call_off();
        // A version picked by hand is the one to play, or none.
        let is_usual = matches!(played_as, PlayedAs::Chosen)
            && !self.is_version_picked(&item)
            && (source_override.is_none() || source_override == self.source_to_go_on_with(&item));
        let title = is_usual.then(|| (item.clone(), resume));
        // The copy to play: on the server holding the picked version, with that server's ids.
        let from = match &played_as {
            PlayedAs::Channel(_) => self
                .playback_target(&item, source_override.as_ref())
                .map(|(item, sess)| (item, Some(sess), None)),
            _ => self.plays_from(&item, source_override.as_ref()),
        };
        let Some((item, sess, local)) = from else {
            self.show_toast(tr("The server this title is on isn't connected"), true, cx);
            return;
        };
        let adapt = |req: &mut InbuiltPlaybackRequest| match &played_as {
            PlayedAs::Chosen => {}
            // A Live TV stream plays from where the server opened it, from "now".
            PlayedAs::Channel(tuned) => {
                req.stream_url = tuned.stream.url.clone();
                req.start_seconds = None;
                req.external_subtitles.clear();
                req.audio_file = None;
                req.play_session_id = None;
                req.track_map = TrackMap::default();
                req.starts_with = (None, None);
                req.limited = None;
            }
            PlayedAs::Remote { start_secs } => {
                if let Some(question) = &mut req.limited {
                    question.hurry();
                }
                req.start_seconds = Some(start_secs.round() as u64).filter(|&secs| secs > 0);
            }
        };
        // The reporter of a channel gives it back when playback ends. If nothing gets to play,
        // the last one to let go of it here does.
        // A request that names its play session (a sound file is streamed under it) is reported
        // under it too, so the server ends that stream when playback stops.
        let make_reporter =
            |state: &Self, item: &MediaItem, req: &InbuiltPlaybackRequest, source: Option<String>| {
                let start = req.start_seconds.unwrap_or(0) as f64;
                let (meta, start) = match &played_as {
                    PlayedAs::Chosen => (PlaybackReportMeta::new(&item.id, source), start),
                    PlayedAs::Channel(tuned) => {
                        (PlaybackReportMeta::for_live_stream(&item.id, tuned), 0.0)
                    }
                    PlayedAs::Remote { .. } => {
                        let policy = ReporterPolicy::FirstFrame;
                        let meta = PlaybackReportMeta::new(&item.id, source);
                        (PlaybackReportMeta { policy, ..meta }, start)
                    }
                };
                let meta = match req.play_session_id.clone() {
                    Some(play_session_id) => {
                        PlaybackReportMeta { play_session_id, streams_sound: true, ..meta }
                    }
                    None => meta,
                };
                state.reporter_for(sess.as_ref(), item, meta, start)
            };

        if mpv_cfg.playback_mode == PlaybackEngineMode::Inbuilt {
            self.shutdown_active_music_session(cx);
            // Playing something else from an open player leaves the window as it is.
            let opens_player = self.active_inbuilt_player.is_none();
            if mpv_runner::find_libmpv_library().is_none() {
                self.active_modal = Some(ActiveModal::Settings(SettingsTab::Engine));
                self.show_toast(
                    tr("Inbuilt player engine (libmpv) not installed — install it or switch to System Player in Engine settings"),
                    true,
                    cx,
                );
                return;
            }
            if let Some(prev_player) = self.active_inbuilt_player.take()
                && let Some((prev_sess, live_snap)) =
                    prev_player.update(cx, |v, cx| v.close_from_state(cx))
            {
                self.stop_inbuilt_session(&prev_sess, &live_snap, false, cx);
            }
            if self.active_pip_session.is_some() || self.active_pip_window.is_some() {
                self.close_active_pip_window(true, cx);
            }
            let Some((mut req, resolved_source_id, is_local, played)) = self
                .build_inbuilt_playback_request(
                    &item,
                    source_override.as_ref(),
                    audio_override,
                    subtitle_override,
                    resume,
                    prefs.max_bitrate,
                )
            else {
                return;
            };
            adapt(&mut req);
            self.tell_lacking_sound(&req, &played, audio_override, cx);
            let reporter = make_reporter(self, &item, &req, resolved_source_id.clone());
            match InbuiltPlaybackSession::start(
                req, item, resolved_source_id, is_local, reporter, AskedStream::default(),
            ) {
                Ok(mut playback_sess) => {
                    playback_sess.title_if_it_fails = title.filter(|_| playback_sess.local.is_none());
                    self.activate_inbuilt_session(playback_sess, cx);
                    if opens_player && prefs.start_in_full_screen {
                        self.enter_full_screen(cx);
                    }
                }
                Err(e) => {
                    self.show_toast(
                        trf(
                            "Failed starting inbuilt player: {}",
                            &[&crate::backend::jellyfin::user_facing_error(&e)],
                        ),
                        true,
                        cx,
                    );
                }
            }
            return;
        }

        let mpv_cfg = self.mpv_settings.clone();
        self.shutdown_active_music_session(cx);
        let Some((mut req, resolved_source_id, _, played)) = self.build_inbuilt_playback_request(
            &item,
            source_override.as_ref(),
            audio_override,
            subtitle_override,
            resume,
            // These players can't be followed well enough to know when to have the server stop.
            None,
        ) else {
            return;
        };
        adapt(&mut req);
        let reporter = make_reporter(self, &item, &req, resolved_source_id);
        let audio_file = req.audio_file.take();
        let stream_url = req.stream_url.clone();
        let title = req.title.clone();
        let start_secs = req.start_seconds;
        let alang_arg = req.audio_lang.clone();

        let tok = req.token.clone();
        let item_id = item.id.clone();
        let played_item = item.clone();
        let server = item.origin_server_id.clone().unwrap_or_default();

        self.show_toast(
            trf("Launching external player for “{}”", &[&title]),
            false,
            cx,
        );
        self.tell_lacking_sound(&req, &played, audio_override, cx);

        let generation = self.content_generation;
        let open = self.remote.external_player();
        self.sync_remote();
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let _open = open;
            // mpv takes a sound file the server streams on its command line, numbered after the
            // stream's own sound tracks. When the server won't stream it, the best tracks inside
            // the stream play.
            let mut audio_files = Vec::new();
            let mut refused = false;
            if let Some(file) = audio_file {
                if crate::tokio_rt::try_run_tokio(file.ask).await.unwrap_or(false) {
                    req.audio_id = Some(file.command_line_id.to_string());
                    audio_files.push(file.url);
                } else {
                    play_instead(&mut req, &file.otherwise);
                    refused = true;
                }
            }
            if refused {
                let _ = this.update(cx, |state, cx| {
                    if state.content_generation == generation {
                        state.show_toast(audio_file_refused(), true, cx);
                    }
                });
            }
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
                            tok.as_deref(),
                            local.is_some(),
                            req.audio_id.as_deref(),
                            req.subtitle_id.as_deref(),
                            req.subtitle_hidden,
                            alang_arg.as_deref(),
                            Some(&prefs.preferred_subtitle_language),
                            &req.external_subtitles,
                            &audio_files,
                        )
                    }
                })
                .await;

            match spawn_res {
                Ok(launch) => {
                    eprintln!(
                        "[crustyfin] external player launched: id={} monitor={} ({})",
                        launch.player_id,
                        launch.monitor.is_some(),
                        launch.message
                    );
                    let initial_pos = launch.start_seconds as f64;
                    reporter.report_start(initial_pos, false);
                    let is_told = !reporter.has_no_server();

                    if let Some(notice) = launch.notice.clone() {
                        let _ = this.update(cx, |state, cx| {
                            if state.content_generation != generation {
                                return;
                            }
                            state.show_toast(notice, false, cx);
                        });
                    }

                    let Some(child) = launch.child else {
                        // It plays on, but there is no telling until when.
                        reporter.channel().let_go();
                        return;
                    };

                    let ext_record = Arc::new(Mutex::new(ExternalPlaybackRecord {
                        item_id: item_id.clone(),
                        reporter: reporter.clone(),
                        last_pos_secs: initial_pos,
                        last_paused: false,
                        observed_valid_pos: false,
                        finished: false,
                    }));
                    let rec_for_thread = ext_record.clone();
                    let _ = this.update(cx, |state, _| {
                        if state.content_generation != generation {
                            return;
                        }
                        state
                            .active_external_sessions
                            .retain(|r| !r.lock().map(|g| g.finished).unwrap_or(true));
                        state.active_external_sessions.push(ext_record);
                    });

                    let (tx, mut rx) = futures::channel::mpsc::unbounded::<ExtMonitorMsg>();
                    let monitor = launch.monitor;
                    let _ = std::thread::Builder::new()
                        .name("crustyfin-ext-monitor".into())
                        .spawn(move || {
                            run_external_player_monitor(
                                child,
                                monitor,
                                initial_pos,
                                reporter,
                                rec_for_thread,
                                tx,
                            );
                        });

                    use futures::StreamExt as _;
                    while let Some(msg) = rx.next().await {
                        match msg {
                            ExtMonitorMsg::Progress(secs) => {
                                let _ = this.update(cx, |state, cx| {
                                    if state.content_generation != generation {
                                        return;
                                    }
                                    state.update_local_playback_position(&server, &item_id, secs);
                                    cx.notify();
                                });
                            }
                            ExtMonitorMsg::Stopped {
                                pos_secs,
                                completed,
                            } => {
                                let _ = this.update(cx, |state, cx| {
                                    if state.content_generation != generation {
                                        return;
                                    }
                                    state
                                        .active_external_sessions
                                        .retain(|r| !r.lock().map(|g| g.finished).unwrap_or(true));
                                    let duration = played_item
                                        .total_duration_seconds
                                        .unwrap_or(played_item.duration_minutes * 60);
                                    let place = place_to_show(pos_secs, duration as f64, is_told);
                                    state.update_local_playback_position(
                                        &server,
                                        &item_id,
                                        place.round() as i64,
                                    );
                                    state.follow_shown_copy();
                                    if completed {
                                        state.mirror_completed(&played_item, cx);
                                    }
                                    state.reload_active_item_after_edit(cx);
                                });
                                break;
                            }
                        }
                    }
                }
                Err(err) => {
                    let needs_engine = err.contains("No system media player found")
                        || err.contains("Custom external player path");
                    let _ = this.update(cx, |state, cx| {
                        if state.content_generation != generation {
                            return;
                        }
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
        let (origin, item_id) = self.admin_target(&item);
        let Some(sess) = self.admin_session(origin.as_deref()) else {
            return;
        };
        let jf = self.jellyfin.clone();
        let url = sess.server_url;
        let tok = sess.token;
        let title = item.title.clone();
        self.show_toast(
            trf("Refreshing metadata for “{}”...", &[&title]),
            false,
            cx,
        );

        let generation = self.content_generation;
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let res = crate::tokio_rt::run_tokio(async move {
                jf.refresh_metadata(&url, &item_id, &tok).await
            })
            .await;
            let is_ok = res.is_ok();
            let _ = this.update(cx, |state, cx| {
                if state.content_generation != generation {
                    return;
                }
                match res {
                    Ok(_) => state.show_toast(
                        trf("Metadata refresh queued for “{}”", &[&title]),
                        false,
                        cx,
                    ),
                    Err(e) => state.show_toast(trf("Refresh failed: {}", &[&e]), true, cx),
                }
            });
            if is_ok {
                crate::tokio_rt::run_tokio(async {
                    tokio::time::sleep(std::time::Duration::from_millis(1400)).await;
                })
                .await;
                let _ = this.update(cx, |state, cx| {
                    if state.content_generation != generation {
                        return;
                    }
                    state.reload_active_item_after_edit(cx);
                });
            }
        })
        .detach();
    }

    pub fn trigger_library_scan(&mut self, cx: &mut Context<Self>) {
        let Some(sess) = self.admin_session(None) else {
            return;
        };
        let jf = self.jellyfin.clone();
        let url = sess.server_url;
        let tok = sess.token;

        let generation = self.content_generation;
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let res =
                crate::tokio_rt::run_tokio(async move { jf.refresh_library(&url, &tok).await })
                    .await;
            let _ = this.update(cx, |state, cx| {
                if state.content_generation != generation {
                    return;
                }
                match res {
                    Ok(_) => state.show_toast(tr("Library scan started on server"), false, cx),
                    Err(e) => state.show_toast(trf("Scan failed: {}", &[&e]), true, cx),
                }
            });
        })
        .detach();
    }
}

/// One server's part of the Music tab.
struct MusicPart {
    albums: Vec<MediaItem>,
    suggestions: Vec<MediaItem>,
    artists: Vec<MusicArtist>,
    album_artists: Vec<MusicArtist>,
    playlists: Vec<MediaItem>,
    songs: Vec<MediaItem>,
    genres: Vec<MusicGenreItem>,
    collections: Vec<MediaItem>,
}

#[derive(Debug)]
pub struct ExternalPlaybackRecord {
    pub item_id: String,
    pub reporter: PlaybackSessionReporter,
    pub last_pos_secs: f64,
    pub last_paused: bool,
    pub observed_valid_pos: bool,
    pub finished: bool,
}

enum ExtMonitorMsg {
    Progress(i64),
    Stopped { pos_secs: f64, completed: bool },
}

#[derive(Debug, Clone)]
struct ExternalMonitorState {
    observed_valid_pos: bool,
    last_pos: f64,
    last_dur: f64,
    last_paused: bool,
    saw_eof: bool,
}

impl ExternalMonitorState {
    fn new(initial_pos: f64) -> Self {
        Self {
            observed_valid_pos: false,
            last_pos: initial_pos,
            last_dur: 0.0,
            last_paused: false,
            saw_eof: false,
        }
    }

    fn apply_sample(&mut self, sample: mpv_runner::ExternalMpvIpcState) {
        if sample.stopped {
            // Players like VLC/MPC-HC/PotPlayer remain open on Stop/EOF and reset position to 0.
            // Preserve the last observed playback position and detect EOF near duration.
            if self.observed_valid_pos {
                self.last_paused = true;
                if self.last_dur > 10.0
                    && self.last_pos >= (self.last_dur - 15.0).max(self.last_dur * 0.95)
                {
                    self.saw_eof = true;
                }
            }
            return;
        }
        if let Some(dur) = sample.duration_secs {
            self.last_dur = dur;
        }
        if let Some(pos) = sample.position_secs {
            self.last_pos = pos;
            if pos > 0.5 || self.last_dur > 0.0 {
                self.observed_valid_pos = true;
            }
        }
        if let Some(paused) = sample.paused {
            self.last_paused = paused;
        }
        if sample.eof_reached {
            self.saw_eof = true;
        }
    }
}

fn is_audio(item: &MediaItem) -> bool {
    item.media_type
        .as_deref()
        .is_some_and(|t| t.eq_ignore_ascii_case("Audio"))
}

fn run_external_player_monitor(
    mut child: std::process::Child,
    monitor: Option<mpv_runner::ExternalPlayerMonitor>,
    initial_pos: f64,
    reporter: PlaybackSessionReporter,
    ext_record: Arc<Mutex<ExternalPlaybackRecord>>,
    tx: futures::channel::mpsc::UnboundedSender<ExtMonitorMsg>,
) {
    let started_at = std::time::Instant::now();
    let child_pid = child.id();
    let mut st = ExternalMonitorState::new(initial_pos);
    let mut last_sent_at = std::time::Instant::now();
    let mut last_sent_paused: Option<bool> = None;
    let mut last_sent_pos = initial_pos;
    let mut last_ui_secs = initial_pos.round() as i64;
    let mut hidden_subtitles = monitor
        .as_ref()
        .and_then(mpv_runner::HiddenSubtitleWatch::for_monitor);

    loop {
        std::thread::sleep(Duration::from_millis(450));
        let exited = match child.try_wait() {
            Ok(Some(_)) | Err(_) => true,
            Ok(None) => false,
        };
        if !exited
            && let Some(watch) = hidden_subtitles.as_mut()
            && !watch.check()
        {
            hidden_subtitles = None;
        }
        if let Some(ref mon) = monitor
            && let Ok(sample) =
                mpv_runner::poll_external_player_state(mon, child_pid, started_at.elapsed().as_secs())
        {
            st.apply_sample(sample);
            if let Ok(mut g) = ext_record.lock() {
                g.last_pos_secs = st.last_pos;
                g.last_paused = st.last_paused;
                g.observed_valid_pos = st.observed_valid_pos;
            }
            reporter.set_duration(st.last_dur);
            if st.observed_valid_pos && !exited {
                let elapsed = last_sent_at.elapsed();
                let pause_changed =
                    last_sent_paused.map(|p| p != st.last_paused).unwrap_or(false);
                let seek_jumped =
                    (st.last_pos - last_sent_pos).abs() >= 8.0 && elapsed >= Duration::from_secs(1);
                if pause_changed || seek_jumped || elapsed >= Duration::from_secs(5) {
                    let ev = if pause_changed {
                        if st.last_paused { "pause" } else { "unpause" }
                    } else {
                        "timeupdate"
                    };
                    last_sent_at = std::time::Instant::now();
                    last_sent_paused = Some(st.last_paused);
                    last_sent_pos = st.last_pos;
                    reporter.report_progress(st.last_pos, st.last_paused, ev);
                }
                let pos_round = st.last_pos.round() as i64;
                if (pos_round - last_ui_secs).abs() >= 2 {
                    last_ui_secs = pos_round;
                    let _ = tx.unbounded_send(ExtMonitorMsg::Progress(pos_round));
                }
            }
        }
        if exited {
            break;
        }
    }

    #[cfg(not(target_os = "windows"))]
    if let Some(mpv_runner::ExternalPlayerMonitor::MpvIpc { ref ipc_path, .. }) = monitor {
        let _ = std::fs::remove_file(ipc_path);
    }

    let final_pos = effective_playback_stop_secs(
        st.last_pos,
        st.last_dur,
        st.observed_valid_pos,
        st.saw_eof,
        initial_pos,
    );
    let completed = st.saw_eof || (st.last_dur > 60.0 && final_pos >= st.last_dur * 0.90);
    reporter.stop_blocking(final_pos, Duration::from_secs(4));

    if let Ok(mut g) = ext_record.lock() {
        g.last_pos_secs = final_pos;
        g.finished = true;
    }
    let _ = tx.unbounded_send(ExtMonitorMsg::Stopped {
        pos_secs: final_pos,
        completed,
    });
}

fn nav_push_entry(
    back: &mut Vec<NavHistoryEntry>,
    forward: &mut Vec<NavHistoryEntry>,
    snap: NavHistoryEntry,
) {
    if back
        .last()
        .is_some_and(|last| CrustyFinState::same_nav_location(last, &snap))
    {
        forward.clear();
        return;
    }
    back.push(snap);
    if back.len() > 64 {
        let excess = back.len() - 64;
        back.drain(0..excess);
    }
    forward.clear();
}

fn nav_pop_back(
    back: &mut Vec<NavHistoryEntry>,
    forward: &mut Vec<NavHistoryEntry>,
    cur: NavHistoryEntry,
) -> Option<NavHistoryEntry> {
    let prev = back.pop()?;
    if forward
        .last()
        .is_none_or(|top| !CrustyFinState::same_nav_location(top, &cur))
    {
        forward.push(cur);
    }
    Some(prev)
}

fn nav_pop_forward(
    back: &mut Vec<NavHistoryEntry>,
    forward: &mut Vec<NavHistoryEntry>,
    cur: NavHistoryEntry,
) -> Option<NavHistoryEntry> {
    let next = forward.pop()?;
    if back
        .last()
        .is_none_or(|top| !CrustyFinState::same_nav_location(top, &cur))
    {
        back.push(cur);
    }
    Some(next)
}

fn key_of(download: crustyfin_core::downloads::Download) -> SourceKey {
    SourceKey {
        user_id: Some(download.account.user_id),
        server_id: Some(download.account.server_id),
        item_id: Some(download.item_id),
        source_id: download.source_id,
    }
}

// Rendering the grid only needs references. Cloning a whole library on every
// trackpad tick also copies each title's source, stream and cast metadata.
/// A cheap fingerprint of everything the catalog filters and sorts read, so their results can be
/// reused across frames: the library pages render on every scroll frame, and sorting a large
/// library (lowercasing every title) each time showed up in profiles.
fn catalog_fingerprint(items: &[MediaItem]) -> u64 {
    let mut h = (items.as_ptr() as u64) ^ ((items.len() as u64) << 40);
    let mut mix = |x: u64| h = (h.rotate_left(5) ^ x).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    for m in items {
        mix(m.title.as_ptr() as u64 ^ ((m.title.len() as u64) << 48));
        mix(m.genres.as_ptr() as u64 ^ ((m.genres.len() as u64) << 48));
        mix(m.series_title.as_ref().map_or(0, |t| t.as_ptr() as u64));
        mix(m.date_created.as_ref().map_or(0, |d| d.as_ptr() as u64));
        mix(m.year as u64 ^ ((m.duration_minutes as u64) << 20));
        mix(m.community_rating.map_or(u64::MAX, |r| r.to_bits() as u64)
            ^ (m.is_watched() as u64) << 33
            ^ ((m.is_favorite == Some(true)) as u64) << 34);
    }
    h
}

type CatalogKey = (u64, CatalogFilterMode, CatalogSortBy, Option<String>, String);

thread_local! {
    /// The last few catalog orders and genre lists, by input.
    static CATALOG_ORDERS: MemoSlots<CatalogKey, [usize]> = const { std::cell::RefCell::new(Vec::new()) };
    static CATALOG_GENRES: MemoSlots<u64, [String]> = const { std::cell::RefCell::new(Vec::new()) };
}

const CATALOG_MEMO_SLOTS: usize = 6;

/// Drops the memoized catalog orders and genre lists. Their fingerprint keys on where titles and
/// genres sit in memory, which a newly loaded list may reuse, so call this wherever a catalog list
/// is replaced. (Played and favourite changes in place are fingerprinted by value.)
fn forget_catalog_memos() {
    CATALOG_ORDERS.with_borrow_mut(Vec::clear);
    CATALOG_GENRES.with_borrow_mut(Vec::clear);
}

type MemoSlots<K, V> = std::cell::RefCell<Vec<(K, std::rc::Rc<V>)>>;

fn memoized<K: PartialEq, V: ?Sized>(
    slots: &'static std::thread::LocalKey<MemoSlots<K, V>>,
    key: K,
    compute: impl FnOnce() -> std::rc::Rc<V>,
) -> std::rc::Rc<V> {
    if let Some(hit) = slots.with_borrow(|v| v.iter().find(|(k, _)| *k == key).map(|(_, r)| r.clone())) {
        return hit;
    }
    let value = compute();
    slots.with_borrow_mut(|v| {
        if v.len() >= CATALOG_MEMO_SLOTS {
            v.remove(0);
        }
        v.push((key, value.clone()));
    });
    value
}

pub fn filter_and_sort_catalog<'a>(
    items: &'a [MediaItem],
    filter: CatalogFilterMode,
    sort: CatalogSortBy,
    genre: Option<&str>,
    query: &str,
) -> Vec<&'a MediaItem> {
    let key = (catalog_fingerprint(items), filter, sort, genre.map(str::to_owned), query.to_owned());
    let order = memoized(&CATALOG_ORDERS, key, || {
        let base = items.as_ptr();
        filter_and_sort_catalog_uncached(items, filter, sort, genre, query)
            .into_iter()
            .map(|m| (m as *const MediaItem as usize - base as usize) / std::mem::size_of::<MediaItem>())
            .collect()
    });
    order.iter().filter_map(|&i| items.get(i)).collect()
}

pub fn collect_sorted_genres(items: &[MediaItem]) -> Vec<String> {
    memoized(&CATALOG_GENRES, catalog_fingerprint(items), || {
        collect_sorted_genres_uncached(items).into()
    })
    .to_vec()
}

pub fn build_shuffle_order(len: usize, anchor_idx: usize) -> Vec<usize> {
    if len == 0 {
        return Vec::new();
    }
    let anchor = anchor_idx.min(len - 1);
    let mut rest: Vec<usize> = (0..len).filter(|&i| i != anchor).collect();
    let mut seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64 ^ (d.as_secs().wrapping_mul(0x9E37_79B9_7F4A_7C15)))
        .unwrap_or(0xA5A5_5A5A_1234_5678);
    if seed == 0 {
        seed = 0x517C_C1B7_2722_0A95;
    }
    for i in (1..rest.len()).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let j = (seed as usize) % (i + 1);
        rest.swap(i, j);
    }
    let mut out = Vec::with_capacity(len);
    out.push(anchor);
    out.extend(rest);
    out
}

pub fn compute_next_music_index(
    queue_len: usize,
    cur_idx: usize,
    shuffle: bool,
    shuffle_order: &[usize],
    repeat: MusicRepeatMode,
    auto_advanced: bool,
) -> Option<usize> {
    if queue_len == 0 {
        return None;
    }
    let cur = cur_idx.min(queue_len - 1);
    if auto_advanced && repeat == MusicRepeatMode::One {
        return Some(cur);
    }
    if shuffle && shuffle_order.len() == queue_len {
        let pos = shuffle_order.iter().position(|&x| x == cur).unwrap_or(0);
        if pos + 1 < shuffle_order.len() {
            return Some(shuffle_order[pos + 1]);
        }
        if repeat != MusicRepeatMode::Off {
            return Some(shuffle_order[0]);
        }
        return None;
    }
    if cur + 1 < queue_len {
        Some(cur + 1)
    } else if repeat != MusicRepeatMode::Off {
        Some(0)
    } else {
        None
    }
}

pub fn compute_prev_music_index(
    queue_len: usize,
    cur_idx: usize,
    shuffle: bool,
    shuffle_order: &[usize],
    repeat: MusicRepeatMode,
) -> Option<usize> {
    if queue_len == 0 {
        return None;
    }
    let cur = cur_idx.min(queue_len - 1);
    if shuffle && shuffle_order.len() == queue_len {
        let pos = shuffle_order.iter().position(|&x| x == cur).unwrap_or(0);
        if pos > 0 {
            return Some(shuffle_order[pos - 1]);
        }
        if repeat != MusicRepeatMode::Off {
            return Some(shuffle_order[shuffle_order.len() - 1]);
        }
        return None;
    }
    if cur > 0 {
        Some(cur - 1)
    } else if repeat != MusicRepeatMode::Off {
        Some(queue_len - 1)
    } else {
        None
    }
}

/// The version of `item` a details page shows: `picked`, else the first.
fn shown_source<'a>(item: &'a MediaItem, picked: Option<&SourceKey>) -> Option<&'a MediaSourceItem> {
    let sources = item.media_sources.as_deref().unwrap_or(&[]);
    picked
        .and_then(|key| sources.iter().find(|s| s.matches(key)))
        .or_else(|| sources.first())
}

/// The tracks a details page shows and plays: `by_hand` where the viewer picked one on the page,
/// otherwise what `prefs` choose. Only the hand picks are kept between drawings, so new settings
/// change the rest.
fn shown_tracks(
    item: &MediaItem,
    picked_source: Option<&SourceKey>,
    prefs: &UserMediaPreferences,
    by_hand: TrackOverrides,
) -> TrackChoice {
    let tracks = shown_source(item, picked_source)
        .map(|s| s.media_streams.as_slice())
        .or(item.media_streams.as_deref())
        .unwrap_or(&[]);
    playback_selection(item, tracks, prefs, by_hand)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_item(id: &str, title: &str, year: i32, played: bool, fav: bool, rating: Option<f32>) -> MediaItem {
        MediaItem {
            origin_user_id: None,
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
            origin_server_id: None,
            origin_server_name: None,
            provider_ids: None,
            merged_origins: Vec::new(),
            last_played_date: None,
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
    fn a_changed_date_added_is_seen_by_the_kept_order() {
        let mut items = vec![
            sample_item("1", "Alpha", 2020, false, false, None),
            sample_item("2", "Zebra", 2020, false, false, None),
        ];
        let first = |items: &[MediaItem]| {
            let sort = CatalogSortBy::AddedDesc;
            filter_and_sort_catalog(items, CatalogFilterMode::All, sort, None, "")[0].id.clone()
        };
        assert_eq!(first(&items), "1");
        items[1].date_created = Some("2026-01-02T10:00:00Z".into());
        assert_eq!(first(&items), "2");
    }

    fn test_media_item(id: &str, genres: &[&str]) -> MediaItem {
        MediaItem {
            origin_user_id: None,
            id: id.to_string(),
            title: format!("Title {id}"),
            series_title: None,
            series_id: None,
            season_id: None,
            season_number: None,
            episode_number: None,
            album_artist: None,
            year: 2024,
            rating: "PG-13".to_string(),
            resolution: "1080p".to_string(),
            audio_codec: "AAC".to_string(),
            duration_minutes: 45,
            playback_position_seconds: None,
            total_duration_seconds: None,
            overview: String::new(),
            tagline: None,
            original_title: None,
            genres: genres.iter().map(|g| (*g).to_string()).collect(),
            backdrop_url: String::new(),
            poster_url: String::new(),
            thumb_url: None,
            logo_url: None,
            parent_thumb_item_id: None,
            parent_thumb_image_tag: None,
            is_played: None,
            is_favorite: None,
            direct_play_supported: true,
            media_type: None,
            stream_url: None,
            media_sources: None,
            media_streams: None,
            people: None,
            community_rating: None,
            official_rating: None,
            production_locations: None,
            date_created: None,
            premiere_date: None,
            album: None,
            album_id: None,
            artists: None,
            child_count: None,
            origin_server_id: None,
            origin_server_name: None,
            provider_ids: None,
            merged_origins: Vec::new(),
            last_played_date: None,
        }
    }

    #[test]
    fn collect_sorted_genres_filters_lowercase_tag_noise_and_dedups_case_insensitively() {
        let items = vec![
            test_media_item(
                "1",
                &[
                    "Action",
                    "action",
                    "detective",
                    "dystopia",
                    "gunfights",
                    "other planet",
                    "Sci-Fi",
                    "sci-fi",
                    "  ",
                ],
            ),
            test_media_item("2", &["crime", "Drama", "drama"]),
        ];
        assert_eq!(
            collect_sorted_genres(&items),
            vec!["Action", "Drama", "Sci-Fi"]
        );

        let all_lower = vec![test_media_item("3", &["action", "drama", "action"])];
        assert_eq!(collect_sorted_genres(&all_lower), vec!["action", "drama"]);
    }

    #[test]
    fn music_subviews_place_suggestions_last() {
        let all = MusicSubView::all();
        assert_eq!(all.last().copied(), Some(MusicSubView::Suggestions));
    }

    #[test]
    fn music_queue_shuffle_and_repeat_transitions_work() {
        let order = build_shuffle_order(5, 2);
        assert_eq!(order.len(), 5);
        assert_eq!(order[0], 2);
        let mut sorted = order.clone();
        sorted.sort();
        assert_eq!(sorted, vec![0, 1, 2, 3, 4]);

        // Sequential transitions
        assert_eq!(
            compute_next_music_index(4, 1, false, &[], MusicRepeatMode::Off, false),
            Some(2)
        );
        assert_eq!(
            compute_next_music_index(4, 3, false, &[], MusicRepeatMode::Off, true),
            None
        );
        assert_eq!(
            compute_next_music_index(4, 3, false, &[], MusicRepeatMode::All, true),
            Some(0)
        );
        assert_eq!(
            compute_next_music_index(4, 2, false, &[], MusicRepeatMode::One, true),
            Some(2)
        );
        assert_eq!(
            compute_prev_music_index(4, 0, false, &[], MusicRepeatMode::Off),
            None
        );
        assert_eq!(
            compute_prev_music_index(4, 0, false, &[], MusicRepeatMode::All),
            Some(3)
        );

        // Shuffle order transitions
        let shuf = vec![2, 0, 3, 1];
        assert_eq!(
            compute_next_music_index(4, 2, true, &shuf, MusicRepeatMode::Off, false),
            Some(0)
        );
        assert_eq!(
            compute_prev_music_index(4, 0, true, &shuf, MusicRepeatMode::Off),
            Some(2)
        );
    }

    #[test]
    fn external_monitor_stopped_state_preserves_progress_and_detects_eof() {
        // Initial Stopped before load preserves resume bookmark (initial_pos = 1800)
        let mut st = ExternalMonitorState::new(1800.0);
        st.apply_sample(mpv_runner::ExternalMpvIpcState {
            stopped: true,
            ..Default::default()
        });
        assert!(!st.observed_valid_pos);
        assert_eq!(
            effective_playback_stop_secs(st.last_pos, st.last_dur, st.observed_valid_pos, st.saw_eof, 1800.0),
            1800.0
        );

        // Mid-playback Stopped (manual stop) does NOT zero out last_pos
        let mut mid = ExternalMonitorState::new(0.0);
        mid.apply_sample(mpv_runner::ExternalMpvIpcState {
            position_secs: Some(2400.0),
            duration_secs: Some(5400.0),
            paused: Some(false),
            eof_reached: false,
            stopped: false,
        });
        mid.apply_sample(mpv_runner::ExternalMpvIpcState {
            stopped: true,
            ..Default::default()
        });
        assert!(mid.observed_valid_pos);
        assert_eq!(mid.last_pos, 2400.0);
        assert!(!mid.saw_eof);

        // Near-end Stopped triggers EOF completion cleanly
        let mut eof = ExternalMonitorState::new(0.0);
        eof.apply_sample(mpv_runner::ExternalMpvIpcState {
            position_secs: Some(5392.0),
            duration_secs: Some(5400.0),
            paused: Some(false),
            eof_reached: false,
            stopped: false,
        });
        eof.apply_sample(mpv_runner::ExternalMpvIpcState {
            stopped: true,
            ..Default::default()
        });
        assert!(eof.saw_eof);
        assert_eq!(
            effective_playback_stop_secs(eof.last_pos, eof.last_dur, eof.observed_valid_pos, eof.saw_eof, 0.0),
            5400.0
        );
    }

    #[test]
    fn navigation_history_handles_view_details_series_back_and_forward() {
        let ep = crate::backend::normalizer::normalize_jellyfin_item(
            &serde_json::json!({
                "Id": "ep-1",
                "SeriesId": "ser-1",
                "SeasonId": "sea-1",
                "Type": "Episode",
                "Name": "Pilot",
                "SeriesName": "Show"
            }),
            "http://localhost",
        );
        let ser = crate::backend::normalizer::normalize_jellyfin_item(
            &serde_json::json!({
                "Id": "ser-1",
                "Type": "Series",
                "Name": "Show"
            }),
            "http://localhost",
        );
        let entry = |view: &str, details: Option<&MediaItem>| NavHistoryEntry {
            active_view_id: view.to_string(),
            details_item: details.cloned(),
            selected_season_id: None,
            music_sub_view: MusicSubView::Albums,
            music_drill: None,
        };

        let mut back = Vec::new();
        let mut forward = Vec::new();
        let mut current = entry("home", None);

        // Home -> Movies -> Episode -> Series
        nav_push_entry(&mut back, &mut forward, current.clone());
        current = entry("movies-lib", None);
        nav_push_entry(&mut back, &mut forward, current.clone());
        current = entry("movies-lib", Some(&ep));
        nav_push_entry(&mut back, &mut forward, current.clone());
        current = entry("movies-lib", Some(&ser));
        assert_eq!(back.len(), 3);

        // Back 3 times to Home
        current = nav_pop_back(&mut back, &mut forward, current).unwrap();
        assert_eq!(current.details_item.as_ref().map(|m| m.id.as_str()), Some("ep-1"));
        current = nav_pop_back(&mut back, &mut forward, current).unwrap();
        assert!(current.details_item.is_none());
        assert_eq!(current.active_view_id, "movies-lib");
        current = nav_pop_back(&mut back, &mut forward, current).unwrap();
        assert_eq!(current.active_view_id, "home");
        assert!(nav_pop_back(&mut back, &mut forward, current.clone()).is_none());

        // Forward 3 times to Series
        current = nav_pop_forward(&mut back, &mut forward, current).unwrap();
        assert_eq!(current.active_view_id, "movies-lib");
        current = nav_pop_forward(&mut back, &mut forward, current).unwrap();
        assert_eq!(current.details_item.as_ref().map(|m| m.id.as_str()), Some("ep-1"));
        current = nav_pop_forward(&mut back, &mut forward, current).unwrap();
        assert_eq!(current.details_item.as_ref().map(|m| m.id.as_str()), Some("ser-1"));
        assert!(nav_pop_forward(&mut back, &mut forward, current.clone()).is_none());

        // Stepping back once then pushing a new navigation clears forward stack
        current = nav_pop_back(&mut back, &mut forward, current).unwrap();
        assert_eq!(forward.len(), 1);
        nav_push_entry(&mut back, &mut forward, current);
        assert!(forward.is_empty());
    }

    /// A film in two versions with English and Japanese sound and English and French subtitles,
    /// in a different order in each.
    fn film_with_tracks() -> MediaItem {
        let streams = |first: &str, second: &str| {
            serde_json::json!([
                { "Type": "Video", "Index": 0, "Codec": "h264" },
                { "Type": "Audio", "Index": 1, "Codec": "aac", "Language": first, "Channels": 2 },
                { "Type": "Audio", "Index": 2, "Codec": "aac", "Language": second, "Channels": 2 },
                { "Type": "Subtitle", "Index": 3, "Codec": "subrip", "Language": "eng" },
                { "Type": "Subtitle", "Index": 4, "Codec": "subrip", "Language": "fre" }
            ])
        };
        normalize_jellyfin_item(
            &serde_json::json!({
                "Id": "film", "Name": "Film", "Type": "Movie",
                "MediaSources": [
                    { "Id": "a", "Name": "A", "MediaStreams": streams("eng", "jpn") },
                    { "Id": "b", "Name": "B", "MediaStreams": streams("jpn", "eng") }
                ]
            }),
            "http://a.example.test",
        )
    }

    fn prefs(audio: &str, mode: &str, subtitles: &str) -> UserMediaPreferences {
        UserMediaPreferences {
            preferred_audio_language: audio.into(),
            default_subtitle_mode: mode.into(),
            preferred_subtitle_language: subtitles.into(),
            ..Default::default()
        }
    }

    #[test]
    fn details_page_tracks_follow_the_settings_unless_picked_by_hand() {
        let film = film_with_tracks();
        let before = prefs("eng", "off", "eng");
        let after = prefs("jpn", "always", "fre");
        let shown = |prefs: &UserMediaPreferences, by_hand: TrackOverrides| {
            let c = shown_tracks(&film, None, prefs, by_hand);
            (c.audio, c.subtitle)
        };

        // Nothing picked on the page: new settings pick anew.
        let auto = TrackOverrides::default();
        assert_eq!(shown(&before, auto), (Some(1), None));
        assert_eq!(shown(&after, auto), (Some(2), Some(4)));

        // Sound picked by hand stays; the subtitles still follow the settings.
        let english = TrackOverrides { audio: Some(1), ..Default::default() };
        assert_eq!(shown(&after, english), (Some(1), Some(4)));

        // Subtitles picked by hand stay, off included; the sound still follows the settings.
        let off = TrackOverrides { subtitle: Some(None), ..Default::default() };
        assert_eq!(shown(&after, off), (Some(2), None));
        let english_subs = TrackOverrides { subtitle: Some(Some(3)), ..Default::default() };
        assert_eq!(shown(&after, english_subs), (Some(2), Some(3)));
    }

    #[test]
    fn details_page_tracks_come_from_the_version_picked() {
        let film = film_with_tracks();
        let english = prefs("eng", "off", "eng");
        let first = shown_source(&film, None).map(|s| s.id.as_str());
        assert_eq!(first, Some("a"));
        assert_eq!(shown_tracks(&film, None, &english, TrackOverrides::default()).audio, Some(1));

        let b = film.media_sources.as_ref().unwrap()[1].key();
        assert_eq!(shown_source(&film, Some(&b)).map(|s| s.id.as_str()), Some("b"));
        let c = shown_tracks(&film, Some(&b), &english, TrackOverrides::default());
        assert_eq!(c.audio, Some(2));
    }
}

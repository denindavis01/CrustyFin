//! The library as an app without its own copy of it sees it: who is signed in, the servers taking
//! part and how they are doing, what each returned, and the changes made since. Android uses this;
//! the desktop keeps the same things in its UI state.
//!
//! One lock guards the state. It is never held across a request, and events are sent after it is
//! released, so a listener can call straight back in.

pub(crate) mod accounts;
mod downloading;
mod handover;
mod items;
mod load;
mod offline;
mod people;
mod play;
mod remote;
mod rows;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock, Weak};
use std::time::{Duration, Instant, SystemTime};

use anyhow::Context as _;
use reqwest::Url;

use crate::cache::CacheManager;
use crate::downloads::Downloads;
use crate::federation::{self, OriginTag};
use crate::host_policy::is_under;
use crate::i18n::{self, tr};
use crate::jellyfin::JellyfinService;
use crate::library::{
    MemberSnapshot, MergedLibrary, PoolView, RecentChoices, origin_tag_for_session,
};
use crate::models::{
    FederationSettings, HiddenNextUp, JellyfinServer, JellyfinSession, MediaItem, SourceKey,
    UserHomePreferences, UserMediaPreferences,
};
use crate::progress::Progress;

pub use accounts::{QuickConnect, ServerRow};
pub use downloading::{Asked, Leaving, LeftBehind};
pub use items::{DetailsPage, LibraryTab};
pub use people::{PersonPage, PersonRef};
pub use play::{PlayRequest, Playback, TrackPick};
pub use remote::{Refusal, RemoteDevice, RemoteDevices, TitleAt};

/// Names one server's copy of a title. It means the same after the app restarts, so it is what
/// screens keep to find their way back.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ItemRef {
    pub server_id: String,
    pub user_id: String,
    pub item_id: String,
    pub series_id: Option<String>,
    pub season_id: Option<String>,
}

impl ItemRef {
    pub fn of(item: &MediaItem) -> Self {
        Self {
            server_id: item.origin_server_id.clone().unwrap_or_default(),
            user_id: item.origin_user_id.clone().unwrap_or_default(),
            item_id: item.id.clone(),
            series_id: item.series_id.clone(),
            season_id: item.season_id.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreEvent {
    /// The lists changed. `revision` only grows.
    LibraryUpdated { revision: u64 },
    /// One copy's watched mark, favourite or position changed.
    ItemUpdated { server_id: String, item_id: String },
    /// Part of a page being loaded is there: ask [`LibraryStore::known_details`].
    PageArrived { server_id: String, item_id: String },
    /// A server came, went, or finished loading.
    MemberStatus,
    /// Another profile is signed in, or none.
    AccountChanged,
    /// The signed-in profile must sign in again.
    SessionExpired,
    Toast {
        message: String,
        is_error: bool,
        /// Pass to [`LibraryStore::undo`] to offer Undo.
        undo: Option<u64>,
    },
}

impl StoreEvent {
    fn error(message: impl Into<String>) -> Self {
        Self::Toast {
            message: message.into(),
            is_error: true,
            undo: None,
        }
    }

    fn info(message: impl Into<String>) -> Self {
        Self::Toast {
            message: message.into(),
            is_error: false,
            undo: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Health {
    /// Not heard from yet since signing in.
    Connecting,
    Online,
    Offline,
    /// It turned the saved sign-in down.
    NeedsSignIn,
}

/// A server taking part, and how it is doing.
#[derive(Debug, Clone)]
pub struct Member {
    pub tag: OriginTag,
    /// The profile used there; `server_url` is the address in use.
    pub session: JellyfinSession,
    pub is_primary: bool,
    pub health: Health,
    pub ping_ms: Option<u64>,
    pub version: Option<String>,
    pub is_admin: Option<bool>,
    /// Whether it converts video for this account, when it said.
    pub can_convert: Option<bool>,
    /// Whether this account may download files there, when it said.
    pub can_download: Option<bool>,
    pub last_error: Option<String>,
    local_url: Option<String>,
    remote_url: Option<String>,
    /// Home rows and catalogs still on their way.
    home_pending: bool,
    catalogs_pending: bool,
    /// A load or a check is running.
    busy: bool,
    /// Some list didn't arrive, so load again even though the server answers.
    incomplete: bool,
    last_probe: Option<Instant>,
}

#[derive(Default)]
struct State {
    /// Counts sign-ins and sign-outs. Work begun under an earlier one is dropped.
    generation: u64,
    /// Counts refreshes. A refresh replaces the loads before it.
    load_epoch: u64,
    active: Option<JellyfinSession>,
    /// The saved server `active` belongs to. Kept here because a [`PoolView`] leaves out servers
    /// that are offline, even this one.
    primary_id: String,
    expired: bool,
    servers: Vec<JellyfinServer>,
    profiles: Vec<JellyfinSession>,
    links: FederationSettings,
    hidden: Vec<HiddenNextUp>,
    members: Vec<Member>,
    snapshots: HashMap<String, MemberSnapshot>,
    /// What each server picked at random for the spotlight.
    picks: HashMap<String, Vec<MediaItem>>,
    /// The spotlight is to be another one as soon as there is something to pick from.
    new_spotlight: bool,
    /// The spotlight comes from the Home saved by an earlier launch, so its titles may be out of
    /// date.
    old_spotlight: bool,
    /// Servers whose part of Home changed since it was saved.
    unsaved: HashSet<String>,
    /// Addresses at which a server has answered as itself since the app started.
    verified: HashSet<String>,
    /// The address chosen for a server, by its id. Without one the first that answers is used.
    addresses: HashMap<String, String>,
    lib: MergedLibrary,
    /// What Recently Added is loaded with.
    recent: RecentChoices,
    /// Items of the tabs that need their own request, by library id.
    tabs: HashMap<String, Vec<MediaItem>>,
    /// Details pages opened lately, the newest last.
    pages: Vec<DetailsPage>,
    /// Episodes of seasons loaded lately, the newest last.
    seasons: Vec<items::SeasonKept>,
    /// People's pages opened lately, the newest last.
    people: Vec<(PersonRef, PersonPage)>,
    revision: u64,
    removal: Option<rows::RowRemoval>,
    next_removal_id: u64,
    /// Counts the changes to Continue Watching made by hand.
    row_edits: u64,
    /// Shared with each of them until its server has answered.
    row_writes: Arc<()>,
    /// Servers whose sign-in is being checked after they refused it.
    confirming: HashSet<String>,
}

type Events = Vec<StoreEvent>;

/// After this long off the screen, what is shown is out of date.
const LONG_AWAY: Duration = Duration::from_secs(30 * 60);
/// How many pages are loaded ahead at once.
const LOADED_AHEAD: usize = 2;

/// Why work for a screen was dropped.
fn another_profile() -> &'static str {
    tr("Another profile was signed in meanwhile")
}

fn sign_in_first() -> &'static str {
    tr("Sign in first")
}

struct Inner {
    jf: Arc<JellyfinService>,
    cache: Arc<CacheManager>,
    listener: Box<dyn Fn(StoreEvent) + Send + Sync>,
    state: Mutex<State>,
    /// Woken after every change, for work waiting on a server.
    changed: tokio::sync::watch::Sender<()>,
    /// Which header to send to which address. Image loading reads it constantly, so it doesn't
    /// wait for the state.
    headers: RwLock<Vec<(Url, String)>>,
    foreground: AtomicBool,
    /// Lets other devices control this one, on a TV.
    remote: std::sync::OnceLock<crate::remote::RemoteTarget>,
    hand_overs: handover::HandOvers,
    progress: Progress,
    /// Titles kept on this device, where the app has that.
    downloads: std::sync::OnceLock<Downloads>,
    /// Those that play now, whose files have to stay.
    downloads_playing: Mutex<Vec<String>>,
    /// When the app left the screen.
    away_since: Mutex<Option<SystemTime>>,
    /// Pages are loaded ahead a few at a time.
    ahead: tokio::sync::Semaphore,
    launch_seed: u64,
}

#[derive(Clone)]
pub struct LibraryStore(Arc<Inner>);

/// The sign-in and refresh a piece of work belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Epoch {
    generation: u64,
    load: u64,
}

impl LibraryStore {
    /// `launch_seed` orders the spotlight; a new one each launch keeps it fresh. Nothing is
    /// loaded until [`Self::start`].
    pub fn new(
        jf: Arc<JellyfinService>,
        cache: Arc<CacheManager>,
        launch_seed: u64,
        listener: impl Fn(StoreEvent) + Send + Sync + 'static,
    ) -> Self {
        let store = Self(Arc::new(Inner {
            progress: Progress::open(cache.clone()),
            away_since: Mutex::default(),
            ahead: tokio::sync::Semaphore::new(LOADED_AHEAD),
            jf,
            cache,
            listener: Box::new(listener),
            state: Mutex::default(),
            changed: tokio::sync::watch::channel(()).0,
            headers: RwLock::default(),
            foreground: AtomicBool::new(true),
            remote: std::sync::OnceLock::new(),
            downloads: std::sync::OnceLock::new(),
            downloads_playing: Mutex::default(),
            hand_overs: handover::HandOvers::default(),
            launch_seed,
        }));
        store.update(|st, _| {
            st.active = store.0.cache.get_active_session();
            store.read_accounts(st);
        });
        store
    }

    /// Show Home as it was last time, load the signed-in profile's library and start watching
    /// the servers.
    pub fn start(&self) {
        let loads = self.update(|st, events| {
            self.restore_home(st, events);
            let loads = self.begin_load(st, events);
            // The spotlight someone is looking at by then stays.
            st.new_spotlight = !st.old_spotlight;
            loads
        });
        self.run_loads(loads);
        self.watch_servers();
    }

    /// Whether the app is on screen. While it isn't, servers aren't checked, and other devices
    /// can't control this one. After a long time away everything is loaded again.
    pub fn set_foreground(&self, foreground: bool) {
        self.0.foreground.store(foreground, Ordering::Release);
        self.relink(&self.lock());
        if !foreground {
            // The app may be stopped at any time from now on.
            self.save_homes_soon();
        }
        // The clock on the wall also counts while the device sleeps.
        let now = SystemTime::now();
        let since = {
            let mut away = self.0.away_since.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::replace(&mut *away, (!foreground).then_some(now))
        };
        let away = since.and_then(|since| now.duration_since(since).ok());
        if foreground
            && away.is_some_and(|away| away >= LONG_AWAY)
            && self.active_session().is_some()
        {
            self.refresh();
        }
    }

    pub fn cache(&self) -> &Arc<CacheManager> {
        &self.0.cache
    }

    pub fn active_session(&self) -> Option<JellyfinSession> {
        self.lock().active.clone()
    }

    /// The signed-in profile's choices for playing.
    pub fn media_prefs(&self) -> UserMediaPreferences {
        match self.active_session() {
            Some(s) => self.0.cache.get_user_media_prefs(&s.server_url, &s.user_id),
            None => self.0.cache.get_media_prefs(),
        }
    }

    pub fn set_media_prefs(&self, prefs: &UserMediaPreferences) -> anyhow::Result<()> {
        let session = self.active_session().context(sign_in_first())?;
        let cache = &self.0.cache;
        cache.set_user_media_prefs(&session.server_url, &session.user_id, prefs)
    }

    /// How the signed-in profile wants Home.
    pub fn home_prefs(&self) -> UserHomePreferences {
        self.active_session()
            .map(|s| self.home_prefs_of(&s))
            .unwrap_or_default()
    }

    /// The same for the profile of `session`, whichever is signed in by now.
    pub fn home_prefs_of(&self, session: &JellyfinSession) -> UserHomePreferences {
        let cache = &self.0.cache;
        cache
            .get_user_home_prefs(&session.server_url, &session.user_id)
            .normalized()
    }

    pub fn set_home_prefs(&self, prefs: &UserHomePreferences) -> anyhow::Result<()> {
        let session = self.active_session().context(sign_in_first())?;
        self.set_home_prefs_of(&session, prefs)
    }

    pub fn set_home_prefs_of(
        &self,
        session: &JellyfinSession,
        prefs: &UserHomePreferences,
    ) -> anyhow::Result<()> {
        let cache = &self.0.cache;
        cache.set_user_home_prefs(&session.server_url, &session.user_id, prefs)?;
        let loaded = self.lock().recent;
        if RecentChoices::of(prefs).needs_reload(loaded) {
            self.refresh();
        }
        // Home is drawn again.
        self.update(|st, events| {
            events.push(StoreEvent::LibraryUpdated {
                revision: st.revision,
            });
        });
        Ok(())
    }

    /// Change the interface language, also of what is loaded already.
    pub fn set_language(&self, language: i18n::Language) {
        i18n::set_language(language);
        self.update(|st, events| self.rebuild(st, events));
    }

    /// Whether the signed-in profile has to sign in again.
    pub fn session_expired(&self) -> bool {
        self.lock().expired
    }

    pub fn members(&self) -> Vec<Member> {
        self.lock().members.clone()
    }

    pub fn generation(&self) -> u64 {
        self.lock().generation
    }

    /// Several servers are shown together, so cards say which one they come from.
    pub fn shows_servers(&self) -> bool {
        self.lock().members.len() > 1
    }

    /// Read the merged lists. `read` runs under the lock: copy out what's needed and return.
    pub fn with_library<R>(&self, read: impl FnOnce(&MergedLibrary) -> R) -> R {
        read(&self.lock().lib)
    }

    /// Home has nothing to show yet, and some server may still answer.
    pub fn home_loading(&self) -> bool {
        self.lock().members.iter().any(|m| m.home_pending)
    }

    /// Some server's full library is still on its way.
    pub fn catalogs_loading(&self) -> bool {
        self.lock().members.iter().any(|m| m.catalogs_pending)
    }

    /// The `Authorization` value for `url`, when it is on a server signed in to. The longest
    /// matching address wins, as several servers can share one host.
    pub fn auth_header_for(&self, url: &str) -> Option<String> {
        let url = Url::parse(url).ok()?;
        if !url.username().is_empty() || url.password().is_some() {
            return None;
        }
        let headers = self.0.headers.read().unwrap_or_else(|e| e.into_inner());
        headers
            .iter()
            .filter(|(base, _)| is_under(base, &url))
            .max_by_key(|(base, _)| base.path().trim_end_matches('/').len())
            .map(|(_, header)| header.clone())
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Change the state, then tell the listener what `change` noted.
    fn update<R>(&self, change: impl FnOnce(&mut State, &mut Events) -> R) -> R {
        let mut events = Events::new();
        let out = change(&mut self.lock(), &mut events);
        self.0.changed.send_replace(());
        for event in events {
            (self.0.listener)(event);
        }
        out
    }

    /// Like [`Self::update`], unless the profile or the refresh `at` belongs to is over.
    fn update_at<R>(
        &self,
        at: Epoch,
        change: impl FnOnce(&mut State, &mut Events) -> R,
    ) -> Option<R> {
        self.update(|st, events| (st.epoch() == at).then(|| change(st, events)))
    }

    /// Like [`Self::update`], unless another profile is signed in by now.
    fn update_for<R>(
        &self,
        generation: u64,
        change: impl FnOnce(&mut State, &mut Events) -> R,
    ) -> Option<R> {
        self.update(|st, events| (st.generation == generation).then(|| change(st, events)))
    }

    fn weak(&self) -> Weak<Inner> {
        Arc::downgrade(&self.0)
    }

    /// Saved servers and profiles, and what is linked to the signed-in one.
    fn read_accounts(&self, st: &mut State) {
        let cache = &self.0.cache;
        st.servers = cache.get_saved_servers().unwrap_or_default();
        st.profiles = cache.get_saved_profiles().unwrap_or_default();
        st.hidden = cache.get_hidden_next_up();
        st.addresses = accounts::chosen_addresses(cache, &st.servers);
        (st.primary_id, st.links) = match &st.active {
            Some(session) => {
                let id = origin_tag_for_session(&st.servers, session).server_id;
                let links = cache.get_federation_settings(&id, &session.user_id);
                (id, links)
            }
            None => Default::default(),
        };
        st.apply_copy_choice();
    }
}

impl State {
    fn epoch(&self) -> Epoch {
        Epoch {
            generation: self.generation,
            load: self.load_epoch,
        }
    }

    /// "Best quality only" counts while the Unified Library is on.
    fn apply_copy_choice(&self) {
        federation::set_best_copy_only(self.links.enabled && self.links.best_copy_only);
    }

    fn member(&self, server_id: &str) -> Option<&Member> {
        self.members.iter().find(|m| m.tag.server_id == server_id)
    }

    fn member_mut(&mut self, server_id: &str) -> Option<&mut Member> {
        self.members
            .iter_mut()
            .find(|m| m.tag.server_id == server_id)
    }

    /// Every list a title can be in, the fullest first.
    fn all_items(&self) -> impl Iterator<Item = &MediaItem> {
        let lib = &self.lib;
        self.pages
            .iter()
            .rev()
            .flat_map(|page| {
                std::iter::once(&page.item)
                    .chain(&page.episodes)
                    .chain(&page.titles)
            })
            .chain(&lib.movies)
            .chain(&lib.shows)
            .chain(&lib.youtube)
            .chain(self.tabs.values().flatten())
            .chain(&lib.continue_watching)
            .chain(&lib.next_up)
            .chain(&lib.recent)
            .chain(&lib.recent_movies)
            .chain(&lib.recent_shows)
            .chain(lib.recent_libraries.iter().flat_map(|row| &row.items))
            .chain(&lib.hero)
            .chain(self.people.iter().rev().flat_map(|(_, page)| &page.titles))
    }

    /// The title `item` names, as the lists show it.
    fn find(&self, item: &ItemRef) -> Option<&MediaItem> {
        self.all_items()
            .find(|m| m.has_origin(Some(&item.server_id), &item.item_id))
    }
}

/// The version of a title to play, once its server is known to be reachable.
#[derive(Debug, Clone)]
struct PlaybackCopy {
    /// The title with that server's ids and only its versions.
    pub item: MediaItem,
    pub session: JellyfinSession,
    pub source: Option<SourceKey>,
}

impl LibraryStore {
    /// The servers that can be asked right now. Errors they give come back to the store, which
    /// checks whether a sign-in has expired.
    fn pool(&self) -> (PoolView, u64) {
        let (members, primary_offline, generation) = {
            let st = self.lock();
            let online = |m: &&Member| m.health == Health::Online;
            (
                st.members
                    .iter()
                    .filter(online)
                    .map(|m| (m.tag.clone(), m.session.clone()))
                    .collect(),
                !st.members.iter().filter(online).any(|m| m.is_primary),
                st.generation,
            )
        };
        let pool = PoolView::new(members, primary_offline).with_error_sink(self.sink(generation));
        (pool, generation)
    }

    /// Like [`Self::pool`], unless another profile is signed in by now.
    fn pool_at(&self, generation: u64) -> anyhow::Result<PoolView> {
        let (pool, current) = self.pool();
        anyhow::ensure!(generation == current, another_profile());
        Ok(pool)
    }
}

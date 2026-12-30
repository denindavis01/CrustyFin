//! `crustyfin-core` as the Android app calls it. Kotlin holds one [`CrustyCore`]; this crate only
//! turns the core's types into what the screens need and keeps its work off the calling thread.

#[cfg(target_os = "android")]
mod android;
mod downloads;
mod language;
mod play;
mod records;
mod remote;
mod theme;
mod update;

use std::future::Future;
use std::sync::{Arc, Mutex};

use anyhow::Context as _;
use crustyfin_core::cache::{CacheManager, profile_scoped_key};
use crustyfin_core::downloads::Downloads;
use crustyfin_core::host_policy::HostPolicy;
use crustyfin_core::i18n::{self, tr, trf};
use crustyfin_core::jellyfin::{
    HttpStatusError, JellyfinService, is_unauthorized, user_facing_error,
};
use crustyfin_core::library::{
    LibraryRow, collect_sorted_genres_uncached, filter_and_sort_catalog_uncached, recent_shown,
};
use crustyfin_core::models::{
    HOME_CARD_PCT_DEFAULT, HOME_CARD_PCT_MAX, HomeSectionConfig, HomeSectionKind, JellyfinSession,
    LibraryView, MediaItem, built_in_theme_presets,
};
use crustyfin_core::normalizer::{build_user_avatar_url, set_client_device_id, strip_url_api_key};
use crustyfin_core::secrets::SecretStore;
use crustyfin_core::store::{self, LibraryStore, StoreEvent};
use crustyfin_core::tokio_rt::runtime;
use crustyfin_core::{ClientIdentity, CorePlatform};
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use url::Url;

pub use downloads::*;
pub use language::*;
pub use play::*;
pub use records::*;
pub use remote::*;
pub use theme::*;
pub use update::*;

uniffi::setup_scaffolding!();

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ErrorKind {
    /// No answer from the server.
    Network,
    /// The server refused the sign-in.
    Auth,
    NotFound,
    /// The server answered with another error.
    Server,
    Unexpected,
}

/// `detail` is written for the person using the app. (UniFFI's Kotlin errors already have a
/// `message`.)
#[derive(Debug, Clone, uniffi::Error)]
pub enum CoreError {
    Failed { kind: ErrorKind, detail: String },
}

impl std::fmt::Display for CoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self::Failed { detail, .. } = self;
        f.write_str(detail)
    }
}

impl std::error::Error for CoreError {}

impl From<anyhow::Error> for CoreError {
    fn from(err: anyhow::Error) -> Self {
        let status = err
            .chain()
            .find_map(|e| e.downcast_ref::<HttpStatusError>())
            .map(|e| e.status.as_u16());
        let kind = match status {
            _ if is_unauthorized(&err) => ErrorKind::Auth,
            Some(404) => ErrorKind::NotFound,
            Some(_) => ErrorKind::Server,
            None if err.chain().any(|e| e.is::<reqwest::Error>()) => ErrorKind::Network,
            None => ErrorKind::Unexpected,
        };
        Self::Failed {
            kind,
            detail: user_facing_error(&err),
        }
    }
}

type Result<T> = std::result::Result<T, CoreError>;

/// Where the app's own events go. Called from the core's threads.
#[uniffi::export(with_foreign)]
pub trait CoreEvents: Send + Sync {
    fn on_event(&self, event: CoreEvent);
}

/// Encrypts sign-in tokens with a key only this app on this device can use. Neither call may
/// throw: an empty string means it couldn't be done, and the profile then counts as signed out.
#[uniffi::export(with_foreign)]
pub trait TokenKeys: Send + Sync {
    fn protect(&self, plaintext: String) -> String;
    fn unprotect(&self, stored: String) -> String;
}

struct DeviceSecrets(Arc<dyn TokenKeys>);

impl SecretStore for DeviceSecrets {
    fn protect(&self, plaintext: &str) -> String {
        if plaintext.is_empty() {
            return String::new();
        }
        self.0.protect(plaintext.to_owned())
    }

    fn unprotect(&self, stored: &str) -> String {
        if stored.is_empty() {
            return String::new();
        }
        self.0.unprotect(stored.to_owned())
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CoreConfig {
    /// A folder only the app can read.
    pub data_dir: String,
    pub app_version: String,
    /// What the server's device list calls this device.
    pub device_name: String,
    pub is_tv: bool,
    /// The code of the language the device is set to, as "fr".
    pub language: String,
    /// Anything unique to this installation; the first start makes the device id from it.
    pub install_seed: String,
    /// Orders the spotlight. A new one each launch keeps it fresh.
    pub launch_seed: u64,
    /// Test builds may reach only these addresses; `None` allows any.
    pub allowed_hosts: Option<Vec<String>>,
    /// Which APK of a release this app is, as "arm64-v8a".
    pub apk: String,
    /// A folder for a downloaded new version and nothing else. The system may empty it.
    pub update_dir: String,
    /// Where downloaded titles go. Only the app has something there.
    pub downloads_dir: String,
    /// Where test builds look for new versions.
    pub test_releases: Option<String>,
    pub verbose_log: bool,
}

/// Where a request may go, and how it signs in.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Outgoing {
    /// The address without any sign-in token in it.
    pub url: String,
    pub authorization: Option<String>,
}

/// A library list's order, kept between its parts.
struct Listing {
    query: LibraryQuery,
    version: u64,
    order: Vec<u32>,
}

#[derive(uniffi::Object)]
pub struct CrustyCore {
    store: LibraryStore,
    policy: Arc<HostPolicy>,
    listing: Arc<Mutex<Option<Listing>>>,
    releases: Arc<Releases>,
    /// `None` when they can't be kept, as when the database didn't open.
    downloads: Option<Downloads>,
}

/// Stops the work when Kotlin stops waiting for it, as when its screen is closed.
struct AbortOnDrop<T>(JoinHandle<T>);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn crashed(err: tokio::task::JoinError) -> CoreError {
    log::error!("A task failed: {err}");
    CoreError::Failed {
        kind: ErrorKind::Unexpected,
        detail: tr("Something went wrong").into(),
    }
}

/// Run `work` on the core's threads until it is done or Kotlin stops waiting.
async fn run<T: Send + 'static>(
    work: impl Future<Output = anyhow::Result<T>> + Send + 'static,
) -> Result<T> {
    let mut task = AbortOnDrop(runtime().spawn(work));
    Ok((&mut task.0).await.map_err(crashed)??)
}

/// Like [`run`], for changes on a server: once begun they are finished.
async fn finish<T: Send + 'static>(
    work: impl Future<Output = anyhow::Result<T>> + Send + 'static,
) -> Result<T> {
    Ok(runtime().spawn(work).await.map_err(crashed)??)
}

/// Run something that reads the store or the database, which may wait for a lock or the disk.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> Result<T> {
    Ok(runtime().spawn_blocking(work).await.map_err(crashed)??)
}

#[uniffi::export]
impl CrustyCore {
    /// Open the saved data and start loading the signed-in profile's library. It reads the disk:
    /// call it off the main thread, once.
    #[uniffi::constructor]
    pub fn open(
        config: CoreConfig,
        keys: Arc<dyn TokenKeys>,
        events: Arc<dyn CoreEvents>,
    ) -> Result<Arc<Self>> {
        #[cfg(target_os = "android")]
        android::log_to_logcat(config.verbose_log);
        let policy = Arc::new(match &config.allowed_hosts {
            Some(hosts) => HostPolicy::only(
                hosts
                    .iter()
                    .map(|h| Url::parse(h).with_context(|| format!("Bad test address {h}")))
                    .collect::<anyhow::Result<_>>()?,
            ),
            None => HostPolicy::any_host(),
        });
        let releases = Arc::new(Releases::new(
            &config.app_version,
            config.apk,
            config.update_dir.into(),
            config.test_releases.map(|at| (at, policy.clone())),
        ));
        crustyfin_core::init(CorePlatform {
            identity: ClientIdentity {
                client: "CrustyFin".into(),
                device_name: config.device_name,
                device_id_prefix: "crustyfin-android".into(),
                host_label: Some(config.install_seed),
                version: config.app_version,
            },
            // A 32-bit process has little address space to spare.
            sqlite_mmap_bytes: if cfg!(target_pointer_width = "64") {
                64 * 1024 * 1024
            } else {
                0
            },
            host_policy: Some(policy.clone()),
            // A phone is held close, but its screen is small.
            card_pct: if config.is_tv {
                HOME_CARD_PCT_DEFAULT
            } else {
                HOME_CARD_PCT_MAX
            },
        });

        let secrets: Arc<dyn SecretStore> = Arc::new(DeviceSecrets(keys));
        let (cache, unsaved) = match CacheManager::with_secrets(&config.data_dir, secrets.clone()) {
            Ok(cache) => (cache, false),
            Err(err) => {
                log::error!("The database didn't open: {err:#}");
                let dir = &config.data_dir;
                (
                    CacheManager::new_in_memory_with_secrets(dir, secrets)?,
                    true,
                )
            }
        };
        set_client_device_id(&cache.get_or_create_device_id());
        i18n::set_language(language::in_use(&cache, &config.language));
        let cache = Arc::new(cache);
        let downloads = downloads::open(cache.clone(), config.downloads_dir.into(), &events);
        let listener = events.clone();
        let signed_in = Arc::new(Notify::new());
        let changed = signed_in.clone();
        let store = LibraryStore::new(
            Arc::new(JellyfinService::new()),
            cache,
            config.launch_seed,
            move |event| {
                if matches!(event, StoreEvent::AccountChanged | StoreEvent::MemberStatus) {
                    changed.notify_one();
                }
                listener.on_event(event.into());
            },
        );
        if let Some(downloads) = &downloads {
            store.set_downloads(downloads.clone());
            downloads::follow_accounts(downloads.clone(), store.clone(), signed_in);
        }
        store.start();
        if unsaved {
            events.on_event(CoreEvent::Message {
                text: tr("The saved data couldn't be opened, so nothing will be kept this time")
                    .into(),
                is_error: true,
                undo: None,
            });
        }
        Ok(Arc::new(Self {
            store,
            policy,
            listing: Arc::default(),
            releases,
            downloads,
        }))
    }

    /// Whether the app is on screen. Servers aren't checked while it isn't.
    pub fn set_foreground(&self, foreground: bool) {
        self.store.set_foreground(foreground);
    }

    /// Prepare a request for a picture or video. `first` is the address a redirect began at.
    /// `None`: it must not be sent. A signed-in request stays on its own server, and the sign-in
    /// goes in the header, never in the address.
    pub fn outgoing(&self, url: String, first: Option<String>) -> Option<Outgoing> {
        let target = Url::parse(&url).ok()?;
        let authorization = match first {
            None => self.store.auth_header_for(&url),
            Some(first) => match self.store.auth_header_for(&first) {
                Some(_) if !self.policy.allows_hop(&Url::parse(&first).ok()?, &target) => {
                    return None;
                }
                Some(_) => self.store.auth_header_for(&url),
                None => None,
            },
        };
        self.policy.allows(&target).then(|| Outgoing {
            url: strip_url_api_key(&url),
            authorization,
        })
    }
}

/// Accounts and servers.
#[uniffi::export]
impl CrustyCore {
    pub async fn accounts(&self) -> Result<Accounts> {
        let store = self.store.clone();
        blocking(move || {
            let rows = store.servers();
            let profiles = store
                .profiles()
                .iter()
                .filter_map(|p| {
                    let row = rows.iter().find(|r| r.server.matches_url(&p.server_url))?;
                    Some(profile(p, row.server.id.clone()))
                })
                .collect();
            let links = store.unified_library();
            Ok(Accounts {
                active: store.active_session().map(|session| {
                    let server = rows.iter().find(|r| r.is_primary);
                    profile(
                        &session,
                        server.map_or(String::new(), |r| r.server.id.clone()),
                    )
                }),
                expired: store.session_expired(),
                servers: rows.into_iter().map(Into::into).collect(),
                profiles,
                unified: links.enabled,
                sync_watched: links.sync_watched,
                sync_favorites: links.sync_favorites,
                combine_by_kind: links.combine_libraries_by_type,
                best_copy_only: links.best_copy_only,
            })
        })
        .await
    }

    /// Check a server's addresses and save it. Returns its id. `other_address` may be empty.
    pub async fn add_server(
        &self,
        address: String,
        other_address: String,
        name: String,
    ) -> Result<String> {
        let store = self.store.clone();
        run(async move { Ok(store.add_server(&address, &other_address, &name).await?.id) }).await
    }

    pub async fn edit_server(
        &self,
        server_id: String,
        address: String,
        other_address: String,
        name: String,
    ) -> Result<()> {
        let store = self.store.clone();
        run(async move {
            store
                .edit_server(&server_id, &address, &other_address, &name)
                .await
                .map(drop)
        })
        .await
    }

    /// Use only this address of a server, or with `None` the first that answers.
    pub async fn choose_address(&self, server_id: String, address: Option<String>) -> Result<()> {
        let store = self.store.clone();
        blocking(move || store.choose_address(&server_id, address.as_deref())).await
    }

    pub async fn remove_server(&self, server_id: String) -> Result<()> {
        let store = self.store.clone();
        blocking(move || store.remove_server(&server_id)).await
    }

    pub async fn public_users(&self, server_id: String) -> Result<Vec<PublicUser>> {
        let store = self.store.clone();
        run(async move {
            let users = store.public_users(&server_id).await?;
            let url = store
                .servers()
                .into_iter()
                .find(|r| r.server.id == server_id)
                .map(|r| r.server.url)
                .unwrap_or_default();
            Ok(users
                .into_iter()
                .map(|u| PublicUser {
                    image: build_user_avatar_url(&url, &u.id, u.primary_image_tag.as_deref()),
                    has_password: u.has_password.unwrap_or(true),
                    id: u.id,
                    name: u.name,
                })
                .collect())
        })
        .await
    }

    /// Sign in with a password. With `link` the profile joins the Unified Library; otherwise it
    /// becomes the signed-in one.
    pub async fn sign_in(
        &self,
        server_id: String,
        username: String,
        password: String,
        link: bool,
    ) -> Result<()> {
        let store = self.store.clone();
        run(async move { store.sign_in(&server_id, &username, &password, link).await }).await
    }

    /// Get a Quick Connect code to show.
    pub async fn quick_connect(&self, server_id: String) -> Result<Arc<QuickConnect>> {
        let store = self.store.clone();
        run(async move {
            let request = store.quick_connect_start(&server_id).await?;
            Ok(Arc::new(QuickConnect { store, request }))
        })
        .await
    }

    pub async fn switch_profile(&self, server_id: String, user_id: String) -> Result<()> {
        let store = self.store.clone();
        blocking(move || store.switch_profile(&server_id, &user_id)).await
    }

    pub async fn forget_profile(&self, server_id: String, user_id: String) -> Result<()> {
        let store = self.store.clone();
        blocking(move || store.forget_profile(&server_id, &user_id)).await
    }

    pub async fn sign_out(&self) -> Result<()> {
        let store = self.store.clone();
        blocking(move || store.sign_out()).await
    }

    pub async fn set_unified_library(&self, enabled: bool) -> Result<()> {
        let store = self.store.clone();
        blocking(move || store.set_unified_library(enabled)).await
    }

    /// Choose the profile that adds `server_id` to the Unified Library; `None` takes it out.
    pub async fn link_profile(&self, server_id: String, user_id: Option<String>) -> Result<()> {
        let store = self.store.clone();
        blocking(move || store.link_profile(&server_id, user_id.as_deref())).await
    }

    pub async fn set_sync(&self, watched: bool, favorites: bool) -> Result<()> {
        let store = self.store.clone();
        blocking(move || store.set_sync(watched, favorites)).await
    }

    /// Put all libraries of a kind together, and offer only the best copy of each title.
    pub async fn set_combining(&self, by_kind: bool, best_only: bool) -> Result<()> {
        let store = self.store.clone();
        blocking(move || store.set_combining(by_kind, best_only)).await
    }
}

/// A Quick Connect sign-in waiting to be approved on another device.
#[derive(uniffi::Object)]
pub struct QuickConnect {
    store: LibraryStore,
    request: store::QuickConnect,
}

#[uniffi::export]
impl QuickConnect {
    pub fn code(&self) -> String {
        self.request.code.clone()
    }

    /// Wait until the code is approved, then sign in. Stop waiting to give up.
    pub async fn finish(&self, link: bool) -> Result<()> {
        let (store, request) = (self.store.clone(), self.request.clone());
        run(async move { store.quick_connect_finish(&request, link).await }).await
    }
}

/// Browsing.
#[uniffi::export]
impl CrustyCore {
    /// Ask every server again.
    pub fn refresh(&self) {
        self.store.refresh();
    }

    pub async fn libraries(&self) -> Result<Vec<MediaLibrary>> {
        let store = self.store.clone();
        blocking(move || Ok(store.views().iter().map(Into::into).collect())).await
    }

    pub async fn home(&self) -> Result<Home> {
        let store = self.store.clone();
        blocking(move || {
            let settings = home_settings(&store);
            let prefs = store.home_prefs();
            let shows_servers = store.shows_servers();
            let loading = store.home_loading();
            let next_launch = store.next_launch_title();
            let views = store.views();
            Ok(store.with_library(|lib| {
                let mut home = Home {
                    spotlight: Vec::new(),
                    rows: Vec::new(),
                    loading,
                    next_launch: None,
                };
                for section in settings.sections.into_iter().filter(|s| s.enabled) {
                    let recent = |list| recent_shown(list, prefs.hide_watched_recent);
                    let list: Vec<&MediaItem> = match section.section {
                        HomeSection::Spotlight => {
                            let spotlight = |m: &MediaItem| Spotlight {
                                card: card(m, shows_servers),
                                facts: facts(m),
                            };
                            home.spotlight = lib.hero.iter().map(spotlight).collect();
                            home.next_launch = next_launch.as_ref().map(spotlight);
                            continue;
                        }
                        HomeSection::Libraries => {
                            let libraries = prefs.home_libraries(&views);
                            if !libraries.is_empty() {
                                home.rows.push(CardRow {
                                    section: section.section,
                                    title: section.title,
                                    cards: Vec::new(),
                                    library_id: None,
                                    libraries: libraries.iter().map(Into::into).collect(),
                                });
                            }
                            continue;
                        }
                        HomeSection::ContinueWatching => lib.continue_watching.iter().collect(),
                        HomeSection::RecentMovies => recent(&lib.recent_movies),
                        HomeSection::RecentShows => recent(&lib.recent_shows),
                        HomeSection::Recent => recent(&lib.recent),
                        HomeSection::RecentLibraries => {
                            let rows = lib.recent_libraries.iter();
                            for row in rows.filter(|r| prefs.shows_recent_library(&r.view)) {
                                let list = recent(&row.items);
                                if !list.is_empty() {
                                    home.rows.push(CardRow {
                                        section: section.section,
                                        title: trf("Recently Added in {}", &[&row.view.name]),
                                        cards: cards(list, shows_servers),
                                        library_id: Some(row.view.id.clone()),
                                        libraries: Vec::new(),
                                    });
                                }
                            }
                            continue;
                        }
                        HomeSection::NextUp => lib.next_up.iter().collect(),
                    };
                    if !list.is_empty() {
                        home.rows.push(CardRow {
                            section: section.section,
                            title: section.title,
                            cards: cards(list, shows_servers),
                            library_id: None,
                            libraries: Vec::new(),
                        });
                    }
                }
                home
            }))
        })
        .await
    }

    /// Fetch a library that isn't loaded with the others. [`Self::library`] says what's there.
    pub async fn load_library(&self, library_id: String) -> Result<()> {
        let store = self.store.clone();
        run(async move { store.load_tab(&library_id).await }).await
    }

    /// Part of a library's titles, or `None` when it is gone.
    pub async fn library(
        &self,
        query: LibraryQuery,
        offset: u32,
        limit: u32,
    ) -> Result<Option<LibraryPart>> {
        let (store, listing) = (self.store.clone(), self.listing.clone());
        blocking(move || Ok(library_part(&store, &listing, query, offset, limit))).await
    }

    pub async fn search(&self, query: String, limit: u32) -> Result<SearchResults> {
        let store = self.store.clone();
        blocking(move || {
            let shows_servers = store.shows_servers();
            let (found, loading) = store.search(&query, limit as usize);
            Ok(SearchResults {
                cards: cards(&found, shows_servers),
                loading,
            })
        })
        .await
    }

    /// A title's page as far as it is known without asking a server.
    pub async fn known_details(&self, item: ItemKey) -> Result<Option<Details>> {
        let store = self.store.clone();
        blocking(move || {
            let (generation, shows_servers) = (store.generation(), store.shows_servers());
            let page = store.known_details(&item.into());
            Ok(page.map(|p| details(&p, generation, shows_servers)))
        })
        .await
    }

    /// Load a title's page, with the episodes of `season` for a show. First ask without `merged`,
    /// for the opened copy alone; when it has `more_copies`, again with it.
    pub async fn details(
        &self,
        item: ItemKey,
        season: Option<String>,
        merged: bool,
    ) -> Result<Details> {
        let store = self.store.clone();
        run(async move {
            let generation = store.generation();
            let page = store.details(&item.into(), season, merged).await?;
            Ok(details(&page, generation, store.shows_servers()))
        })
        .await
    }

    /// Load the pages of `items`, which may be opened next. It goes on while Kotlin waits.
    pub async fn load_ahead(&self, items: Vec<ItemKey>) -> Result<()> {
        let store = self.store.clone();
        run(async move {
            let items: Vec<_> = items.into_iter().map(Into::into).collect();
            store.load_ahead(&items).await;
            Ok(())
        })
        .await
    }

    /// The same for the other seasons of a show whose page is open.
    pub async fn load_seasons_ahead(&self, item: ItemKey) -> Result<()> {
        let store = self.store.clone();
        run(async move {
            store.load_seasons_ahead(&item.into()).await;
            Ok(())
        })
        .await
    }

    /// What was loaded ahead is there at once.
    pub async fn select_season(&self, item: ItemKey, season: String) -> Result<Details> {
        let store = self.store.clone();
        run(async move {
            let generation = store.generation();
            let page = store.select_season(&item.into(), &season).await?;
            Ok(details(&page, generation, store.shows_servers()))
        })
        .await
    }

    /// A person's page if it was opened lately, with the marks made since.
    pub async fn known_person(&self, person: PersonKey) -> Result<Option<PersonPage>> {
        let store = self.store.clone();
        blocking(move || {
            let page = store.known_person(&person.into());
            Ok(page.map(|p| person_page(&p, store.shows_servers())))
        })
        .await
    }

    /// Load who someone is and what they worked on.
    pub async fn person(&self, person: PersonKey) -> Result<PersonPage> {
        let store = self.store.clone();
        run(async move {
            let page = store.person(&person.into()).await?;
            Ok(person_page(&page, store.shows_servers()))
        })
        .await
    }

    /// Mark a title. How it went arrives as a message.
    pub async fn set_watched(&self, item: ItemKey, watched: bool) -> Result<()> {
        let store = self.store.clone();
        finish(async move {
            store.set_watched(&item.into(), watched).await;
            Ok(())
        })
        .await
    }

    pub async fn set_favorite(&self, item: ItemKey, favorite: bool) -> Result<()> {
        let store = self.store.clone();
        finish(async move {
            store.set_favorite(&item.into(), favorite).await;
            Ok(())
        })
        .await
    }

    /// Take a title off Continue Watching or Next Up. The message that follows offers Undo.
    pub async fn remove_from_row(&self, item: ItemKey, section: HomeSection) -> Result<()> {
        let store = self.store.clone();
        finish(async move {
            let row = section
                .removable()
                .context(tr("Titles can't be taken off this row"))?;
            store.remove_from_row(&item.into(), row).await
        })
        .await
    }

    pub async fn undo(&self, id: u64) -> Result<()> {
        let store = self.store.clone();
        finish(async move {
            store.undo(id).await;
            Ok(())
        })
        .await
    }
}

/// Settings.
#[uniffi::export]
impl CrustyCore {
    pub async fn theme(&self, system_is_light: bool) -> Result<Theme> {
        let cache = self.store.cache().clone();
        blocking(move || {
            let prefs = cache.get_theme_preferences();
            let presets = built_in_theme_presets().iter().map(|p| ThemeChoice {
                id: p.id.into(),
                name: p.name.into(),
                light: opaque(p.swatch_light_rgb),
                dark: opaque(p.swatch_dark_rgb),
            });
            Ok(Theme {
                scheme: prefs.color_scheme.into(),
                id: prefs.theme_id.clone(),
                choices: presets.collect(),
                colors: colors(&prefs, system_is_light),
            })
        })
        .await
    }

    pub async fn set_theme(&self, scheme: ColorScheme, theme_id: String) -> Result<()> {
        let cache = self.store.cache().clone();
        blocking(move || {
            let mut prefs = cache.get_theme_preferences();
            prefs.color_scheme = scheme.into();
            prefs.theme_id = theme_id;
            cache.set_theme_preferences(&prefs.normalized())
        })
        .await
    }

    pub async fn home_settings(&self) -> Result<HomeSettings> {
        let store = self.store.clone();
        blocking(move || Ok(home_settings(&store))).await
    }

    /// Save which parts Home has, their order, and how big its cards and the spotlight are.
    /// Libraries that `settings` leaves out stay as they are. Nothing is saved once another
    /// profile is signed in.
    pub async fn set_home_settings(&self, settings: HomeSettings) -> Result<()> {
        let store = self.store.clone();
        blocking(move || save_home_settings(&store, settings)).await
    }
}

fn save_home_settings(store: &LibraryStore, settings: HomeSettings) -> anyhow::Result<()> {
    let session = store.active_session();
    let Some(session) = session.filter(|s| whose(s) == settings.profile) else {
        return Ok(());
    };
    let mut prefs = store.home_prefs_of(&session);
    let percent = |p: u32| p.min(u8::MAX.into()) as u8;
    prefs.home_card_size_pct = percent(settings.card_percent);
    prefs.home_hero_height_pct = percent(settings.spotlight_percent);
    prefs.hide_watched_recent = settings.hide_watched_recent;
    for view in store.views() {
        let mut choices = settings.libraries.iter();
        if let Some(choice) = choices.find(|c| c.id == view.id) {
            prefs.set_home_library(&view, choice.shown);
        }
    }
    store.with_library(|lib| {
        for choice in &settings.recent_libraries {
            let mut rows = lib.recent_libraries.iter();
            if let Some(row) = rows.find(|r| r.view.id == choice.id) {
                prefs.set_recent_library(&row.view, choice.shown);
            }
        }
    });
    prefs.sections = settings
        .sections
        .into_iter()
        .map(|s| HomeSectionConfig {
            kind: s.section.into(),
            enabled: s.enabled,
        })
        .collect();
    store.set_home_prefs_of(&session, &prefs.normalized())
}

fn whose(session: &JellyfinSession) -> String {
    profile_scoped_key(&session.server_url, &session.user_id)
}

fn home_settings(store: &LibraryStore) -> HomeSettings {
    let session = store.active_session();
    let prefs = session.as_ref().map(|s| store.home_prefs_of(s));
    let prefs = prefs.unwrap_or_default();
    let section = |HomeSectionConfig { kind, enabled }| {
        let section = HomeSection::from(kind);
        HomeSectionChoice {
            section,
            title: match kind {
                HomeSectionKind::RecentlyAddedAll => kind.label(),
                _ => section.title(),
            }
            .into(),
            enabled,
        }
    };
    let recent_libraries = store.with_library(|lib| {
        let choice = |row: &LibraryRow| LibraryChoice {
            id: row.view.id.clone(),
            name: row.view.name.clone(),
            shown: prefs.shows_recent_library(&row.view),
        };
        lib.recent_libraries.iter().map(choice).collect()
    });
    let choice = |view: LibraryView| LibraryChoice {
        shown: prefs.shows_home_library(&view),
        id: view.id,
        name: view.name,
    };
    let libraries = prefs.in_tab_order(&store.views());
    let libraries = libraries.into_iter().map(choice).collect();
    HomeSettings {
        profile: session.as_ref().map(whose).unwrap_or_default(),
        libraries,
        hide_watched_recent: prefs.hide_watched_recent,
        recent_libraries,
        sections: prefs.sections.into_iter().map(section).collect(),
        card_percent: prefs.home_card_size_pct.into(),
        spotlight_percent: prefs.home_hero_height_pct.into(),
    }
}

fn library_part(
    store: &LibraryStore,
    listing: &Mutex<Option<Listing>>,
    query: LibraryQuery,
    offset: u32,
    limit: u32,
) -> Option<LibraryPart> {
    let shows_servers = store.shows_servers();
    store.with_tab(&query.library_id, |tab| {
        let mut listing = listing.lock().unwrap_or_else(|e| e.into_inner());
        // Its order can be used again while the list it was made from is the same.
        let keep = offset > 0
            && listing
                .as_ref()
                .is_some_and(|l| l.query == query && l.version == tab.version);
        if !keep {
            let first = tab.items.as_ptr() as usize;
            let order = filter_and_sort_catalog_uncached(
                tab.items,
                query.filter.into(),
                query.sort.into(),
                query.genre.as_deref(),
                "",
            )
            .into_iter()
            .map(|m| ((m as *const _ as usize - first) / size_of_val(m)) as u32)
            .collect();
            *listing = Some(Listing {
                query: query.clone(),
                version: tab.version,
                order,
            });
        }
        let order = &listing.as_ref().expect("made above").order;
        LibraryPart {
            name: tab.view.name.clone(),
            cards: order
                .iter()
                .skip(offset as usize)
                .take(limit as usize)
                .filter_map(|i| tab.items.get(*i as usize))
                .map(|m| card(m, shows_servers))
                .collect(),
            total: order.len() as u32,
            genres: if offset == 0 {
                collect_sorted_genres_uncached(tab.items)
            } else {
                Vec::new()
            },
            version: tab.version,
            loading: tab.loading,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_settings_are_only_saved_for_the_profile_they_are_from() {
        let secrets = Arc::new(crustyfin_core::secrets::PlainStore);
        let cache = CacheManager::new_in_memory_with_secrets(std::env::temp_dir(), secrets);
        let cache = Arc::new(cache.unwrap());
        let signed_in = |user: &str| {
            let session = serde_json::json!({
                "serverUrl": "http://nas", "userId": user, "username": user, "token": "t",
            });
            let session = serde_json::from_value(session).unwrap();
            cache.set_active_session(Some(&session)).unwrap();
            LibraryStore::new(Arc::new(JellyfinService::new()), cache.clone(), 7, |_| {})
        };
        let save = |store: &LibraryStore, card_percent| {
            let settings = HomeSettings {
                card_percent,
                ..home_settings(store)
            };
            save_home_settings(store, settings.clone()).unwrap();
            settings
        };
        let ana = save(&signed_in("ana"), 70);
        let store = signed_in("ben");
        save(&store, 90);
        save_home_settings(&store, ana).unwrap();
        assert_eq!(home_settings(&store).card_percent, 90);
        assert_eq!(home_settings(&signed_in("ana")).card_percent, 70);
    }
}

//! Downloaded titles on the desktop: which copy plays, and what is shown of one while its server
//! is out of reach.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crustyfin_core::downloads::{Account, Download, Downloads, LocalFiles, Next};
use gpui::Context;

use super::CrustyFinState;
use crate::backend::cache::{CacheManager, default_cache_dir};
use crate::backend::federation;
use crate::backend::models::{JellyfinSession, MediaItem, SeasonItem, SourceKey};
use crate::i18n::{tr, trf};

/// Downloads are being built. Until they are complete, only who sets this sees them.
const SWITCH: &str = "CRUSTYFIN_DOWNLOADS";

/// What plays, on which sign-in if its server is there, and from which files if from the disk.
pub(super) type PlaysFrom = (MediaItem, Option<JellyfinSession>, Option<Arc<LocalFiles>>);

pub(super) fn open(cache: &Arc<CacheManager>) -> Option<Downloads> {
    if std::env::var_os(SWITCH).is_none_or(|v| v != "1") {
        return None;
    }
    let free = Arc::new(|path: &Path| crate::platform::free_space(path));
    let root = default_root();
    Downloads::open(cache.clone(), root, free)
        .inspect_err(|err| log::error!("Downloads don't work: {err:#}"))
        .ok()
}

pub fn default_root() -> PathBuf {
    default_cache_dir().join("downloads")
}

/// The address the app's pictures are loaded from, for one on this computer.
pub(super) fn picture(file: &Path) -> String {
    crate::http::saved_picture(file)
}

impl CrustyFinState {
    /// Whose downloads count now. A sign-in the server rejected isn't a sign-out.
    pub(super) fn download_accounts(&self) -> Vec<Account> {
        let account = |server_id: &str, user_id: &str| Account {
            server_id: server_id.to_owned(),
            user_id: user_id.to_owned(),
        };
        if !self.federated_sessions.is_empty() {
            let members = self.federated_sessions.iter();
            return members
                .map(|m| account(&m.tag.server_id, &m.session.user_id))
                .collect();
        }
        let Some(session) = &self.active_session else {
            return Vec::new();
        };
        let mut servers = self.saved_servers.iter();
        let server = servers.find(|s| s.matches_url(&session.server_url));
        server
            .map(|s| account(&s.id, &session.user_id))
            .into_iter()
            .collect()
    }

    pub(super) fn sync_downloads(&mut self) {
        self.drop_foreign_rows();
        if let Some(downloads) = &self.downloads {
            downloads.set_accounts(self.download_accounts());
        }
    }

    /// The app ends. What was fetched so far is written down, so little of it is fetched twice.
    pub fn close_downloads(&self) {
        if let Some(downloads) = self.downloads.clone() {
            let close = async move {
                tokio::time::timeout(Duration::from_millis(1500), downloads.close()).await
            };
            if crate::tokio_rt::runtime().block_on(close).is_err() {
                log::warn!("A download was still being written when the app closed");
            }
        }
    }

    /// A server answered: its downloads go on, and their titles are as it says.
    pub(super) fn look_at_downloads(&self, server: &str) {
        let (Some(downloads), Some(session)) =
            (self.downloads.clone(), self.session_for_origin(Some(server)))
        else {
            return;
        };
        downloads.try_again_now();
        let account = Account {
            server_id: server.to_owned(),
            user_id: session.user_id.clone(),
        };
        crate::tokio_rt::runtime().spawn(async move {
            if let Err(err) = downloads.look_again(&session, &account).await {
                log::warn!("Couldn't ask where downloaded titles are: {err:#}");
            }
        });
    }

    /// The finished download that plays for `item`: of the version `source` names, or of any
    /// when none is named.
    pub fn downloaded(&self, item: &MediaItem, source: Option<&SourceKey>) -> Option<Download> {
        let downloads = self.downloads.as_ref()?;
        let accounts = self.download_accounts();
        let account_of = |server: Option<&str>| match server.filter(|s| !s.is_empty()) {
            Some(id) => accounts.iter().find(|a| a.server_id == id),
            None => accounts.first(),
        };
        if let Some(key) = source {
            let server = key.server_id.as_deref().or(item.origin_server_id.as_deref());
            return downloads.playable(account_of(server)?, &key.source_id);
        }
        let mut found = Vec::new();
        for origin in federation::item_origins(item) {
            let account = account_of(Some(&origin.server_id));
            let account = account.filter(|a| origin.user_id.as_ref().is_none_or(|u| *u == a.user_id));
            if let Some(account) = account {
                found.extend(downloads.versions(account, &origin.item_id));
            }
        }
        let order = |d: &Download| {
            let mut sources = item.media_sources.iter().flatten();
            sources.position(|s| s.id == d.source_id).unwrap_or(usize::MAX)
        };
        found.into_iter().min_by_key(order)
    }

    /// The server of `account` can be asked now.
    fn is_reachable(&self, account: &Account) -> bool {
        let pool = self.pool_view();
        pool.get(Some(&account.server_id))
            .is_some_and(|(_, s)| s.user_id == account.user_id)
    }

    /// A download as a title. `shown` is how the app has it, which counts for as long as the
    /// server knows everything that was done with it.
    pub fn downloaded_item(&self, download: &Download, shown: Option<&MediaItem>) -> MediaItem {
        let account = &download.account;
        let server = self.saved_servers.iter().find(|s| s.id == account.server_id);
        let name = server.map(|s| self.server_display_label(s)).unwrap_or_default();
        let mut item = download.item(&name, picture);
        let (server, id) = (&account.server_id, &download.item_id);
        let shown = shown.filter(|s| {
            federation::item_origins(s).iter().any(|o| {
                o.item_id == *id && (o.server_id == *server || o.server_id.is_empty())
            })
        });
        if let Some(shown) = shown
            && self.is_reachable(account)
            && !self.progress.knows_more(server, &account.user_id, id)
        {
            item.set_copy_state(shown.state_for(Some(server), id));
        }
        item
    }

    /// Where `item` plays from: its download when there is one, else its server.
    pub(super) fn plays_from(
        &self,
        item: &MediaItem,
        source: Option<&SourceKey>,
    ) -> Option<PlaysFrom> {
        if let Some(download) = self.downloaded(item, source) {
            let session = self.is_reachable(&download.account);
            let session = session.then(|| self.session_for_origin(Some(&download.account.server_id)));
            let item = self.downloaded_item(&download, Some(item));
            return Some((item, session.flatten(), Some(download.local_files().into())));
        }
        let (item, session) = self.playback_target(item, source)?;
        Some((item, Some(session), None))
    }

    /// The downloaded episode to go on with in `show`, for when its servers can't say.
    pub(super) fn downloaded_episode_of(&self, show: &MediaItem) -> Option<MediaItem> {
        let downloads = self.downloads.as_ref()?;
        let accounts = self.download_accounts();
        let mut shows = federation::item_origins(show).into_iter();
        let download = shows.find_map(|o| {
            let account = accounts.iter().find(|a| a.server_id == o.server_id)?;
            downloads.next_in_show(account, &o.item_id)
        })?;
        Some(self.downloaded_item(&download, None))
    }

    /// The downloaded episode after the one with these files, while its server is out of reach.
    /// `None`: the server can be asked.
    pub fn next_download(&self, playing: &LocalFiles) -> Option<Next> {
        let downloads = self.downloads.as_ref()?;
        let current = downloads.get(&playing.download_id)?;
        (!self.is_reachable(&current.account)).then(|| downloads.next_episode(&current))
    }

    /// A show's downloaded seasons and episodes, with the episodes of `season` (its key), else of
    /// the first one.
    pub(super) fn downloaded_seasons(
        &self,
        show: &MediaItem,
        season: Option<&str>,
    ) -> Option<(Vec<SeasonItem>, String, Vec<MediaItem>)> {
        let downloads = self.downloads.as_ref()?;
        let accounts = self.download_accounts();
        let mut episodes: Vec<MediaItem> = Vec::new();
        for origin in federation::item_origins(show) {
            let Some(account) = accounts.iter().find(|a| a.server_id == origin.server_id) else {
                continue;
            };
            for download in downloads.episodes(account, &origin.item_id) {
                let item = self.downloaded_item(&download, None);
                let is_same = |e: &MediaItem| e.has_origin(item.origin_server_id.as_deref(), &item.id);
                if !episodes.iter().any(is_same) {
                    episodes.push(item);
                }
            }
        }
        let mut seasons: Vec<SeasonItem> = Vec::new();
        for episode in &episodes {
            let season = season_of(episode);
            match seasons.iter_mut().find(|s| s.key() == season.key()) {
                Some(known) => {
                    known.is_played = Some(known.is_played == Some(true) && season.is_played == Some(true));
                    known.episode_count = known.episode_count.map(|n| n + 1);
                }
                None => seasons.push(season),
            }
        }
        let chosen = season.and_then(|key| seasons.iter().find(|s| s.contains_key(key)));
        let chosen = chosen.or(seasons.first())?.key();
        episodes.retain(|e| season_of(e).key() == chosen);
        Some((seasons, chosen, episodes))
    }

    /// The title is downloaded, or an episode of it is.
    pub fn is_on_disk(&self, item: &MediaItem) -> bool {
        self.downloaded(item, None).is_some() || self.downloaded_seasons(item, None).is_some()
    }

    /// Fill the open details page from the disk. `false` when nothing of the title is there.
    pub(super) fn show_downloaded_details(
        &mut self,
        item: &MediaItem,
        season: Option<&str>,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some((seasons, chosen, episodes)) = self.downloaded_seasons(item, season) {
            self.details_seasons = seasons;
            self.selected_season_id = Some(chosen);
            self.details_episode_chunk = Self::default_episode_chunk(&episodes);
            self.details_episodes = episodes;
        } else if let Some(download) = self.downloaded(item, None) {
            let shown = self.downloaded_item(&download, Some(item));
            self.selected_source = shown.media_sources.iter().flatten().next().map(|s| s.key());
            self.selected_media_for_details = Some(shown);
        } else {
            return false;
        }
        self.details_loading = false;
        self.details_fetch_failed = false;
        cx.notify();
        true
    }

    /// Someone marked a title whose server is out of reach. `false` when it isn't a downloaded
    /// one: what isn't here can't be marked without its server.
    pub(super) fn mark_downloaded(
        &mut self,
        server: &str,
        id: &str,
        watched: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let accounts = self.download_accounts();
        let Some(account) = accounts.iter().find(|a| a.server_id == server) else {
            return false;
        };
        let Some(downloads) = self.downloads.as_ref() else {
            return false;
        };
        if downloads.versions(account, id).is_empty() {
            return false;
        }
        let base = downloads.marks(account, id);
        self.progress.mark(server, &account.user_id, id, watched, base);
        self.apply_user_change(server, id, crate::library::UserChange::Watched(watched));
        let text = if watched { tr("Marked as watched") } else { tr("Marked as unwatched") };
        self.show_toast(text, false, cx);
        cx.notify();
        true
    }
}

fn season_of(episode: &MediaItem) -> SeasonItem {
    let number = episode.season_number.unwrap_or(0);
    SeasonItem {
        origin_user_id: episode.origin_user_id.clone(),
        id: episode.season_id.clone().unwrap_or_else(|| format!("season-{number}")),
        name: if number == 0 { tr("Specials").to_owned() } else { trf("Season {}", &[&number]) },
        series_id: episode.series_id.clone().unwrap_or_default(),
        series_name: episode.series_title.clone(),
        season_number: number,
        overview: None,
        poster_url: Some(episode.poster_url.clone()).filter(|p| !p.is_empty()),
        backdrop_url: None,
        is_played: episode.is_played,
        episode_count: Some(1),
        primary_image_tag: None,
        origin_server_id: episode.origin_server_id.clone(),
        merged_origins: Vec::new(),
    }
}

/// What to say when the next episode isn't here.
pub fn missing_episode(season: Option<i32>, episode: Option<i32>) -> String {
    match (season, episode) {
        (Some(season), Some(episode)) => {
            let number = format!("S{season:02}E{episode:02}");
            trf("The next episode, {}, isn't downloaded", &[&number])
        }
        _ => tr("The next episode isn't downloaded").to_owned(),
    }
}

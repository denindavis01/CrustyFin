//! Downloaded titles on the desktop: which copy plays, and what is shown of one while its server
//! is out of reach.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crustyfin_core::downloads::{
    Account, Download, Downloads, LocalFiles, Next, download_to_play, season_of, seasons_of,
    with_downloads,
};
use gpui::Context;

use super::CrustyFinState;
use crate::backend::cache::{CacheManager, default_cache_dir};
use crate::backend::federation;
use crate::backend::inbuilt_player::InbuiltPlaybackRequest;
use crate::library::TrackOverrides;
use crate::backend::models::{JellyfinSession, MediaItem, SeasonItem, SourceKey};
use crate::i18n::tr;

/// What plays, on which sign-in if its server is there, and from which files if from the disk.
pub(super) type PlaysFrom = (MediaItem, Option<JellyfinSession>, Option<Arc<LocalFiles>>);

pub(super) fn open(cache: &Arc<CacheManager>) -> Option<Downloads> {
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
        let found = downloads.copies(&accounts, item);
        let card = self.with_downloads(item.clone(), &found);
        let pool = self.pool_view();
        download_to_play(&card, found, |server| pool.get(Some(server)).is_some())
    }

    /// Like [`Self::downloaded`] without a source, for when no server can be asked.
    pub(super) fn downloaded_anyway(&self, item: &MediaItem) -> Option<Download> {
        let found = self.downloads.as_ref()?.copies(&self.download_accounts(), item);
        let card = self.with_downloads(item.clone(), &found);
        download_to_play(&card, found, |_| false)
    }

    fn with_downloads(&self, item: MediaItem, found: &[Download]) -> MediaItem {
        let copies = found.iter().map(|d| {
            let Account { server_id, user_id } = &d.account;
            let knows_more = self.progress.knows_more(server_id, user_id, &d.item_id);
            (self.downloaded_item(d, None), knows_more)
        });
        with_downloads(item, copies)
    }

    /// The server of `account` can be asked now.
    pub(super) fn is_reachable(&self, account: &Account) -> bool {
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
        if let Some(at) = self.progress.changed_at(server, &account.user_id, id) {
            item.set_last_played(Some(at));
        } else if let Some(shown) = shown
            && self.is_reachable(account)
        {
            item.set_copy_state(shown.state_for(Some(server), id));
        }
        item
    }

    /// `page` with the copies that are on the disk, whose server may be away while another one
    /// with the title answered.
    pub(super) fn with_downloaded_copy(&self, page: MediaItem) -> MediaItem {
        let Some(downloads) = self.downloads.as_ref() else {
            return page;
        };
        let found = downloads.copies(&self.download_accounts(), &page);
        self.with_downloads(page, &found)
    }

    /// Where `item` plays from: its download when that is what plays, else its server.
    pub(super) fn plays_from(
        &self,
        item: &MediaItem,
        source: Option<&SourceKey>,
    ) -> Option<PlaysFrom> {
        if let Some(download) = self.downloaded(item, source) {
            let session = self.is_reachable(&download.account);
            let session = session.then(|| self.session_for_origin(Some(&download.account.server_id)));
            let item = self.downloaded_item(&download, Some(item));
            return Some((item, session.flatten(), {
                let files = download.local_files();
                let files = self.downloads.iter().fold(files, |files, d| files.held(d));
                Some(files.into())
            }));
        }
        let (item, session) = self.playback_target(item, source)?;
        Some((item, Some(session), None))
    }

    /// Say so when the sound that `req` was to play `item` with is in a file that isn't here.
    pub fn tell_lacking_sound(
        &mut self,
        req: &InbuiltPlaybackRequest,
        item: &MediaItem,
        audio: Option<i32>,
        cx: &mut Context<Self>,
    ) {
        let overrides = TrackOverrides { audio, ..TrackOverrides::default() };
        let lacks = |files: &Arc<LocalFiles>| files.lacks_sound(item, &self.media_prefs, overrides);
        if req.local.as_ref().is_some_and(lacks) {
            let text = tr("The chosen sound track is a separate file that isn't downloaded, so another one plays");
            self.show_toast(text, true, cx);
        }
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
        let seasons = seasons_of(&episodes);
        let chosen = season.and_then(|key| seasons.iter().find(|s| s.contains_key(key)));
        let chosen = chosen.or(seasons.first())?.key();
        episodes.retain(|e| season_of(e).key() == chosen);
        Some((seasons, chosen, episodes))
    }

    /// The title is downloaded, or an episode of it is.
    pub fn is_on_disk(&self, item: &MediaItem) -> bool {
        self.downloaded_anyway(item).is_some() || self.downloaded_seasons(item, None).is_some()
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
        } else if let Some(download) = self.downloaded_anyway(item) {
            let shown = self.downloaded_item(&download, Some(item));
            self.selected_source = shown.media_sources.iter().flatten().next().map(|s| s.key());
            self.source_by_hand = false;
            self.selected_media_for_details = Some(shown);
        } else {
            return false;
        }
        self.details_loading = false;
        self.details_fetch_failed = false;
        cx.notify();
        true
    }

    /// A title was marked, or watched to the end, while its server was out of reach. The other
    /// copies hear of it when theirs answer.
    pub(super) fn mark_copies_later(
        &mut self,
        server: &str,
        id: &str,
        watched: bool,
        cx: &mut Context<Self>,
    ) {
        let accounts = self.download_accounts();
        // A title without a server is from the only one there is.
        let is_only = server.is_empty() && accounts.len() == 1;
        let own = accounts.iter().find(|a| is_only || server == a.server_id);
        let Some(download) = own.zip(self.downloads.as_ref()).and_then(|(account, downloads)| {
            downloads.versions(account, id).into_iter().next()
        }) else {
            return;
        };
        let cross_server = self.federation_settings.sync_watched;
        for (server, id) in self.progress.mark_copies(&download, &accounts, watched, cross_server) {
            self.apply_user_change(&server, &id, crate::library::UserChange::Watched(watched));
            self.follow_shown_copy();
            self.send_waiting_progress(Some(&server), cx);
        }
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
        self.follow_shown_copy();
        self.mark_copies_later(server, id, watched, cx);
        let text = if watched { tr("Marked as watched") } else { tr("Marked as unwatched") };
        self.show_toast(text, false, cx);
        cx.notify();
        true
    }
}

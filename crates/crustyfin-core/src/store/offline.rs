//! Downloaded titles in the store: they play from this device, and their pages open while no
//! server can be asked.

use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Context as _, ensure};
use reqwest::Url;

use super::play::{Now, OnDisk};
use super::{DetailsPage, Health, ItemRef, LibraryStore, PlayRequest, Playback, StoreEvent};
use crate::downloads::{
    Account, Download, Downloads, LocalFiles, Next, download_to_play, missing_episode, seasons_of,
    with_downloads,
};
use crate::federation;
use crate::i18n::tr;
use crate::library::{TrackOverrides, UserChange, linked_profile, playback_selection};
use crate::models::{JellyfinSession, MediaItem, MediaSourceItem, SourceKey};
use crate::normalizer::normalize_jellyfin_item;
use crate::playback::{DeviceCaps, SubtitleDelivery, VideoStream, player_reads, subtitle_mime};
use crate::progress::{Heard, PlayedTitle};
use crate::reporter::{
    PlayMethod, PlaybackReportMeta, PlaybackSessionReporter, ReporterPolicy, new_play_session_id,
};

/// A server that hasn't answered yet may still say which episode of a downloaded show comes next.
const NEXT_WAIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 3 });

/// The address of a file on this device.
pub(super) fn file_address(file: &Path) -> String {
    Url::from_file_path(file).map_or_else(|()| String::new(), Into::into)
}

/// The downloaded file as the player gets it.
pub(super) fn local_stream(
    files: &LocalFiles,
    source: &MediaSourceItem,
    audio: Option<i32>,
    subtitle: Option<i32>,
) -> VideoStream {
    let tracks = source.media_streams.iter();
    let tracks = tracks.filter(|t| t.stream_type.eq_ignore_ascii_case("Subtitle"));
    let subtitles = tracks.filter_map(|t| {
        let way = if t.is_external {
            let (_, file) = files
                .subtitles
                .iter()
                .find(|(index, _)| *index == t.index)?;
            let mime = subtitle_mime(file.extension()?.to_str()?)?;
            let url = file_address(file);
            SubtitleDelivery::External { url, mime }
        } else if player_reads(&t.codec) {
            SubtitleDelivery::Embedded
        } else {
            SubtitleDelivery::BurnedIn
        };
        Some((t.index, way))
    });
    VideoStream {
        url: file_address(&files.video),
        method: PlayMethod::DirectPlay,
        play_session_id: new_play_session_id(),
        audio,
        subtitle,
        subtitles: subtitles.collect(),
    }
}

impl LibraryStore {
    /// Show and play what is in `downloads`. Only the first call counts.
    pub fn set_downloads(&self, downloads: Downloads) {
        let _ = self.0.downloads.set(downloads);
    }

    /// Whose downloads count now: the signed-in profile's, and those of the profiles linked to
    /// it. A sign-in the server rejected isn't a sign-out.
    pub fn download_accounts(&self) -> Vec<Account> {
        let st = self.lock();
        let Some(active) = &st.active else {
            return Vec::new();
        };
        let mut accounts = vec![Account {
            server_id: st.primary_id.clone(),
            user_id: active.user_id.clone(),
        }];
        for link in st.links.members.iter().filter(|_| st.links.enabled) {
            let server = st.servers.iter().find(|s| s.id == link.server_id);
            let profile = server.and_then(|s| linked_profile(&st.profiles, s, &link.user_id));
            if let Some(profile) = profile
                && accounts.iter().all(|a| a.server_id != link.server_id)
            {
                accounts.push(Account {
                    server_id: link.server_id.clone(),
                    user_id: profile.user_id.clone(),
                });
            }
        }
        accounts
    }

    /// The sign-in of `account`, while its server can be asked.
    pub(super) fn session_of(&self, account: &Account) -> Option<JellyfinSession> {
        let st = self.lock();
        let member = st.member(&account.server_id)?;
        let is_there = member.health == Health::Online && member.session.user_id == account.user_id;
        is_there.then(|| member.session.clone())
    }

    fn any_copy_online(&self, item: &MediaItem) -> bool {
        let copies = federation::item_origins(item);
        copies.iter().any(|copy| self.is_online(&copy.server_id))
    }

    /// The title `item` names, or only its name.
    pub(super) fn card_of(&self, item: &ItemRef) -> MediaItem {
        let known = {
            let st = self.lock();
            st.find(item).map(|m| st.full_card(m).clone())
        };
        known.unwrap_or_else(|| self.stub(item))
    }

    /// The finished download that plays for `item`: of the version `source` names. When none is
    /// named, of any, unless the title goes on in a copy on a server that answers.
    pub(super) fn downloaded(
        &self,
        item: &MediaItem,
        source: Option<&SourceKey>,
    ) -> Option<Download> {
        let downloads = self.0.downloads.get()?;
        let accounts = self.download_accounts();
        let account_on = |server: &str| accounts.iter().find(|a| a.server_id == server);
        if let Some(key) = source {
            let usual = item.origin_server_id.as_deref();
            let server = key.server_id.as_deref().or(usual)?;
            return downloads.playable(account_on(server)?, &key.source_id);
        }
        let found = downloads.copies(&accounts, item);
        let card = self.with_downloads(item.clone(), &found);
        download_to_play(&card, found, |server| self.is_online(server))
    }

    /// Like [`Self::downloaded`] without a source, for when no server can be asked.
    pub(super) fn downloaded_anyway(&self, item: &MediaItem) -> Option<Download> {
        let downloads = self.0.downloads.get()?;
        let found = downloads.copies(&self.download_accounts(), item);
        let card = self.with_downloads(item.clone(), &found);
        download_to_play(&card, found, |_| false)
    }

    fn with_downloads(&self, item: MediaItem, found: &[Download]) -> MediaItem {
        let copies = found.iter().map(|d| {
            let Account { server_id, user_id } = &d.account;
            let progress = &self.0.progress;
            (
                self.downloaded_item(d, None),
                progress.knows_more(server_id, user_id, &d.item_id),
            )
        });
        with_downloads(item, copies)
    }

    /// A download as a title. `shown` is how the app has it, which counts for as long as the
    /// server knows everything that was done with it.
    pub fn downloaded_item(&self, download: &Download, shown: Option<&MediaItem>) -> MediaItem {
        let Account { server_id, user_id } = &download.account;
        let name = {
            let st = self.lock();
            let mut servers = st.servers.iter();
            let server = servers.find(|s| s.id == *server_id);
            server.map(|s| crate::library::server_display_label(&st.servers, s))
        };
        let mut item = download.item(&name.unwrap_or_default(), file_address);
        let id = &download.item_id;
        let shown = shown.filter(|s| s.has_origin(Some(server_id), id));
        if let Some(at) = self.0.progress.changed_at(server_id, user_id, id) {
            item.set_last_played(Some(at));
        } else if let Some(shown) = shown
            && self.session_of(&download.account).is_some()
        {
            item.set_copy_state(shown.state_for(Some(server_id), id));
        }
        item
    }

    /// `card` shows as watched, whatever the copy on this device says. That one counts while its
    /// server hasn't heard of it.
    pub(super) fn starts_over(&self, download: &Download, card: &MediaItem) -> bool {
        let Account { server_id, user_id } = &download.account;
        let progress = &self.0.progress;
        card.is_watched()
            && self.session_of(&download.account).is_some()
            && !progress.knows_more(server_id, user_id, &download.item_id)
    }

    /// A show's downloaded episodes, in their order, on whichever server.
    fn downloaded_episodes(&self, show: &MediaItem) -> Vec<MediaItem> {
        let Some(downloads) = self.0.downloads.get() else {
            return Vec::new();
        };
        let accounts = self.download_accounts();
        let mut episodes: Vec<MediaItem> = Vec::new();
        for copy in federation::item_origins(show) {
            let Some(account) = accounts.iter().find(|a| a.server_id == copy.server_id) else {
                continue;
            };
            for download in downloads.episodes(account, &copy.item_id) {
                let item = self.downloaded_item(&download, None);
                // It can be here in two versions.
                if !episodes.iter().any(|e| e.same_card(&item)) {
                    episodes.push(item);
                }
            }
        }
        episodes
    }

    /// The page of a title as far as this device has it.
    pub(super) fn page_from_disk(
        &self,
        item: &ItemRef,
        season: Option<&str>,
    ) -> Option<DetailsPage> {
        self.0.downloads.get()?;
        let card = self.card_of(item);
        let mut page = DetailsPage {
            item: card,
            source: None,
            seasons: Vec::new(),
            season: None,
            episodes: Vec::new(),
            upcoming: Vec::new(),
            titles: Vec::new(),
            titles_failed: false,
            more_copies: false,
            asked: Vec::new(),
            loaded: None,
        };
        if let Some(download) = self.downloaded_anyway(&page.item) {
            page.item = self.downloaded_item(&download, Some(&page.item));
            let mut sources = page.item.media_sources.iter().flatten();
            page.source = sources.next().map(|s| s.key());
            return Some(page);
        }
        let mut episodes = self.downloaded_episodes(&page.item);
        let first = episodes.first()?;
        // Only its ids are known.
        if page.item.media_type.is_none() {
            page.item = show_of(first);
        }
        page.seasons = seasons_of(&episodes);
        let chosen = season.and_then(|key| page.seasons.iter().find(|s| s.contains_key(key)));
        let chosen = chosen.or(page.seasons.first())?.key();
        episodes.retain(|e| crate::downloads::season_of(e).key() == chosen);
        page.season = Some(chosen);
        page.episodes = episodes;
        Some(page)
    }

    /// The page from this device, when no server with the title can be asked.
    pub(super) fn page_without_servers(
        &self,
        item: &ItemRef,
        season: Option<&str>,
    ) -> Option<DetailsPage> {
        self.0.downloads.get()?;
        let is_there = self.any_copy_online(&self.card_of(item));
        (!is_there).then(|| self.page_from_disk(item, season))?
    }

    /// Have `page` begin with the version that plays, which is the one on this device unless the
    /// title goes on elsewhere.
    pub(super) fn with_download_first(&self, mut page: DetailsPage) -> DetailsPage {
        let Some(downloads) = self.0.downloads.get() else {
            return page;
        };
        let found = downloads.copies(&self.download_accounts(), &page.item);
        if found.is_empty() {
            return page;
        }
        page.item = self.with_downloads(page.item, &found);
        let first = download_to_play(&page.item, found, |server| self.is_online(server));
        let usual = page.item.origin_server_id.as_deref();
        let mut sources = page.item.media_sources.iter().flatten();
        let source = match first {
            Some(download) => sources.find(|s| {
                s.id == download.source_id
                    && s.origin_server_id.as_deref().or(usual) == Some(&download.account.server_id)
            }),
            None => page
                .item
                .copy_in_progress()
                .and_then(|copy| sources.find(|s| s.is_of(copy))),
        };
        page.source = source.map(|s| s.key()).or(page.source);
        page
    }

    /// What plays from this device for `request`, without asking a server.
    pub(super) fn download_for(&self, request: &PlayRequest) -> Option<(Download, MediaItem)> {
        self.0.downloads.get()?;
        let card = self.card_of(&request.item);
        let download = self.downloaded(&card, request.source.as_ref())?;
        Some((download, card))
    }

    /// The downloaded episode to go on with in a show, for when its servers can't say.
    pub(super) fn downloaded_episode_of(&self, show: &ItemRef) -> Option<Download> {
        let downloads = self.0.downloads.get()?;
        let accounts = self.download_accounts();
        let copies = federation::item_origins(&self.card_of(show));
        copies.iter().find_map(|copy| {
            let account = accounts.iter().find(|a| a.server_id == copy.server_id)?;
            downloads.next_in_show(account, &copy.item_id)
        })
    }

    /// Give the servers of a downloaded show a moment to answer. Returns whether one did.
    pub(super) async fn answers_soon(&self, item: &ItemRef) -> bool {
        let _ = tokio::time::timeout(NEXT_WAIT, self.copies_settled(item)).await;
        self.any_copy_online(&self.card_of(item))
    }

    /// Get a download ready to play. `card` is the title with all its copies.
    pub(super) fn open_download(
        &self,
        download: Download,
        card: MediaItem,
        generation: u64,
        from_start: bool,
        caps: DeviceCaps,
    ) -> anyhow::Result<Playback> {
        ensure!(generation == self.generation(), super::another_profile());
        let session = self.session_of(&download.account);
        let item = self.downloaded_item(&download, Some(&card));
        let files = download.local_files();
        let source = item.media_sources.iter().flatten().next().cloned();
        let source = source.context(tr("There is no file to play"))?;
        let prefs = self.media_prefs();
        let tracks = TrackOverrides::default();
        let without_audio_file = files.lacks_sound(&item, &prefs, tracks);
        let choice = playback_selection(&item, &source.media_streams, &prefs, tracks);
        let mut stream = local_stream(&files, &source, choice.audio, choice.subtitle);
        let without_subtitle = choice.subtitle.is_some() && !stream.player_shows(choice.subtitle);
        if without_subtitle {
            stream.subtitle = None;
        }
        let start_secs = match item.playback_position_seconds {
            Some(secs) if secs > super::play::MIN_RESUME_SECS && !from_start => secs as f64,
            _ => 0.0,
        };
        let Account { server_id, user_id } = download.account.clone();
        let meta = PlaybackReportMeta {
            play_session_id: stream.play_session_id.clone(),
            play_method: stream.method,
            audio_stream_index: stream.audio,
            subtitle_stream_index: Some(stream.subtitle.unwrap_or(-1)),
            policy: ReporterPolicy::FirstFrame,
            ..PlaybackReportMeta::new(&item.id, Some(source.id.clone()))
        };
        let title = PlayedTitle {
            server_id: server_id.clone(),
            user_id,
            item_id: item.id.clone(),
            source_id: Some(source.id.clone()),
            duration_secs: source.runtime_secs(&item),
            was_played: item.is_played.unwrap_or(false),
        };
        let heard = match &session {
            Some(_) => Heard::Live(stream.play_session_id.clone()),
            None => {
                let downloads = self.0.downloads.get();
                Heard::Nothing(downloads.and_then(|d| d.marks(&download.account, &item.id)))
            }
        };
        // Without an address the reporter only keeps where it is.
        let (url, token) = session
            .as_ref()
            .map(|s| (s.server_url.clone(), s.token.clone()))
            .unwrap_or_default();
        let reporter = PlaybackSessionReporter::spawn_watched(
            self.0.jf.clone(),
            url,
            token,
            meta,
            start_secs,
            crate::tokio_rt::runtime().handle().clone(),
            Some((server_id.clone(), self.sink(generation))),
            Some(self.0.progress.play(title, heard)),
        );
        Ok(Playback {
            store: self.clone(),
            generation,
            card,
            server_id,
            session,
            disk: Some(OnDisk {
                held: Mutex::new(self.0.downloads.get().map(|d| d.hold(&download.id))),
                download,
                files,
            }),
            source,
            caps,
            start_secs,
            reporter,
            now: Mutex::new(Now::of(stream)),
            cues: Mutex::new(self.cues_for(&item)),
            next: Mutex::default(),
            missing: Mutex::default(),
            chapters: Mutex::default(),
            without_subtitle,
            without_audio_file,
            item,
        })
    }

    /// Mark a downloaded title while its server is out of reach. `false` when it isn't one: what
    /// isn't here can't be marked without its server.
    pub(super) fn mark_download(&self, item: &ItemRef, watched: bool) -> bool {
        let Some(downloads) = self.0.downloads.get() else {
            return false;
        };
        let accounts = self.download_accounts();
        let account = accounts.iter().find(|a| a.server_id == item.server_id);
        let Some(account) = account else {
            return false;
        };
        let Some(download) = downloads
            .versions(account, &item.item_id)
            .into_iter()
            .next()
        else {
            return false;
        };
        let (server, id) = (&account.server_id, &item.item_id);
        let base = downloads.marks(account, id);
        let progress = &self.0.progress;
        progress.mark(server, &account.user_id, id, watched, base);
        self.update(|st, events| {
            st.apply(server, id, UserChange::Watched(watched), events);
            events.push(StoreEvent::info(if watched {
                tr("Marked as watched")
            } else {
                tr("Marked as unwatched")
            }));
        });
        self.mark_copies_later(&download, watched);
        true
    }

    /// A server answered: its downloads go on, and their titles are as it says.
    pub(super) fn look_at_downloads(&self, server_id: &str) {
        let Some(downloads) = self.0.downloads.get().cloned() else {
            return;
        };
        let accounts = self.download_accounts();
        let Some(account) = accounts.into_iter().find(|a| a.server_id == server_id) else {
            return;
        };
        let Some(session) = self.session_of(&account) else {
            return;
        };
        downloads.try_again_now();
        crate::tokio_rt::runtime().spawn(async move {
            if let Err(err) = downloads.look_again(&session, &account).await {
                log::warn!("Couldn't ask where downloaded titles are: {err:#}");
            }
        });
    }

    /// What comes after a download among the others, or what to say when the next episode isn't
    /// here.
    pub(super) fn next_download(&self, current: &Download) -> Result<Option<MediaItem>, String> {
        let Some(downloads) = self.0.downloads.get() else {
            return Ok(None);
        };
        match downloads.next_episode(current) {
            Next::Episode(next) => Ok(Some(self.downloaded_item(&next, None))),
            Next::Missing { season, episode } => Err(missing_episode(season, episode)),
            Next::Nothing => Ok(None),
        }
    }
}

/// As much of a show as one of its episodes tells.
fn show_of(episode: &MediaItem) -> MediaItem {
    let title = episode.series_title.clone().unwrap_or_default();
    let raw = serde_json::json!({ "Id": episode.series_id, "Name": title, "Type": "Series" });
    let mut show = normalize_jellyfin_item(&raw, "");
    show.poster_url = episode.poster_url.clone();
    show.backdrop_url = episode.backdrop_url.clone();
    show.logo_url = episode.logo_url.clone();
    show.genres = episode.genres.clone();
    show.origin_server_id = episode.origin_server_id.clone();
    show.origin_server_name = episode.origin_server_name.clone();
    show.origin_user_id = episode.origin_user_id.clone();
    show
}

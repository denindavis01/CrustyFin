//! Playing a title: which file, how it gets here, what its server is told, and what comes next.

use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use anyhow::{Context as _, ensure};

use super::offline::{file_address, local_stream};
use super::{Epoch, ItemRef, LibraryStore, State, TitleAt};
use crate::chapters::{self, Chapter};
use crate::cues::{Cues, Moment, Offer};
use crate::downloads::{Account, Download, Held, LocalFiles, Wanted};
use crate::federation;
use crate::i18n::tr;
use crate::library::{
    PoolView, TrackOverrides, UserChange, audio_file, load_watching, playback_selection,
    send_changes,
};
use crate::models::{
    FederatedItemRef, JellyfinSession, MediaItem, MediaSourceItem, SourceKey, TrickplayInfo,
    matching_source, next_episode_after,
};
use crate::playback::{
    DeviceCaps, NotConverted, StreamRequest, VideoStream, choose_stream, device_profile,
    playback_info_body,
};
use crate::player_prefs::PlayerPreferences;
use crate::progress::{Heard, PlayedTitle, place_to_show};
use crate::quality::{
    KeepOriginal, LimitedStream, PATIENCE, first_from, limit_for, limited_stream,
};
use crate::reporter::{
    PlayMethod, PlaybackReportMeta, PlaybackSessionReporter, Rebind, ReporterPolicy,
    effective_playback_stop_secs,
};

/// About the width a seek preview is shown at.
const PREVIEW_WIDTH: u32 = 320;
/// Resume points before this are the beginning.
pub(super) const MIN_RESUME_SECS: i64 = 5;

/// What was chosen on a title's page.
#[derive(Debug, Clone)]
pub struct PlayRequest {
    pub item: ItemRef,
    pub source: Option<SourceKey>,
    /// The [`LibraryStore::generation`] the page was drawn under.
    pub generation: u64,
    /// Ignore the resume point.
    pub from_start: bool,
}

/// Which tracks to play, by index. No subtitle: they are off.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrackPick {
    pub audio: Option<i32>,
    pub subtitle: Option<i32>,
    /// Have the server draw the subtitles into the picture even if the player could show them.
    pub burn_in: bool,
}

/// How good the video is to be.
#[derive(Debug, Clone, Copy)]
pub(super) struct Quality {
    /// What was picked in the player, where `Some(None)` is the file itself. It holds until the
    /// player closes. Without it, what the settings say.
    pub picked: Option<Option<u32>>,
    pub patience: Duration,
}

impl Default for Quality {
    fn default() -> Self {
        Self {
            picked: None,
            patience: PATIENCE,
        }
    }
}

/// The file a title plays from, and where it begins.
pub(super) struct Choice {
    /// The title with all its copies.
    pub card: MediaItem,
    /// The copy to play, with its server's ids.
    pub item: MediaItem,
    pub server_id: String,
    pub session: JellyfinSession,
    pub source: MediaSourceItem,
    pub start_secs: f64,
}

/// One title being played. It lives until [`Self::stop`].
pub struct Playback {
    pub(super) store: LibraryStore,
    pub(super) generation: u64,
    /// The copy being played, with its server's ids, and the title with all its copies.
    pub(super) item: MediaItem,
    pub(super) card: MediaItem,
    pub(super) server_id: String,
    /// `None` for a download whose server was out of reach when it began.
    pub(super) session: Option<JellyfinSession>,
    pub(super) disk: Option<OnDisk>,
    pub(super) source: MediaSourceItem,
    pub(super) caps: DeviceCaps,
    pub(super) start_secs: f64,
    pub(super) reporter: PlaybackSessionReporter,
    pub(super) now: Mutex<Now>,
    pub(super) cues: Mutex<Cues>,
    pub(super) next: Mutex<Option<MediaItem>>,
    /// What to say at the end when the next episode isn't on this device.
    pub(super) missing: Mutex<Option<String>>,
    pub(super) chapters: Mutex<Vec<Chapter>>,
    pub(super) without_subtitle: bool,
    pub(super) without_audio_file: bool,
}

/// The download being played.
pub(super) struct OnDisk {
    pub download: Download,
    pub files: LocalFiles,
    pub held: Mutex<Option<Held>>,
}

pub(super) struct Now {
    stream: VideoStream,
    /// The most bits per second wanted. `None` again once the server didn't deliver.
    level: Option<u32>,
    /// The limit `stream` was made for.
    limited: Option<u32>,
    picked: Option<Option<u32>>,
    /// Why the original plays after all, until the viewer was told.
    news: Option<&'static str>,
    burn_in: bool,
    /// The file itself didn't play here, so it isn't tried again.
    convert: bool,
}

impl Now {
    /// A file as it is, without a limit.
    pub(super) fn of(stream: VideoStream) -> Self {
        Self {
            stream,
            level: None,
            limited: None,
            picked: None,
            news: None,
            burn_in: false,
            convert: false,
        }
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Said when the version a title shows can't be opened, and another one that is here plays.
pub fn downloaded_one_plays() -> &'static str {
    tr("This version doesn't open, so the downloaded one plays")
}

impl LibraryStore {
    /// Get a title ready to play. A show plays the episode to go on with.
    /// What is downloaded plays from this device, unless another version is asked for.
    pub async fn play(&self, request: &PlayRequest, caps: DeviceCaps) -> anyhow::Result<Playback> {
        let (generation, from_start) = (request.generation, request.from_start);
        if let Some((download, card)) = self.download_for(request) {
            // A version picked by hand goes on where that one was left.
            let from_start =
                from_start || request.source.is_none() && self.starts_over(&download, &card);
            return self.open_download(download, card, generation, from_start, caps);
        }
        let on_disk = || {
            let download = self.downloaded_episode_of(&request.item)?;
            let card = self.downloaded_item(&download, None);
            Some(self.open_download(download, card, generation, from_start, caps.clone()))
        };
        if self.downloaded_episode_of(&request.item).is_some()
            && !self.answers_soon(&request.item).await
            && let Some(playing) = on_disk()
        {
            return playing;
        }
        let choice = match self.choose_when_ready(request).await {
            Ok(choice) => choice,
            Err(err) => return on_disk().unwrap_or(Err(err)),
        };
        // Which episode of a show it is was only known now.
        if request.source.is_none()
            && let Some(download) = self.downloaded(&choice.card, None)
        {
            let from_start = from_start || self.starts_over(&download, &choice.card);
            return self.open_download(download, choice.card, generation, from_start, caps);
        }
        let tracks = TrackOverrides::default();
        let card = choice.card.clone();
        let opened = self.open(choice, generation, tracks, caps.clone(), Quality::default());
        let err = match opened.await {
            Ok(playing) => return Ok(playing),
            Err(err) => err,
        };
        // Its server doesn't answer after all.
        let here = self.downloaded_anyway(&card);
        let Some(download) = here.filter(|_| request.source.is_none()) else {
            return Err(err);
        };
        log::warn!("Playing the download instead: {err:#}");
        let playing = self.open_download(download, card, generation, from_start, caps)?;
        locked(&playing.now).news = Some(downloaded_one_plays());
        Ok(playing)
    }

    /// What to download for a title: the file it would play from. A show gives the episode to go
    /// on with.
    pub async fn wanted(&self, request: &PlayRequest) -> anyhow::Result<Wanted> {
        let choice = self.choose_when_ready(request).await?;
        let copies = federation::item_origins(self.lock().full_card(&choice.item));
        Ok(Wanted {
            account: Account {
                server_id: choice.server_id,
                user_id: choice.session.user_id,
            },
            item: choice.item,
            source: choice.source,
            copies,
        })
    }

    async fn choose_when_ready(&self, request: &PlayRequest) -> anyhow::Result<Choice> {
        // Home shows at launch before the servers have answered.
        self.settled(&request.item.server_id).await;
        if !self.is_online(&request.item.server_id) {
            self.copies_settled(&request.item).await;
        }
        if let Some(server) = request.source.as_ref().and_then(|s| s.server_id.as_deref()) {
            self.settled(server).await;
        }
        let pool = self.pool_at(request.generation)?;
        self.choose(request, &pool).await
    }

    /// Which file to play of a title, among the servers in `pool`. A show becomes the episode to
    /// go on with.
    pub(super) async fn choose(
        &self,
        request: &PlayRequest,
        pool: &PoolView,
    ) -> anyhow::Result<Choice> {
        let (card, usual) = {
            let st = self.lock();
            let card = st
                .find(&request.item)
                .context(tr("Open this title again"))?;
            let card = st.full_card(card);
            let reachable = |server: Option<&str>| pool.get(server).is_some();
            let usual = super::items::source_to_offer(card, &request.item, reachable);
            (card.clone(), usual)
        };
        let is_show = card.is_collection()
            || card
                .media_type
                .as_deref()
                .is_some_and(|t| t.eq_ignore_ascii_case("Series"));
        let card = if is_show {
            pool.next_to_play(&self.0.jf, &card).await?
        } else {
            card
        };
        let source = request.source.as_ref().or(usual.as_ref());
        let source = source.filter(|_| !is_show);
        ensure!(
            request.generation == self.generation(),
            super::another_profile()
        );
        let card = self.with_file(card, pool).await?;
        let mut choice = self.choose_file(card, source, pool)?;
        // A version picked by hand goes on where that one was left.
        if request.from_start || request.source.is_none() && choice.card.is_watched() {
            choice.start_secs = 0.0;
        }
        Ok(choice)
    }

    /// `card` with a file on a server of `pool`. "Best quality only" leaves out the files of the
    /// other copies.
    pub(super) async fn with_file(
        &self,
        card: MediaItem,
        pool: &PoolView,
    ) -> anyhow::Result<MediaItem> {
        let mut files = card.media_sources.iter().flatten();
        let usual = card.origin_server_id.as_deref();
        if files.any(|s| pool.get(s.origin_server_id.as_deref().or(usual)).is_some()) {
            return Ok(card);
        }
        let Some((tag, session, item_id)) = pool.copies(&card).into_iter().next() else {
            return Ok(card);
        };
        let title = TitleAt {
            server_id: tag.server_id.clone(),
            item_id,
            start_secs: 0.0,
            source_id: None,
            audio: None,
            subtitle: None,
        };
        let mut copy = title.fetch(&self.0.jf, &tag, &session).await?.item;
        copy.merged_origins = card.merged_origins;
        // It goes on where the title was left, on whichever server that was.
        let left_at = card.playback_position_seconds;
        copy.update_copy(&tag.server_id, &title.item_id, |copy| {
            copy.progress = left_at
        });
        Ok(copy)
    }

    /// The file to play of a film or an episode, from where it was left.
    pub(super) fn choose_file(
        &self,
        card: MediaItem,
        source: Option<&SourceKey>,
        pool: &PoolView,
    ) -> anyhow::Result<Choice> {
        let copy = super::items::copy_among(pool, &card, source)?;
        let (item, session) = (copy.item, copy.session);
        let source = copy
            .source
            .and_then(|key| {
                item.media_sources
                    .iter()
                    .flatten()
                    .find(|s| s.matches(&key))
            })
            .context(tr("There is no file to play"))?
            .clone();
        let resume = item
            .playback_position_seconds
            .filter(|&s| s > MIN_RESUME_SECS);
        let server_id = match &item.origin_server_id {
            Some(id) => id.clone(),
            None => self.lock().primary_id.clone(),
        };
        Ok(Choice {
            card,
            item,
            server_id,
            session,
            source,
            start_secs: resume.unwrap_or(0) as f64,
        })
    }

    /// Ask the server how the player gets `choice`.
    pub(super) async fn open(
        &self,
        choice: Choice,
        generation: u64,
        tracks: TrackOverrides,
        caps: DeviceCaps,
        quality: Quality,
    ) -> anyhow::Result<Playback> {
        let Choice {
            card,
            item,
            server_id,
            session,
            source,
            start_secs,
        } = choice;
        let prefs = self.media_prefs();
        let choice = playback_selection(&item, &source.media_streams, &prefs, tracks);
        let mut request = StreamRequest {
            media_source_id: source.id.clone(),
            audio: choice.audio,
            subtitle: choice.subtitle,
            start_secs,
            burn_in: false,
            convert: false,
            max_bitrate: None,
        };
        let mut level = quality.picked.unwrap_or(prefs.max_bitrate);
        let mut news = None;
        let mut limited = limit_for(source.bitrate, level);
        let mut within_limit = None;
        if limited.is_some() {
            let request = StreamRequest {
                max_bitrate: limited,
                ..request.clone()
            };
            match self
                .limited(&session, &item.id, &request, &caps, quality.patience)
                .await
            {
                Ok(stream) => within_limit = Some(stream),
                Err(why) => {
                    limited = None;
                    news = why.message();
                    level = level.filter(|_| news.is_none());
                    if why == KeepOriginal::NotAllowed && !first_from(&session.server_url) {
                        news = None;
                    }
                }
            }
            ensure!(generation == self.generation(), super::another_profile());
        }
        let mut stream = match within_limit {
            Some(stream) => Ok(stream.take()),
            None => {
                self.negotiate(generation, &server_id, &session, &item.id, &request, &caps)
                    .await
            }
        };
        // A sound file next to the video only comes joined to it by the server, which may not do
        // that for this account. The sound inside it plays then.
        let refused = |stream: &anyhow::Result<VideoStream>| matches!(stream, Err(err) if err.is::<NotConverted>());
        let without_audio_file =
            audio_file(&source.media_streams, request.audio).is_some() && refused(&stream);
        if without_audio_file {
            let tracks = TrackOverrides {
                without_audio_files: true,
                ..tracks
            };
            let choice = playback_selection(&item, &source.media_streams, &prefs, tracks);
            request.audio = choice.audio;
            request.subtitle = choice.subtitle;
            stream = self
                .negotiate(generation, &server_id, &session, &item.id, &request, &caps)
                .await;
        }
        // Some subtitles only the server can draw. Without them the film may still play.
        let without_subtitle = request.subtitle.is_some() && refused(&stream);
        if without_subtitle {
            request.subtitle = None;
            stream = self
                .negotiate(generation, &server_id, &session, &item.id, &request, &caps)
                .await;
        }
        let stream = stream?;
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
            user_id: session.user_id.clone(),
            item_id: item.id.clone(),
            source_id: Some(source.id.clone()),
            duration_secs: source.runtime_secs(&item),
            was_played: item.is_played.unwrap_or(false),
        };
        let heard = Heard::Live(stream.play_session_id.clone());
        let reporter = PlaybackSessionReporter::spawn_watched(
            self.0.jf.clone(),
            session.server_url.clone(),
            session.token.clone(),
            meta,
            start_secs,
            crate::tokio_rt::runtime().handle().clone(),
            Some((server_id.clone(), self.sink(generation))),
            Some(self.0.progress.play(title, heard)),
        );
        let cues = self.cues_for(&item);
        Ok(Playback {
            store: self.clone(),
            generation,
            card,
            server_id,
            session: Some(session),
            disk: None,
            source,
            caps,
            start_secs,
            reporter,
            now: Mutex::new(Now {
                stream,
                level,
                limited,
                picked: quality.picked,
                news,
                burn_in: false,
                convert: false,
            }),
            cues: Mutex::new(cues),
            next: Mutex::default(),
            missing: Mutex::default(),
            chapters: Mutex::default(),
            without_subtitle,
            without_audio_file,
            item,
        })
    }

    /// What to offer while `item` plays, as the settings say.
    pub(super) fn cues_for(&self, item: &MediaItem) -> Cues {
        let prefs = self.media_prefs();
        let player = PlayerPreferences::load(&self.0.cache);
        let mut cues = Cues::default();
        cues.auto_skip = prefs.auto_skip_intros_for(item.series_id.as_deref());
        cues.auto_play = prefs.auto_play_next;
        cues.auto_skip_credits = player.skip_credits;
        cues.offer = Offer {
            parts: player.skip_offer,
            secs: player.skip_offer_secs.into(),
        };
        cues
    }

    /// Ask for a stream within `request.max_bitrate`.
    async fn limited(
        &self,
        session: &JellyfinSession,
        item_id: &str,
        request: &StreamRequest,
        caps: &DeviceCaps,
        patience: Duration,
    ) -> Result<LimitedStream, KeepOriginal> {
        let profile = device_profile(caps, request.burn_in);
        // The player on Android calls itself what the app does.
        let agent = crate::platform().identity.user_agent();
        limited_stream(
            &self.0.jf, session, item_id, request, profile, &agent, patience,
        )
        .await
    }

    pub(super) async fn negotiate(
        &self,
        generation: u64,
        server_id: &str,
        session: &JellyfinSession,
        item_id: &str,
        request: &StreamRequest,
        caps: &DeviceCaps,
    ) -> anyhow::Result<VideoStream> {
        let (url, token) = (&session.server_url, &session.token);
        let body = playback_info_body(&session.user_id, request, caps);
        let answer = self
            .0
            .jf
            .playback_info(url, item_id, &body, token)
            .await
            .inspect_err(|err| self.sink(generation).report(server_id, err))?;
        ensure!(generation == self.generation(), super::another_profile());
        choose_stream(url, item_id, request, &answer)
    }

    /// Ask one server again for the rows that change with watching. A removal or Undo that isn't
    /// through yet asks itself when it is.
    pub(super) async fn reload_watching(&self, server_id: &str, at: Epoch) {
        let (target, edits) = {
            let st = self.lock();
            (
                st.member(server_id).map(|m| st.target(m)),
                st.settled_edits(),
            )
        };
        let (Some(target), Some(edits)) = (target, edits) else {
            return;
        };
        let (watching, next_up) = load_watching(&self.0.jf, &target).await;
        let errors = [watching.as_ref().err(), next_up.as_ref().err()];
        self.note_errors(server_id, at.generation, errors.into_iter().flatten());
        self.update_at(at, |st, events| {
            if st.row_edits != edits {
                return;
            }
            self.watching_arrived(st, server_id, watching, next_up);
            self.rebuild(st, events);
        });
    }
}

impl State {
    /// The show an episode belongs to, on every server that has it.
    fn series_origins(&self, episode: &MediaItem) -> Option<Vec<FederatedItemRef>> {
        let series_id = episode.series_id.clone().filter(|s| !s.is_empty())?;
        let server = episode.origin_server_id.as_deref();
        let known = self
            .pages
            .iter()
            .rev()
            .map(|p| &p.item)
            .chain(&self.lib.shows)
            .chain(self.tabs.values().flatten())
            .find(|m| m.has_origin(server, &series_id) && !m.merged_origins.is_empty());
        Some(match known {
            Some(show) => show.merged_origins.clone(),
            None => vec![FederatedItemRef {
                user_id: episode.origin_user_id.clone(),
                state: Default::default(),
                server_id: server.unwrap_or(&self.primary_id).to_owned(),
                server_name: episode.origin_server_name.clone().unwrap_or_default(),
                item_id: series_id.clone(),
                series_id: Some(series_id),
                season_id: None,
            }],
        })
    }
}

impl Playback {
    pub fn item(&self) -> &MediaItem {
        &self.item
    }

    /// The file being played, with its tracks.
    pub fn source(&self) -> &MediaSourceItem {
        &self.source
    }

    /// How long the file being played is, in seconds; 0 when the server doesn't say.
    pub fn runtime_secs(&self) -> f64 {
        self.source.runtime_secs(&self.item)
    }

    /// The subtitles the settings ask for were left out, because the server would have to draw
    /// them and doesn't.
    pub fn without_subtitle(&self) -> bool {
        self.without_subtitle
    }

    /// The sound track the settings ask for is a file stored next to the video, which the server
    /// doesn't stream to this account, so the best track inside the video plays.
    pub fn without_audio_file(&self) -> bool {
        self.without_audio_file
    }

    /// It plays from this device now, not from its server.
    pub fn is_local(&self) -> bool {
        let url = &locked(&self.now).stream.url;
        self.disk
            .as_ref()
            .is_some_and(|d| *url == file_address(&d.files.video))
    }

    fn session(&self) -> anyhow::Result<&JellyfinSession> {
        let session = self.session.as_ref();
        session.context(tr("This device can't play this file without the server"))
    }

    /// Where to begin.
    pub fn start_secs(&self) -> f64 {
        self.start_secs
    }

    pub fn stream(&self) -> VideoStream {
        locked(&self.now).stream.clone()
    }

    /// The tracks being played.
    pub fn tracks(&self) -> TrackPick {
        let now = locked(&self.now);
        TrackPick {
            audio: now.stream.audio,
            subtitle: now.stream.subtitle,
            burn_in: now.burn_in,
        }
    }

    /// Change tracks. The player can switch subtitles by itself, and is then told so at once.
    /// Otherwise the server is asked for another stream: play it from the same position when its
    /// address differs from the one playing.
    pub async fn pick(&self, pick: TrackPick, position_secs: f64) -> anyhow::Result<VideoStream> {
        let is_local = self.is_local();
        {
            let mut now = locked(&self.now);
            let by_player =
                |index: Option<i32>, burn_in: bool| !burn_in && now.stream.player_shows(index);
            // The player has all the sound of a file.
            if (is_local || pick.audio == now.stream.audio)
                && by_player(now.stream.subtitle, now.burn_in)
                && by_player(pick.subtitle, pick.burn_in)
            {
                now.stream.audio = pick.audio;
                now.stream.subtitle = pick.subtitle;
                self.reporter
                    .tracks_changed(pick.audio, Some(pick.subtitle.unwrap_or(-1)));
                return Ok(now.stream.clone());
            }
        }
        let (level, convert) = {
            let now = locked(&self.now);
            (now.level, now.convert)
        };
        self.ask_again(pick, level, convert, position_secs).await
    }

    /// The most bits per second the stream may have, if the viewer limited it.
    pub fn limited(&self) -> Option<u32> {
        locked(&self.now).limited
    }

    /// Whether the server converts video for this account, when it said.
    pub fn can_convert(&self) -> Option<bool> {
        let mut members = self.store.members().into_iter();
        members
            .find(|m| m.tag.server_id == self.server_id)?
            .can_convert
    }

    /// Why the original plays although a limit was asked for, or the download instead of another
    /// version. Said once.
    pub fn take_news(&self) -> Option<&'static str> {
        locked(&self.now).news.take()
    }

    /// Go on in another quality, where `None` is the original, also in the episodes after this.
    pub async fn set_quality(
        &self,
        level: Option<u32>,
        position_secs: f64,
    ) -> anyhow::Result<VideoStream> {
        let convert = {
            let mut now = locked(&self.now);
            now.picked = Some(level);
            now.convert
        };
        self.ask_again(self.tracks(), level, convert, position_secs)
            .await
    }

    /// The stream broke off or ended early. If it was one the viewer limited, returns the original
    /// to go on with.
    pub async fn give_up_limit(&self, position_secs: f64) -> anyhow::Result<Option<VideoStream>> {
        let why = tr("The server stopped converting this video, so the original plays");
        self.give_up(Some(why), position_secs).await
    }

    async fn give_up(
        &self,
        why: Option<&'static str>,
        position_secs: f64,
    ) -> anyhow::Result<Option<VideoStream>> {
        let convert = {
            let now = locked(&self.now);
            if now.limited.is_none() {
                return Ok(None);
            }
            now.convert
        };
        let stream = self
            .ask_again(self.tracks(), None, convert, position_secs)
            .await?;
        locked(&self.now).news = why;
        Ok(Some(stream))
    }

    /// The file didn't play here. Returns a stream the server converts, or `None` when that is
    /// what failed.
    pub async fn convert(&self, position_secs: f64) -> anyhow::Result<Option<VideoStream>> {
        if self.limited().is_some() {
            let why = KeepOriginal::Refused.message();
            return self.give_up(why, position_secs).await;
        }
        let (pick, level) = (self.tracks(), locked(&self.now).level);
        if self.stream().method == PlayMethod::Transcode {
            return Ok(None);
        }
        let stream = self.ask_again(pick, level, true, position_secs);
        stream.await.map(Some)
    }

    /// Nothing changes unless there is an answer.
    async fn ask_again(
        &self,
        pick: TrackPick,
        mut level: Option<u32>,
        convert: bool,
        position_secs: f64,
    ) -> anyhow::Result<VideoStream> {
        if let Some(disk) = &self.disk
            && !convert
            && !pick.burn_in
        {
            let stream = local_stream(&disk.files, &self.source, pick.audio, pick.subtitle);
            if stream.player_shows(pick.subtitle) {
                self.reporter.rebind(Rebind::from(&stream));
                *locked(&self.now) = Now::of(stream.clone());
                return Ok(stream);
            }
        }
        let session = self.session()?;
        let limit = limit_for(self.source.bitrate, level);
        let mut news = None;
        let mut request = StreamRequest {
            media_source_id: self.source.id.clone(),
            audio: pick.audio,
            subtitle: pick.subtitle,
            start_secs: position_secs,
            burn_in: pick.burn_in,
            convert,
            max_bitrate: limit,
        };
        let limited = match limit {
            Some(_) => {
                let (store, id) = (&self.store, &self.item.id);
                let asked = store.limited(session, id, &request, &self.caps, PATIENCE);
                asked.await.map(Some)
            }
            None => Ok(None),
        };
        let (stream, limited) = match limited {
            Ok(Some(stream)) => (stream.take(), limit),
            otherwise => {
                if let Err(why) = otherwise
                    && let Some(text) = why.message()
                {
                    (level, news) = (None, Some(text));
                }
                request.max_bitrate = None;
                let stream = self
                    .store
                    .negotiate(
                        self.generation,
                        &self.server_id,
                        session,
                        &self.item.id,
                        &request,
                        &self.caps,
                    )
                    .await?;
                (stream, None)
            }
        };
        // Should playback have stopped meanwhile, the reporter ends the stream.
        self.reporter.rebind(Rebind::from(&stream));
        let mut now = locked(&self.now);
        now.stream = stream.clone();
        now.level = level;
        now.limited = limited;
        now.news = news.or(now.news);
        now.burn_in = pick.burn_in;
        now.convert = convert;
        Ok(stream)
    }

    /// The first picture is on screen.
    pub fn started(&self, position_secs: f64, paused: bool) {
        self.reporter.report_start(position_secs, paused);
    }

    pub fn progress(&self, position_secs: f64, paused: bool, event: &'static str) {
        self.reporter.report_progress(position_secs, paused, event);
    }

    /// How loud it is, 0 to 100, when known. The next report says so.
    pub fn sound(&self, volume: Option<f64>, muted: bool) {
        self.reporter.sound_changed(volume, muted);
    }

    /// Playback is over: tell the server, and bring what the app shows up to date.
    pub async fn stop(&self, position_secs: f64, duration_secs: f64, ended: bool, failed: bool) {
        let seen = self.reporter.is_started();
        let duration = if duration_secs > 0.0 {
            duration_secs
        } else {
            self.runtime_secs()
        };
        let pos =
            effective_playback_stop_secs(position_secs, duration, seen, ended, self.start_secs);
        self.reporter.set_duration(duration);
        if let Some(disk) = &self.disk {
            *locked(&disk.held) = None;
        }
        let Some(stopped) = self.reporter.stop_with(pos, failed) else {
            return;
        };
        if !seen {
            stopped.await;
            return;
        }
        let completed = ended || (duration > 60.0 && pos >= duration * 0.90);
        let (server, id) = (&self.server_id, &self.item.id);
        let place = place_to_show(pos, duration, self.session.is_some());
        let place = UserChange::Progress(place.round() as i64);
        let at = self.store.update_for(self.generation, |st, events| {
            st.apply(server, id, place, events);
            if completed {
                st.apply(server, id, UserChange::Watched(true), events);
            }
            st.epoch()
        });
        let away = self.disk.as_ref().filter(|_| self.session.is_none());
        if let Some(disk) = away.filter(|_| completed && at.is_some()) {
            self.store.mark_copies_later(&disk.download, true);
        }
        let told = stopped.await;
        let session = match &self.session {
            Some(session) => told.then(|| session.clone()),
            // Its server may have come back meanwhile.
            None => self
                .disk
                .as_ref()
                .and_then(|d| self.store.session_of(&d.download.account)),
        };
        if let Some(session) = &session {
            // What waited because this one played.
            self.store.catch_up(server, session).await;
        } else if self.session.is_none() {
            return;
        }
        let Some(at) = at else {
            return;
        };
        if completed {
            self.mark_other_copies().await;
        }
        self.store.reload_watching(server, at).await;
    }

    /// The server marks the copy it played as watched. The others follow, as the profile's
    /// settings say.
    async fn mark_other_copies(&self) {
        let (pool, generation) = self.store.pool();
        let targets = {
            let st = self.store.lock();
            // Another profile may have signed in since. These would be its copies.
            if generation != self.generation || st.generation != self.generation {
                return;
            }
            let cross_server = st.members.len() > 1 && st.links.sync_watched;
            let card = st.full_card(&self.card);
            pool.write_targets(card, &self.server_id, &self.item.id, cross_server, true)
        };
        if targets.is_empty() {
            return;
        }
        let change = UserChange::Watched(true);
        let sink = self.store.sink(self.generation);
        let results = send_changes(self.store.0.jf.clone(), targets, change, Some(&sink)).await;
        self.store.update_for(self.generation, |st, events| {
            for (server, id, ok) in results {
                if ok {
                    st.apply(&server, &id, change, events);
                }
            }
        });
    }

    /// Load the chapters and the parts to skip.
    pub async fn load_chapters(&self) {
        if let Some(OnDisk {
            download, files, ..
        }) = &self.disk
        {
            let extras = download.title.extras.as_ref();
            let chapters = extras.map(|e| e.chapters.clone()).unwrap_or_default();
            let mut segments = files.segments.clone();
            if self.item.series_id.is_some() {
                chapters::add_skips(&mut segments, &chapters, self.runtime_secs());
            }
            *locked(&self.chapters) = chapters;
            locked(&self.cues).know(segments);
            return;
        }
        let Some(session) = &self.session else {
            return;
        };
        let jf = &self.store.0.jf;
        let (url, token) = (&session.server_url, &session.token);
        let (segments, chapters) = tokio::join!(
            jf.fetch_media_segments(url, &self.item.id, token),
            jf.fetch_chapters(url, &session.user_id, &self.source.id, token),
        );
        let mut segments = noted(segments, "the parts to skip").unwrap_or_default();
        let (chapters, duration) = noted(chapters, "the chapters").unwrap_or_default();
        if self.item.series_id.is_some() {
            // Another copy of the episode can be longer or shorter.
            let duration = duration.unwrap_or(self.runtime_secs());
            chapters::add_skips(&mut segments, &chapters, duration);
        }
        *locked(&self.chapters) = chapters;
        locked(&self.cues).know(segments);
    }

    /// Load the next episode. Returns the pictures for seeking, if the server has them.
    pub async fn load_extras(&self) -> Option<TrickplayInfo> {
        if let Some(disk) = &self.disk {
            self.look_for_next(disk).await;
            return disk.files.trickplay;
        }
        let session = self.session.as_ref()?;
        let jf = &self.store.0.jf;
        let (url, token) = (&session.server_url, &session.token);
        let (id, source) = (&self.item.id, Some(self.source.id.as_str()));
        let user = &session.user_id;
        let next = async {
            let next = noted(self.find_next().await, "the next episode").flatten();
            self.know_next(next);
        };
        let pictures = jf.fetch_trickplay_info(url, user, id, source, PREVIEW_WIDTH, token);
        let (_, pictures) = tokio::join!(next, pictures);
        noted(pictures, "the seek pictures").flatten()
    }

    fn know_next(&self, next: Option<MediaItem>) {
        locked(&self.cues).has_next = next.is_some();
        *locked(&self.next) = next;
    }

    /// What comes after a download: the server says so, and without it the downloads do.
    async fn look_for_next(&self, disk: &OnDisk) {
        if self.item.series_id.is_none() {
            return;
        }
        if self.store.session_of(&disk.download.account).is_some()
            && let Some(next) = noted(self.find_next().await, "the next episode").flatten()
        {
            return self.know_next(Some(next));
        }
        match self.store.next_download(&disk.download) {
            Ok(next) => self.know_next(next),
            Err(missing) => {
                self.know_next(None);
                let is_away = self.store.session_of(&disk.download.account).is_none();
                *locked(&self.missing) = is_away.then_some(missing);
            }
        }
    }

    /// Why nothing plays after a downloaded episode, when the viewer expects the next one.
    pub fn missing_next(&self) -> Option<String> {
        let missing = locked(&self.missing).clone();
        missing.filter(|_| locked(&self.cues).auto_play)
    }

    /// The address of one sheet of seek pictures.
    pub fn picture_sheet_url(&self, pictures: &TrickplayInfo, sheet: u32) -> String {
        if let Some(disk) = &self.disk {
            return file_address(&disk.files.trickplay_sheet(sheet));
        }
        let url = self.session.as_ref().map_or("", |s| s.server_url.as_str());
        let base = crate::normalizer::normalize_server_url(url);
        let id = crate::normalizer::encode_path_segment(&self.item.id);
        let source = crate::normalizer::encode_path_segment(&self.source.id);
        let width = pictures.width;
        format!("{base}/Videos/{id}/Trickplay/{width}/{sheet}.jpg?MediaSourceId={source}")
    }

    async fn find_next(&self) -> anyhow::Result<Option<MediaItem>> {
        let (pool, _) = self.store.pool();
        let Some(show) = self.store.lock().series_origins(&self.item) else {
            return Ok(None);
        };
        let jf = &self.store.0.jf;
        let seasons = pool.fetch_merged_seasons(jf, &show).await;
        let season = self.item.season_id.as_deref().and_then(|id| {
            let key = crate::models::SeasonItem::key_for(self.item.origin_server_id.as_deref(), id);
            seasons.iter().position(|s| s.contains_key(&key))
        });
        let number = self.item.season_number;
        let Some(season) =
            season.or_else(|| seasons.iter().position(|s| Some(s.season_number) == number))
        else {
            return Ok(None);
        };
        let episodes = |i: usize| {
            let origins = seasons.get(i).map(federation::season_origins);
            let (pool, show) = (&pool, &show);
            async move {
                match origins {
                    Some(origins) => pool.fetch_merged_episodes(jf, &origins, show).await,
                    None => Ok(Vec::new()),
                }
            }
        };
        let (server, id) = (self.item.origin_server_id.as_deref(), &self.item.id);
        let current = episodes(season).await?;
        if let Some(next) = next_episode_after(server, id, &current, None) {
            return Ok(Some(next.clone()));
        }
        let following = episodes(season + 1).await?;
        Ok(next_episode_after(server, id, &current, Some(&following)).cloned())
    }

    /// The chapters, once [`Self::load_chapters`] found them.
    pub fn chapters(&self) -> Vec<Chapter> {
        locked(&self.chapters).clone()
    }

    /// The episode after this one, once [`Self::load_extras`] found it.
    pub fn next(&self) -> Option<MediaItem> {
        locked(&self.next).clone()
    }

    /// Get the next episode ready, in the version being watched when it has that too.
    pub async fn play_next(&self) -> anyhow::Result<Playback> {
        let next = self.next().context(tr("There is no next episode"))?;
        let same = matching_source(
            &self.source,
            next.media_sources.as_deref().unwrap_or_default(),
        );
        let same = same.map(|s| s.key());
        let (tracks, caps) = (TrackOverrides::default(), self.caps.clone());
        // Someone who streams a version doesn't get another one because that is here.
        let any = self.disk.is_some() || same.is_none();
        let download = self.store.downloaded(&next, same.as_ref());
        let download = download.or_else(|| self.store.downloaded(&next, None).filter(|_| any));
        if let Some(download) = download {
            let store = &self.store;
            let from_start = store.starts_over(&download, &next);
            return store.open_download(download, next, self.generation, from_start, caps);
        }
        let pool = self.store.pool_at(self.generation)?;
        let mut choice = self.store.choose_file(next, same.as_ref(), &pool)?;
        if choice.card.is_watched() {
            choice.start_secs = 0.0;
        }
        let quality = Quality {
            picked: locked(&self.now).picked,
            ..Quality::default()
        };
        self.store
            .open(choice, self.generation, tracks, caps, quality)
            .await
    }

    /// What to show and do at `position_secs`. Ask a few times a second.
    pub fn moment(&self, position_secs: f64, duration_secs: f64, may_move: bool) -> Moment {
        locked(&self.cues).at(position_secs, duration_secs, may_move)
    }

    /// The viewer went here, other than by skipping a part.
    pub fn went_to(&self, position_secs: f64) {
        locked(&self.cues).went_to(position_secs);
    }

    /// Don't go on to the next episode.
    pub fn stay(&self) {
        locked(&self.cues).stay = true;
    }

    /// Whether the end of this one starts the next episode.
    pub fn goes_on(&self) -> bool {
        locked(&self.cues).goes_on()
    }
}

/// The player works without these, so a failure is only logged.
fn noted<T>(result: anyhow::Result<T>, what: &str) -> Option<T> {
    result
        .inspect_err(|err| log::warn!("Couldn't load {what}: {err:#}"))
        .ok()
}

//! Playing a title, as the player calls it.

use std::sync::{Arc, Mutex};

use crustyfin_core::audio_ranker::normalize_language_code;
use crustyfin_core::cues::Cue;
use crustyfin_core::i18n::{tr, trf};
use crustyfin_core::languages::{is_unknown, language_name};
use crustyfin_core::models::{
    AUDIO_LANGS, MediaItem, MediaStreamTrack, SUB_LANGS, SubtitleBgStyle, SubtitleColorPreset,
    SubtitleSizePreset, SubtitleStyleSettings, TrickplayInfo, UserMediaPreferences,
};
use crustyfin_core::playback;
use crustyfin_core::player_prefs::{self, PlayerPreferences};
use crustyfin_core::quality::{QUALITY_LEVELS, known_level, level_name, levels_for};
use crustyfin_core::reporter::PlayMethod;
use crustyfin_core::store::{self, LibraryStore, PlayRequest, TrackPick};

use crate::{Card, CrustyCore, ItemKey, Result, VersionKey, blocking, card, finish, run};

/// A kind of video this device can decode.
#[derive(Debug, Clone, uniffi::Record)]
pub struct VideoDecoder {
    /// As Jellyfin names it: "h264", "hevc", "av1"…
    pub codec: String,
    pub bit_depth: u32,
    /// The highest level, in the codec's own numbers.
    pub max_level: Option<u32>,
    /// The longest side of the picture, in pixels.
    pub max_side: Option<u32>,
}

/// What this device can play.
#[derive(Debug, Clone, uniffi::Record)]
pub struct DeviceCaps {
    pub video: Vec<VideoDecoder>,
    /// The sound it can decode, as Jellyfin names it.
    pub audio: Vec<String>,
    /// It decodes and shows Dolby Vision.
    pub dolby_vision: bool,
}

impl From<DeviceCaps> for playback::DeviceCaps {
    fn from(caps: DeviceCaps) -> Self {
        let video = caps.video.into_iter().map(|d| playback::VideoDecoder {
            codec: d.codec,
            bit_depth: d.bit_depth,
            max_level: d.max_level,
            max_side: d.max_side,
        });
        Self {
            video: video.collect(),
            audio: caps.audio,
            dolby_vision: caps.dolby_vision,
        }
    }
}

/// A sound or subtitle track to choose from.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PlayTrack {
    pub index: i32,
    pub name: String,
    /// What else there is to know, such as the format. Can be empty.
    pub detail: String,
    pub language: Option<String>,
    /// Which one it is of its kind inside the file, from 0. `None` for a file next to it.
    pub place: Option<u32>,
}

/// How good the video can be.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PlayQuality {
    /// The most bits per second. `None`: the file itself.
    pub limit: Option<u32>,
    pub name: String,
}

/// How subtitles look.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SubtitleLook {
    /// 1 is the usual size.
    pub scale: f32,
    /// Colours are ARGB.
    pub color: u32,
    pub box_color: u32,
    pub shadow: bool,
    pub outline: bool,
}

/// What is being played. It doesn't change while it plays.
#[derive(Debug, Clone, uniffi::Record)]
pub struct NowPlaying {
    pub item: ItemKey,
    pub title: String,
    /// The show and number of an episode, or a film's year.
    pub subtitle: String,
    pub start_secs: f64,
    /// The played version's length, as the server knows it.
    pub duration_secs: f64,
    pub audio: Vec<PlayTrack>,
    pub subtitles: Vec<PlayTrack>,
    /// The original first. There are no others when the file is small enough.
    pub qualities: Vec<PlayQuality>,
    /// The server converts no video for this account, so only the original plays.
    pub only_original: bool,
    pub look: SubtitleLook,
    /// The subtitles the settings ask for can't be shown, so it plays without them.
    pub without_subtitle: bool,
    /// The sound track the settings ask for is a file next to the video that the server doesn't
    /// stream to this account, so another one plays.
    pub without_audio_file: bool,
    /// It is a download, so nothing of it depends on the server.
    #[uniffi(default = false)]
    pub downloaded: bool,
}

/// How the player gets a subtitle track.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum SubtitleWay {
    /// It is in the file being played.
    InFile,
    /// On its own.
    Separate { url: String, mime: String },
    /// Only drawn into the picture by the server.
    Drawn,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SubtitleSource {
    pub index: i32,
    pub way: SubtitleWay,
}

/// Where the video comes from, and the tracks to play.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PlayStream {
    pub url: String,
    /// The server makes it from the file, as HLS with one sound track. Otherwise it is the file.
    pub converted: bool,
    /// The most bits per second it may have, if the viewer chose that.
    pub limit: Option<u32>,
    pub audio: Option<i32>,
    /// `None`: they are off.
    pub subtitle: Option<i32>,
    /// The server draws [`Self::subtitle`] into the picture.
    pub drawn: bool,
    pub subtitles: Vec<SubtitleSource>,
    /// It is a file on this device.
    #[uniffi(default = false)]
    pub local: bool,
}

/// Why progress is reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PlayChange {
    /// Time went by, or the position was changed.
    Time,
    Paused,
    Resumed,
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum PlayCue {
    /// Offer to go to `to_secs`. `fresh`: even when the controls are hidden.
    Skip {
        label: String,
        to_secs: f64,
        fresh: bool,
    },
    /// This was skipped without asking; offer to go back.
    Skipped { label: String, back_to_secs: f64 },
    /// Offer the next episode, which starts by itself in that many seconds, if at all.
    UpNext { starts_in: Option<f64> },
}

/// What to show and do at one moment.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PlayMoment {
    pub cue: Option<PlayCue>,
    pub seek_to: Option<f64>,
    pub play_next: bool,
}

/// One small picture for seeking: its place in a sheet of them.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SeekPicture {
    pub sheet: String,
    pub column: u32,
    pub row: u32,
    pub width: u32,
    pub height: u32,
}

/// Where a part of the title begins.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PlayChapter {
    pub name: String,
    pub start_secs: f64,
}

/// One title being played, until [`Self::stop`].
#[derive(uniffi::Object)]
pub struct Playback {
    store: LibraryStore,
    playing: Arc<store::Playback>,
    pictures: Mutex<Option<TrickplayInfo>>,
}

impl Playback {
    pub(crate) fn new(store: LibraryStore, playing: store::Playback) -> Arc<Self> {
        Arc::new(Self {
            store,
            playing: Arc::new(playing),
            pictures: Mutex::default(),
        })
    }

    pub(crate) fn playing(&self) -> Arc<store::Playback> {
        self.playing.clone()
    }

    fn describe(&self, stream: playback::VideoStream) -> PlayStream {
        PlayStream {
            local: stream.url.starts_with("file:"),
            url: stream.url,
            converted: stream.method == PlayMethod::Transcode,
            limit: self.playing.limited(),
            audio: stream.audio,
            subtitle: stream.subtitle,
            drawn: stream.subtitle.is_some_and(|index| {
                let way = stream.subtitles.iter().find(|(i, _)| *i == index);
                !matches!(way, Some((_, way)) if *way != playback::SubtitleDelivery::BurnedIn)
            }),
            subtitles: stream
                .subtitles
                .into_iter()
                .map(|(index, way)| SubtitleSource {
                    index,
                    way: match way {
                        playback::SubtitleDelivery::Embedded => SubtitleWay::InFile,
                        playback::SubtitleDelivery::External { url, mime } => {
                            SubtitleWay::Separate {
                                url,
                                mime: mime.into(),
                            }
                        }
                        playback::SubtitleDelivery::BurnedIn => SubtitleWay::Drawn,
                    },
                })
                .collect(),
        }
    }
}

#[uniffi::export]
impl CrustyCore {
    /// Get a title ready to play; a show, the episode to go on with. `page` is the
    /// `Details.generation` the choice was made under, so one made under another profile is
    /// refused. `from_start` ignores where it was left.
    pub async fn play(
        &self,
        item: ItemKey,
        version: Option<VersionKey>,
        page: Option<u64>,
        from_start: bool,
        device: DeviceCaps,
    ) -> Result<Arc<Playback>> {
        let store = self.store.clone();
        run(async move {
            let request = PlayRequest {
                item: item.into(),
                source: version.map(Into::into),
                generation: page.unwrap_or_else(|| store.generation()),
                from_start,
            };
            let playing = store.play(&request, device.into()).await?;
            Ok(Playback::new(store, playing))
        })
        .await
    }
}

#[uniffi::export]
impl Playback {
    pub fn now(&self) -> NowPlaying {
        let item = self.playing.item();
        let source = self.playing.source();
        let tracks = |kind| tracks(&source.media_streams, kind);
        let downloaded = self.playing.is_local();
        // Only its server makes others.
        let others = levels_for(source.bitrate).filter(|_| !downloaded);
        let limits = std::iter::once(None).chain(others.map(Some));
        NowPlaying {
            item: store::ItemRef::of(item).into(),
            title: item.title.clone(),
            subtitle: subtitle(item),
            start_secs: self.playing.start_secs(),
            duration_secs: self.playing.runtime_secs(),
            audio: tracks("Audio"),
            subtitles: tracks("Subtitle"),
            qualities: limits
                .map(|limit| PlayQuality {
                    limit,
                    name: level_name(limit),
                })
                .collect(),
            only_original: self.playing.can_convert() == Some(false),
            look: look(self.store.cache().get_subtitle_settings()),
            without_subtitle: self.playing.without_subtitle(),
            without_audio_file: self.playing.without_audio_file(),
            downloaded,
        }
    }

    pub fn stream(&self) -> PlayStream {
        self.describe(self.playing.stream())
    }

    /// Change tracks. When the answer has another address, play that from `position_secs`.
    /// `drawn` has the server draw the subtitles even if the player could show them.
    pub async fn pick(
        &self,
        audio: Option<i32>,
        subtitle: Option<i32>,
        drawn: bool,
        position_secs: f64,
    ) -> Result<PlayStream> {
        let playing = self.playing.clone();
        let pick = TrackPick {
            audio,
            subtitle,
            burn_in: drawn,
        };
        // Once asked, the server and what is reported to it must agree.
        let stream = finish(async move { playing.pick(pick, position_secs).await }).await?;
        Ok(self.describe(stream))
    }

    /// Go on in another quality, also in the episodes after this. `None` is the file itself. Play
    /// the answer from `position_secs`.
    pub async fn set_quality(&self, limit: Option<u32>, position_secs: f64) -> Result<PlayStream> {
        let playing = self.playing.clone();
        let stream = finish(async move { playing.set_quality(limit, position_secs).await }).await?;
        Ok(self.describe(stream))
    }

    /// The stream broke off. When it was one the viewer limited, the answer is the original to go
    /// on with.
    pub async fn give_up_limit(&self, position_secs: f64) -> Result<Option<PlayStream>> {
        let playing = self.playing.clone();
        let stream = finish(async move { playing.give_up_limit(position_secs).await }).await?;
        Ok(stream.map(|s| self.describe(s)))
    }

    /// Why the original plays although the viewer limited the quality. Said once.
    pub fn take_news(&self) -> Option<String> {
        self.playing.take_news().map(str::to_owned)
    }

    /// The file didn't play here. The answer is a stream the server converts for this device, or
    /// `None` when that is what failed.
    pub async fn convert(&self, position_secs: f64) -> Result<Option<PlayStream>> {
        let playing = self.playing.clone();
        let stream = finish(async move { playing.convert(position_secs).await }).await?;
        Ok(stream.map(|s| self.describe(s)))
    }

    /// The first picture is on screen. Nothing is reported before that.
    pub fn started(&self, position_secs: f64, paused: bool) {
        self.playing.started(position_secs, paused);
    }

    pub fn progress(&self, position_secs: f64, paused: bool, change: PlayChange) {
        let event = match change {
            PlayChange::Time => "timeupdate",
            PlayChange::Paused => "pause",
            PlayChange::Resumed => "unpause",
        };
        self.playing.progress(position_secs, paused, event);
    }

    /// Playback is over. `ended`: it was watched to the end.
    pub async fn stop(
        &self,
        position_secs: f64,
        duration_secs: f64,
        ended: bool,
        failed: bool,
    ) -> Result<()> {
        let playing = self.playing.clone();
        finish(async move {
            playing
                .stop(position_secs, duration_secs, ended, failed)
                .await;
            Ok(())
        })
        .await
    }

    /// Load the chapters and the parts to skip.
    pub async fn load_chapters(self: Arc<Self>) -> Result<()> {
        run(async move {
            self.playing.load_chapters().await;
            Ok(())
        })
        .await
    }

    /// Load the seek pictures and the next episode.
    pub async fn load_extras(self: Arc<Self>) -> Result<()> {
        run(async move {
            let pictures = self.playing.load_extras().await;
            *self.pictures.lock().unwrap_or_else(|e| e.into_inner()) = pictures;
            Ok(())
        })
        .await
    }

    /// The picture for a position, if the server has it.
    pub fn picture_at(&self, position_secs: f64) -> Option<SeekPicture> {
        let pictures = self.pictures.lock().unwrap_or_else(|e| e.into_inner());
        let info = pictures.as_ref()?;
        let cell = info.cell_at(position_secs)?;
        Some(SeekPicture {
            sheet: self.playing.picture_sheet_url(info, cell.sheet),
            column: cell.col,
            row: cell.row,
            width: info.width,
            height: info.height,
        })
    }

    /// The chapters, once they are loaded.
    pub fn chapters(&self) -> Vec<PlayChapter> {
        let chapters = self.playing.chapters().into_iter();
        let chapters = chapters.map(|c| PlayChapter {
            name: c.name,
            start_secs: c.start_secs,
        });
        chapters.collect()
    }

    /// The episode after this one, once the extras are loaded.
    pub fn next_episode(&self) -> Option<Card> {
        let next = self.playing.next()?;
        Some(card(&next, self.store.shows_servers()))
    }

    pub async fn play_next(&self) -> Result<Arc<Playback>> {
        let (store, playing) = (self.store.clone(), self.playing.clone());
        run(async move { Ok(Playback::new(store, playing.play_next().await?)) }).await
    }

    /// Ask a few times a second. `may_move` is false while it is paused or the viewer is seeking,
    /// when nothing happens by itself.
    pub fn moment(&self, position_secs: f64, duration_secs: f64, may_move: bool) -> PlayMoment {
        let now = self.playing.moment(position_secs, duration_secs, may_move);
        PlayMoment {
            cue: now.cue.map(|cue| match cue {
                Cue::Skip {
                    kind,
                    to_secs,
                    fresh,
                } => PlayCue::Skip {
                    label: kind.skip_label().into(),
                    to_secs,
                    fresh,
                },
                Cue::Skipped { kind, back_to_secs } => PlayCue::Skipped {
                    label: kind.skipped_label().into(),
                    back_to_secs,
                },
                Cue::UpNext { starts_in } => PlayCue::UpNext { starts_in },
            }),
            seek_to: now.seek_to,
            play_next: now.play_next,
        }
    }

    /// The viewer went here, other than by skipping a part.
    pub fn went_to(&self, position_secs: f64) {
        self.playing.went_to(position_secs);
    }

    /// Don't go on to the next episode.
    pub fn stay(&self) {
        self.playing.stay();
    }

    /// What to say at the end of a download when the next episode isn't on this device.
    pub fn missing_next(&self) -> Option<String> {
        self.playing.missing_next()
    }

    /// Whether the end of this one starts the next episode.
    pub fn goes_on(&self) -> bool {
        self.playing.goes_on()
    }
}

pub(crate) fn subtitle(item: &MediaItem) -> String {
    let show = item.series_title.clone().filter(|s| !s.is_empty());
    let year = (show.is_none() && item.year > 0).then(|| item.year.to_string());
    let number = show.is_some().then(|| crate::records::episode_number(item));
    let parts = [show, number.flatten(), year];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" • ")
}

fn filled(text: &Option<String>) -> Option<String> {
    text.clone().filter(|s| !s.trim().is_empty())
}

/// What a track is called, and what else there is to know about it. The language comes first, as
/// titles are often only "DD 5.1" or "Forced". `number` is the track's place in the list, from 1.
/// It tells those apart that have neither, as in raw Blu-ray files.
fn track_name(track: &MediaStreamTrack, number: usize) -> (String, String) {
    let language = filled(&track.language).filter(|l| !is_unknown(&normalize_language_code(l)));
    let title = filled(&track.title);
    // The server writes "Commentary - English - Dolby Digital - Stereo - Default".
    let known = filled(&track.display_title).unwrap_or_else(|| {
        let first = title
            .clone()
            .or_else(|| language.as_deref().map(language_name));
        let parts = first.into_iter().chain([track.codec.to_uppercase()]);
        parts.collect::<Vec<_>>().join(" - ")
    });
    let rest = title.as_deref().and_then(|t| known.strip_prefix(t));
    let mut parts: Vec<&str> = rest.unwrap_or(&known).split(" - ").map(str::trim).collect();
    parts.retain(|p| !p.is_empty());
    // For subtitles without a language it says "Undefined" in its place.
    let is_subtitle = track.stream_type.eq_ignore_ascii_case("Subtitle");
    if language.is_none() && is_subtitle && parts.len() > 1 {
        parts.remove(0);
    }
    let title = title.as_deref().map(str::trim);
    let has = |t: &str, name: &str| t.to_lowercase().contains(&name.to_lowercase());
    let name = match (language.as_deref().and_then(known_language), title) {
        (Some(name), title) if !title.is_some_and(|t| has(t, &name)) => {
            let said = parts.first().and_then(|p| region(p, &name));
            if said.is_some() {
                parts.remove(0);
            }
            parts.splice(0..0, title);
            name + said.unwrap_or_default()
        }
        (_, Some(title)) => title.to_string(),
        // The server's word for a language this app has no name for.
        (_, None) if language.is_some() && !parts.is_empty() => parts.remove(0).to_string(),
        _ => trf("Track {}", &[&number]),
    };
    (name, parts.join(" • "))
}

/// The name of a language, unless this app only knows its code.
fn known_language(code: &str) -> Option<String> {
    Some(language_name(code)).filter(|n| *n != n.to_uppercase())
}

/// If `said` is the server's word for the language `name`, what it adds: " (UK)" in "English (UK)",
/// and nothing in "Spanish; Castilian".
fn region<'a>(said: &'a str, name: &str) -> Option<&'a str> {
    let (word, more) = said.split_at(said.find([';', ',', '(']).unwrap_or(said.len()));
    let word = word.trim_end();
    // The server's language may be another than the app's.
    let same = word.eq_ignore_ascii_case(name) || known_language(word).as_deref() == Some(name);
    let more = if more.starts_with('(') {
        &said[word.len()..]
    } else {
        ""
    };
    same.then_some(more)
}

pub(crate) fn tracks(streams: &[MediaStreamTrack], kind: &str) -> Vec<PlayTrack> {
    let mut place = 0;
    let of_kind = |t: &&MediaStreamTrack| t.stream_type.eq_ignore_ascii_case(kind);
    streams
        .iter()
        .filter(of_kind)
        .enumerate()
        .map(|(i, t)| {
            let (name, detail) = track_name(t, i + 1);
            let inside = (!t.is_external).then_some(place);
            place += u32::from(!t.is_external);
            PlayTrack {
                index: t.index,
                name,
                detail,
                language: filled(&t.language),
                place: inside,
            }
        })
        .collect()
}

fn look(style: SubtitleStyleSettings) -> SubtitleLook {
    let background = style.background;
    SubtitleLook {
        scale: style.size.scale() as f32,
        color: 0xFF00_0000 | style.color.preview_rgb(),
        box_color: match background {
            SubtitleBgStyle::Outline | SubtitleBgStyle::Shadow => 0,
            SubtitleBgStyle::SoftBox => 0x9608_080B,
            SubtitleBgStyle::DarkBox => 0xE006_0608,
        },
        shadow: background == SubtitleBgStyle::Shadow,
        outline: background == SubtitleBgStyle::Outline,
    }
}

/// One of several options, by its place in the list.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Choice {
    pub options: Vec<String>,
    pub chosen: u32,
    /// A saved code that none of the usual options has, as a language saved by another version.
    /// It is the last option, and stays saved until another one is chosen.
    #[uniffi(default = None)]
    pub kept: Option<String>,
}

impl Choice {
    fn new<T: PartialEq>(all: &[T], name: impl Fn(&T) -> &str, chosen: &T) -> Self {
        Self {
            options: all.iter().map(|o| name(o).to_owned()).collect(),
            chosen: all.iter().position(|o| o == chosen).unwrap_or(0) as u32,
            kept: None,
        }
    }

    /// One of `all`'s codes, offered by their names. A `code` that isn't among them is kept, and
    /// offered last as `name` calls it.
    fn by_code(all: &[(&str, &'static str)], code: &str, name: impl Fn(&str) -> String) -> Self {
        let mut options: Vec<String> = all.iter().map(|(_, name)| tr(name).to_owned()).collect();
        let found = all.iter().position(|(c, _)| *c == code);
        let kept = found.is_none().then(|| {
            options.push(name(code));
            code.to_owned()
        });
        Self {
            options,
            chosen: found.unwrap_or(all.len()) as u32,
            kept,
        }
    }

    fn of<T: Copy>(&self, all: &[T]) -> Option<T> {
        all.get(self.chosen as usize).copied()
    }

    /// The code chosen from `all`, or else the one kept.
    fn code(&self, all: &[(&str, &str)]) -> Option<String> {
        match self.of(all) {
            Some((code, _)) => Some(code.to_owned()),
            None => self.kept.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PlaybackSettings {
    /// The original first.
    pub quality: Choice,
    /// The servers that convert no video for this account, by name.
    pub only_original: Vec<String>,
    pub audio_language: Choice,
    pub subtitle_mode: Choice,
    pub subtitle_language: Choice,
    pub skip_intros: bool,
    pub play_next: bool,
    pub subtitle_size: Choice,
    pub subtitle_background: Choice,
    pub subtitle_color: Choice,
}

/// The parts of a video that get a skip button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SkipOffer {
    /// Also recaps, previews and ads.
    All,
    IntrosAndCredits,
    Intros,
    Nothing,
}

impl From<player_prefs::SkipOffer> for SkipOffer {
    fn from(offer: player_prefs::SkipOffer) -> Self {
        match offer {
            player_prefs::SkipOffer::All => Self::All,
            player_prefs::SkipOffer::IntrosAndCredits => Self::IntrosAndCredits,
            player_prefs::SkipOffer::Intros => Self::Intros,
            player_prefs::SkipOffer::Nothing => Self::Nothing,
        }
    }
}

impl From<SkipOffer> for player_prefs::SkipOffer {
    fn from(offer: SkipOffer) -> Self {
        match offer {
            SkipOffer::All => Self::All,
            SkipOffer::IntrosAndCredits => Self::IntrosAndCredits,
            SkipOffer::Intros => Self::Intros,
            SkipOffer::Nothing => Self::Nothing,
        }
    }
}

/// How the player behaves on this device.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PlayerSettings {
    /// Swiping up and down changes the brightness on the left and the volume on the right.
    pub swipe_levels: bool,
    pub swipe_seek: bool,
    pub pinch_zoom: bool,
    /// Holding a finger on one side goes to the chapter before or after.
    pub hold_chapters: bool,
    pub remember_brightness: bool,
    /// The one remembered, from 0 to 1. [`CrustyCore::keep_brightness`] sets it.
    pub brightness: Option<f32>,
    /// Videos begin without black bars.
    pub start_filled: bool,
    /// How far one step goes: 5, 10, 15, 20, 30 or 60 seconds.
    pub back_secs: u32,
    pub forward_secs: u32,
    pub chapter_marks: bool,
    pub skip_offer: SkipOffer,
    /// How long a skip button shows by itself: 3, 5, 10, 15 or 30 seconds.
    pub skip_offer_secs: u32,
    pub skip_credits: bool,
    /// Small pictures of where a seek goes, and whether swipes show them too.
    pub seek_pictures: bool,
    pub swipe_pictures: bool,
}

impl From<PlayerPreferences> for PlayerSettings {
    fn from(p: PlayerPreferences) -> Self {
        Self {
            swipe_levels: p.swipe_levels,
            swipe_seek: p.swipe_seek,
            pinch_zoom: p.pinch_zoom,
            hold_chapters: p.hold_chapters,
            remember_brightness: p.remember_brightness,
            brightness: p.brightness,
            start_filled: p.start_filled,
            back_secs: p.back_secs,
            forward_secs: p.forward_secs,
            chapter_marks: p.chapter_marks,
            skip_offer: p.skip_offer.into(),
            skip_offer_secs: p.skip_offer_secs,
            skip_credits: p.skip_credits,
            seek_pictures: p.seek_pictures,
            swipe_pictures: p.swipe_pictures,
        }
    }
}

impl From<PlayerSettings> for PlayerPreferences {
    fn from(s: PlayerSettings) -> Self {
        Self {
            swipe_levels: s.swipe_levels,
            swipe_seek: s.swipe_seek,
            pinch_zoom: s.pinch_zoom,
            hold_chapters: s.hold_chapters,
            remember_brightness: s.remember_brightness,
            brightness: s.brightness,
            start_filled: s.start_filled,
            back_secs: s.back_secs,
            forward_secs: s.forward_secs,
            chapter_marks: s.chapter_marks,
            skip_offer: s.skip_offer.into(),
            skip_offer_secs: s.skip_offer_secs,
            skip_credits: s.skip_credits,
            seek_pictures: s.seek_pictures,
            swipe_pictures: s.swipe_pictures,
        }
    }
}

#[uniffi::export]
impl CrustyCore {
    pub async fn player_settings(&self) -> Result<PlayerSettings> {
        let cache = self.store.cache().clone();
        blocking(move || Ok(PlayerPreferences::load(&cache).into())).await
    }

    /// A length that isn't one of those to choose from becomes the usual one.
    pub async fn set_player_settings(&self, settings: PlayerSettings) -> Result<()> {
        let cache = self.store.cache().clone();
        blocking(move || PlayerPreferences::from(settings).save(&cache)).await
    }

    /// Remember how bright the picture was left, if that is wanted. `None`: as the device has it.
    pub async fn keep_brightness(&self, brightness: Option<f32>) -> Result<()> {
        let cache = self.store.cache().clone();
        blocking(move || {
            let mut prefs = PlayerPreferences::load(&cache);
            if !prefs.remember_brightness || prefs.brightness == brightness {
                return Ok(());
            }
            prefs.brightness = brightness;
            prefs.save(&cache)
        })
        .await
    }
}

fn subtitle_modes() -> [(&'static str, &'static str); 3] {
    [
        ("off", tr("Off")),
        ("forced", tr("Forced only")),
        ("always", tr("On")),
    ]
}

/// Every quality to choose from in the settings.
fn limits() -> Vec<Option<u32>> {
    let levels = QUALITY_LEVELS.into_iter().map(Some);
    std::iter::once(None).chain(levels).collect()
}

impl PlaybackSettings {
    fn of(prefs: &UserMediaPreferences, style: &SubtitleStyleSettings) -> Self {
        let language = |all, code| Choice::by_code(all, code, language_name);
        let limits = limits();
        let chosen = known_level(prefs.max_bitrate);
        Self {
            quality: Choice {
                options: limits.iter().map(|l| level_name(*l)).collect(),
                chosen: limits.iter().position(|l| *l == chosen).unwrap_or(0) as u32,
                kept: None,
            },
            only_original: Vec::new(),
            audio_language: language(AUDIO_LANGS, &prefs.preferred_audio_language),
            subtitle_mode: Choice::by_code(
                &subtitle_modes(),
                &prefs.default_subtitle_mode,
                str::to_owned,
            ),
            subtitle_language: language(SUB_LANGS, &prefs.preferred_subtitle_language),
            skip_intros: prefs.auto_skip_intros,
            play_next: prefs.auto_play_next,
            subtitle_size: Choice::new(&SubtitleSizePreset::all(), |s| s.label(), &style.size),
            subtitle_background: Choice::new(
                &SubtitleBgStyle::all(),
                |s| s.label(),
                &style.background,
            ),
            subtitle_color: Choice::new(&SubtitleColorPreset::all(), |s| s.label(), &style.color),
        }
    }

    /// Put what was chosen into `prefs`, and give the look of subtitles.
    fn save_into(&self, prefs: &mut UserMediaPreferences) -> SubtitleStyleSettings {
        let code = |choice: &Choice, all: &[(&str, &str)], to: &mut String| {
            if let Some(code) = choice.code(all) {
                *to = code;
            }
        };
        code(
            &self.audio_language,
            AUDIO_LANGS,
            &mut prefs.preferred_audio_language,
        );
        code(
            &self.subtitle_mode,
            &subtitle_modes(),
            &mut prefs.default_subtitle_mode,
        );
        code(
            &self.subtitle_language,
            SUB_LANGS,
            &mut prefs.preferred_subtitle_language,
        );
        // One this version doesn't know stays until another is chosen.
        if let Some(limit) = self.quality.of(&limits())
            && limit != known_level(prefs.max_bitrate)
        {
            prefs.max_bitrate = limit;
        }
        prefs.auto_skip_intros = self.skip_intros;
        prefs.auto_play_next = self.play_next;
        SubtitleStyleSettings {
            size: self
                .subtitle_size
                .of(&SubtitleSizePreset::all())
                .unwrap_or_default(),
            background: self
                .subtitle_background
                .of(&SubtitleBgStyle::all())
                .unwrap_or_default(),
            color: self
                .subtitle_color
                .of(&SubtitleColorPreset::all())
                .unwrap_or_default(),
        }
    }
}

#[uniffi::export]
impl CrustyCore {
    pub async fn playback_settings(&self) -> Result<PlaybackSettings> {
        let store = self.store.clone();
        blocking(move || {
            let style = store.cache().get_subtitle_settings();
            let members = store.members().into_iter();
            let refuse = members.filter(|m| m.can_convert == Some(false));
            Ok(PlaybackSettings {
                only_original: refuse.map(|m| m.tag.server_name).collect(),
                ..PlaybackSettings::of(&store.media_prefs(), &style)
            })
        })
        .await
    }

    /// Save what was changed. Only what each [`Choice`] has chosen counts.
    pub async fn set_playback_settings(&self, settings: PlaybackSettings) -> Result<()> {
        let store = self.store.clone();
        blocking(move || {
            let mut prefs = store.media_prefs();
            let style = settings.save_into(&mut prefs);
            store.set_media_prefs(&prefs)?;
            store.cache().set_subtitle_settings(&style)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(kind: &str, index: i32, external: bool, title: Option<&str>) -> MediaStreamTrack {
        serde_json::from_value(serde_json::json!({
            "index": index, "streamType": kind, "codec": "aac", "language": "eng",
            "displayTitle": title, "title": null, "isDefault": null, "isForced": null,
            "channels": null, "channelLayout": null, "bitRate": null, "width": null, "height": null,
            "isExternal": external,
        }))
        .unwrap()
    }

    #[test]
    fn a_track_knows_its_place_in_the_file() {
        let streams = [
            stream("Subtitle", 0, true, Some("English - SRT")),
            stream("Video", 1, false, None),
            stream("Audio", 2, false, Some(" ")),
            stream("Subtitle", 3, false, None),
            stream("Audio", 4, false, None),
            stream("Subtitle", 5, false, None),
        ];
        let places = |kind| -> Vec<_> {
            let tracks = tracks(&streams, kind);
            tracks.iter().map(|t| (t.index, t.place)).collect()
        };
        assert_eq!(places("Audio"), [(2, Some(0)), (4, Some(1))]);
        assert_eq!(places("Subtitle"), [(0, None), (3, Some(0)), (5, Some(1))]);
    }

    #[test]
    fn tracks_can_be_told_apart() {
        let named = |kind: &str, language: &str, title: &str, whole: &str| {
            let mut track = stream(kind, 1, false, Some(whole));
            track.language = Some(language.to_string());
            track.title = Some(title.to_string());
            let (name, detail) = track_name(&track, 3);
            format!("{name} | {detail}")
        };
        for (language, title, whole, expected) in [
            (
                "eng",
                "",
                "English - Dolby Digital - 5.1 - Default",
                "English | Dolby Digital • 5.1 • Default",
            ),
            ("spa", "", "Spanish; Castilian - AAC", "Spanish | AAC"),
            ("gre", "", "Greek, Modern (1453-) - AAC", "Greek | AAC"),
            ("eng", "", "English (UK) - AAC", "English (UK) | AAC"),
            // What the server calls it when it has no name for it.
            ("fre", "", "Fre - AAC", "French | AAC"),
            // Without a name for it in this app, the server's is used.
            ("ice", "", "Icelandic - AAC", "Icelandic | AAC"),
            ("hrv", "Croatian", "Croatian - AAC", "Croatian | AAC"),
            (
                "bul",
                "DD 5.1",
                "DD 5.1 - Bulgarian - AAC",
                "DD 5.1 | Bulgarian • AAC",
            ),
            // The language is what one looks for, unless the title has it.
            (
                "eng",
                "DD 5.1",
                "DD 5.1 - English - Dolby Digital",
                "English | DD 5.1 • Dolby Digital",
            ),
            (
                "spa",
                "DD 5.1",
                "DD 5.1 - Spanish; Castilian - Dolby Digital",
                "Spanish | DD 5.1 • Dolby Digital",
            ),
            (
                "eng",
                "English - 5.1",
                "English - 5.1 - AAC - Default",
                "English - 5.1 | AAC • Default",
            ),
            ("", "Commentary", "Commentary - AAC", "Commentary | AAC"),
            ("eng", "", " ", "English | AAC"),
            ("eng", "Commentary", "", "English | Commentary • AAC"),
            // A raw Blu-ray file says nothing about languages.
            (
                "",
                "",
                "Dolby Digital+ - 7.1",
                "Track 3 | Dolby Digital+ • 7.1",
            ),
            (
                " Und ",
                "",
                "Dolby Digital+ - 7.1",
                "Track 3 | Dolby Digital+ • 7.1",
            ),
            ("", "", "", "Track 3 | AAC"),
        ] {
            assert_eq!(named("Audio", language, title, whole), expected);
        }
        assert_eq!(
            named("Subtitle", "", "", "Undefined - PGSSUB"),
            "Track 3 | PGSSUB"
        );
        assert_eq!(
            named("Subtitle", "", "Forced", "Forced - Undefined - PGSSUB"),
            "Forced | PGSSUB"
        );
        assert_eq!(
            named("Subtitle", "eng", "SDH", "SDH - English - SUBRIP"),
            "English | SDH • SUBRIP"
        );
    }

    #[test]
    fn a_saved_language_the_list_doesnt_have_survives_other_settings() {
        // Saved by another version: no list has these.
        let mut prefs = UserMediaPreferences {
            preferred_audio_language: "lat".into(),
            default_subtitle_mode: "smart".into(),
            preferred_subtitle_language: "xyz".into(),
            max_bitrate: Some(7),
            ..Default::default()
        };
        let shown = PlaybackSettings::of(&prefs, &Default::default());

        // Another setting changes, and the app sends all of them back.
        let next = PlaybackSettings {
            play_next: !shown.play_next,
            ..shown.clone()
        };
        next.save_into(&mut prefs);
        let saved = |p: &UserMediaPreferences| {
            (
                p.preferred_audio_language.clone(),
                p.default_subtitle_mode.clone(),
                p.preferred_subtitle_language.clone(),
            )
        };
        assert_eq!(saved(&prefs), ("lat".into(), "smart".into(), "xyz".into()));
        assert_eq!(prefs.auto_play_next, next.play_next);
        assert_eq!(prefs.max_bitrate, Some(7));
        assert_eq!(shown.quality.chosen, 0);

        // The picker shows it after the others, by its name if CrustyFin knows the language.
        let name = |c: &Choice| c.options[c.chosen as usize].clone();
        assert_eq!(name(&shown.audio_language), language_name("lat"));
        assert_eq!(name(&shown.subtitle_language), "XYZ");
        assert_eq!(name(&shown.subtitle_mode), "smart");
        assert_eq!(shown.audio_language.options.len(), AUDIO_LANGS.len() + 1);

        // One from the list is saved. Picking the kept one again, before the page is read
        // anew, brings it back.
        let english = Choice {
            chosen: AUDIO_LANGS.iter().position(|(c, _)| *c == "eng").unwrap() as u32,
            ..next.audio_language.clone()
        };
        let mut picked = PlaybackSettings {
            audio_language: english,
            ..next.clone()
        };
        picked.quality.chosen = 3;
        picked.save_into(&mut prefs);
        assert_eq!(prefs.preferred_audio_language, "eng");
        assert_eq!(prefs.max_bitrate, Some(10_000_000));
        picked.audio_language = next.audio_language.clone();
        picked.save_into(&mut prefs);
        assert_eq!(prefs.preferred_audio_language, "lat");

        // A language from the list has no extra line.
        prefs.preferred_audio_language = "eng".into();
        let shown = PlaybackSettings::of(&prefs, &Default::default());
        assert_eq!(shown.audio_language.options.len(), AUDIO_LANGS.len());
        assert_eq!(shown.audio_language.kept, None);
        assert_eq!(name(&shown.audio_language), "English");
    }
}

//! A stream the server converts, at a lower quality than the file's, in the inbuilt player.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crustyfin_core::i18n::trf;
use crustyfin_core::playback::{SubtitleDelivery, VideoStream};
use crustyfin_core::quality::{
    KeepOriginal, LimitedStream, PATIENCE_WHEN_SENT, first_from, level_name,
};
use futures::FutureExt;
use futures::channel::oneshot;
use futures::future::{BoxFuture, Either, select};

use super::inbuilt_player::{ExternalSubtitle, InbuiltPlaybackRequest, PlayerSnapshot};
use super::jellyfin::PlaybackSessionReporter;
use super::models::MediaStreamTrack;
use super::track_map::TrackMap;
use crate::i18n::tr;

/// What mpv calls itself to the server, and so what the server is asked under.
pub const PLAYER_AGENT: &str = "libmpv";
/// An end this long before the film's isn't its end: mpv skips what the server fails to send.
const EARLY_SECS: f64 = 10.0;
/// In a short clip, this part of it is as telling.
const EARLY_PART: f64 = 0.1;
/// How long a converted stream may stand still.
const STALLED: Duration = Duration::from_secs(30);
/// It is looked at several times a second. After a gap like this the computer was asleep.
const ASLEEP: Duration = Duration::from_secs(5);

/// What a player plays. Settled before it loads, and then the same for as long as it lives.
#[derive(Debug, Clone, Default)]
pub struct StreamInfo {
    pub url: String,
    /// The most bits per second the server converts it to; `None` for the file itself.
    pub limit: Option<u32>,
    /// The limit the server is being asked for, before anything plays.
    pub asking: Option<u32>,
    pub track_map: TrackMap,
    /// The sound and subtitles it starts with, by the server's numbers.
    pub starts_with: (Option<i32>, Option<i32>),
    /// With a converted stream, the tracks the viewer can choose from. The stream itself has one
    /// sound track, and mpv doesn't know the others.
    pub tracks: Vec<MediaStreamTrack>,
}

impl StreamInfo {
    pub fn of(req: &InbuiltPlaybackRequest) -> Self {
        Self {
            url: req.stream_url.clone(),
            asking: req.limited.as_ref().map(|q| q.limit),
            track_map: req.track_map.clone(),
            starts_with: req.starts_with,
            ..Self::default()
        }
    }

    /// How it is played, as the info panel says it.
    pub fn method(&self) -> String {
        match self.limit {
            Some(limit) => trf("Converted by the server, up to {}", &[&level_name(Some(limit))]),
            None => tr("Direct Play").to_string(),
        }
    }

    /// The track `index` as a file to load, if the server sends it as one.
    pub fn subtitle_file(&self, index: i32) -> Option<ExternalSubtitle> {
        let url = self.track_map.file(index)?.to_owned();
        let track = self.tracks.iter().find(|t| t.index == index)?;
        Some(ExternalSubtitle {
            url,
            title: track_name(track),
            lang: track.language.clone(),
            mpv_track_id: 0,
            select: true,
        })
    }
}

/// What the menus call one of the server's tracks.
pub fn track_name(track: &MediaStreamTrack) -> String {
    let names = [&track.display_title, &track.title, &track.language];
    let mut names = names.into_iter().flatten().filter(|n| !n.is_empty());
    names.next().cloned().unwrap_or_else(|| format!("#{}", track.index))
}

/// A lower quality to ask the server for before anything is loaded. Without one, the request
/// plays as it is: the file.
pub struct LimitedQuestion {
    pub limit: u32,
    pub ask: BoxFuture<'static, Result<LimitedStream, KeepOriginal>>,
    /// The file's sound and subtitles.
    pub tracks: Vec<MediaStreamTrack>,
    /// The played version's length as the server knows it, or 0.
    pub runtime_secs: f64,
    /// The server's address.
    pub server: String,
    /// Told of the stream before it loads.
    pub reporter: Option<PlaybackSessionReporter>,
}

impl LimitedQuestion {
    /// Someone waits elsewhere for this to play, and not for long.
    pub fn hurry(&mut self) {
        let ask = std::mem::replace(&mut self.ask, answered(Err(KeepOriginal::TooSlow)));
        self.ask = async move {
            let answer = tokio::time::timeout(PATIENCE_WHEN_SENT, ask).await;
            answer.unwrap_or(Err(KeepOriginal::TooSlow))
        }
        .boxed();
    }
}

/// A question whose answer is known.
pub fn answered(
    answer: Result<LimitedStream, KeepOriginal>,
) -> BoxFuture<'static, Result<LimitedStream, KeepOriginal>> {
    std::future::ready(answer).boxed()
}

/// The answer to a question, or `None` when the player is closed before it comes. The question is
/// then dropped, and with it a conversion it began.
pub(super) fn unless_closed<T: Send + 'static>(
    closed: &mut oneshot::Receiver<()>,
    ask: BoxFuture<'static, T>,
) -> Option<anyhow::Result<T>> {
    let answer = crate::tokio_rt::runtime().spawn(ask);
    match futures::executor::block_on(select(closed, answer)) {
        Either::Left((_, asking)) => {
            asking.abort();
            None
        }
        Either::Right((answer, _)) => Some(answer.map_err(Into::into)),
    }
}

/// Asks for the lower quality `req` is to play in, if any, and has `req` play that. Without it
/// the file plays, and the viewer is told why. `None`: the player was closed meanwhile.
pub(super) fn settle_limit(
    req: &mut InbuiltPlaybackRequest,
    snapshot: &Mutex<PlayerSnapshot>,
    info: &Mutex<Arc<StreamInfo>>,
    closed: &mut oneshot::Receiver<()>,
) -> Option<Watch> {
    let Some(question) = req.limited.take() else {
        return Some(Watch::default());
    };
    let answer = unless_closed(closed, question.ask)?.unwrap_or(Err(KeepOriginal::Refused));
    let (now, watch) = match answer {
        Ok(limited) => {
            let stream = limited.take();
            if let Some(reporter) = &question.reporter {
                // Reports begin once something is loaded, so none names the file.
                reporter.rebind((&stream).into());
            }
            (converted(&stream, question.limit, question.tracks), Watch::over(question.runtime_secs))
        }
        Err(why) => {
            let tell = why != KeepOriginal::NotAllowed || first_from(&question.server);
            if let Ok(mut s) = snapshot.lock() {
                s.notice = why.message().filter(|_| tell).map(str::to_owned);
            }
            (StreamInfo::of(req), Watch::default())
        }
    };
    if now.limit.is_some() {
        req.stream_url = now.url.clone();
        req.track_map = now.track_map.clone();
        req.audio_file = None;
        req.audio_id = None;
        req.audio_lang = None;
        req.subtitle_id = Some("no".into());
        req.subtitle_hidden = false;
        req.external_subtitles.clear();
        if let Ok(mut s) = snapshot.lock() {
            s.aid = "auto".into();
            s.sid = "no".into();
            s.sub_visible = true;
            let shown = now.starts_with.1.and_then(|i| now.track_map.file(i));
            s.sub_wanted = shown.map(str::to_owned);
        }
    }
    if let Ok(mut info) = info.lock() {
        *info = Arc::new(now);
    }
    Some(watch)
}

fn converted(stream: &VideoStream, limit: u32, mut tracks: Vec<MediaStreamTrack>) -> StreamInfo {
    let delivery = |index: i32| {
        let mut all = stream.subtitles.iter();
        all.find(|(i, _)| *i == index).map(|(_, how)| how)
    };
    let files = stream.subtitles.iter().filter_map(|(index, how)| match how {
        SubtitleDelivery::External { url, .. } => Some((url.clone(), *index)),
        _ => None,
    });
    let drawn = stream.subtitle.filter(|&i| delivery(i) == Some(&SubtitleDelivery::BurnedIn));
    let track_map = TrackMap {
        audio: stream.audio.into_iter().collect(),
        subtitles: Vec::new(),
        files: files.collect(),
        drawn,
    };
    tracks.retain(|t| match t.stream_type.to_ascii_lowercase().as_str() {
        "audio" => true,
        "subtitle" => delivery(t.index).is_some(),
        _ => false,
    });
    StreamInfo {
        url: stream.url.clone(),
        limit: Some(limit),
        asking: None,
        track_map,
        starts_with: (stream.audio, stream.subtitle),
        tracks,
    }
}

/// Tells whether a converted stream broke off, which mpv doesn't: it skips the pieces the server
/// fails to send, right up to the end. A file is never judged.
#[derive(Debug, Default)]
pub(super) struct Watch {
    over: Option<f64>,
    /// How far it last had played and loaded, and since when that is so.
    at: Option<(f64, f64, Instant)>,
    looked: Option<Instant>,
    /// Up to where mpv has the film, as it says itself.
    pub loaded_secs: f64,
}

impl Watch {
    fn over(runtime_secs: f64) -> Self {
        Self { over: Some(runtime_secs), ..Self::default() }
    }

    /// Whether `secs` is well before the end.
    fn is_early(runtime: f64, secs: f64, snap: &PlayerSnapshot) -> bool {
        let whole = if runtime > 0.0 { runtime } else { snap.duration_secs };
        secs < whole - EARLY_SECS.min(whole * EARLY_PART)
    }

    /// Whether the viewer is at `secs`. When the rest can't be loaded, mpv goes to the end by
    /// itself and then back to the last picture it has.
    pub fn is_there(&self, secs: f64, snap: &PlayerSnapshot) -> bool {
        self.over.is_none_or(|runtime| {
            !snap.broke_off && (secs <= self.loaded_secs + 1.0 || Self::is_early(runtime, secs, snap))
        })
    }

    /// How long the film is, when the stream says `secs`: "watched" is judged by that, and a stream
    /// may stop short.
    pub fn length(&self, secs: f64) -> f64 {
        self.over.map_or(secs, |runtime| secs.max(runtime))
    }

    pub fn is_on(&self) -> bool {
        self.over.is_some()
    }

    /// Whether the end that came isn't the film's.
    pub fn ended_early(&self, snap: &PlayerSnapshot) -> bool {
        self.over.is_some_and(|runtime| {
            let reached = snap.position_secs.min(self.loaded_secs);
            !snap.file_loaded || Self::is_early(runtime, reached, snap)
        })
    }

    /// Whether nothing has come for too long.
    pub fn stalled(&mut self, snap: &PlayerSnapshot, now: Instant) -> bool {
        let slept = self.looked.replace(now).is_some_and(|last| now - last > ASLEEP);
        if !self.is_on() || snap.paused || snap.eof_reached || slept {
            self.at = None;
            return false;
        }
        match self.at {
            Some((at, loaded, since))
                if at == snap.position_secs && loaded == snap.cache_end_secs =>
            {
                now - since >= STALLED
            }
            _ => {
                self.at = Some((snap.position_secs, snap.cache_end_secs, now));
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(position_secs: f64) -> PlayerSnapshot {
        let file_loaded = true;
        PlayerSnapshot { position_secs, duration_secs: 599.0, file_loaded, ..PlayerSnapshot::default() }
    }

    #[test]
    fn a_converted_stream_that_ends_early_or_stands_still_broke_off() {
        let over = |runtime| Watch { loaded_secs: 598.0, ..Watch::over(runtime) };
        let watch = over(600.0);
        assert!(watch.ended_early(&at(6.0)), "the rest of the pieces were refused");
        assert!(!watch.ended_early(&at(598.0)));
        assert!(watch.ended_early(&PlayerSnapshot::default()), "it never began");
        let clip = over(9.0);
        assert!(clip.ended_early(&at(3.0)) && !clip.ended_early(&at(8.9)));
        assert!(over(0.0).ended_early(&at(6.0)), "the server didn't say how long it is");
        assert!(!Watch::default().ended_early(&at(6.0)), "a file ends where it ends");

        // Nothing came after 18 s. mpv goes to the end of its own accord.
        let stuck = Watch { loaded_secs: 18.0, ..Watch::over(600.0) };
        assert!(!stuck.is_there(599.0, &at(60.0)) && stuck.ended_early(&at(599.0)));
        assert!(stuck.is_there(100.0, &at(17.0)), "the viewer went there");
        let broken = PlayerSnapshot { broke_off: true, ..at(100.0) };
        assert!(!stuck.is_there(18.0, &broken));
        assert!(over(600.0).is_there(599.0, &at(598.0)));
        assert!(Watch::default().is_there(599.0, &at(1.0)));
        assert_eq!([stuck.length(18.0), Watch::default().length(18.0)], [600.0, 18.0]);

        let start = Instant::now();
        let after = |secs| start + Duration::from_secs(secs);
        let mut watch = Watch::over(600.0);
        assert!((0..30).all(|secs| !watch.stalled(&at(6.0), after(secs))));
        assert!(watch.stalled(&at(6.0), after(30)));
        let loading = PlayerSnapshot { cache_end_secs: 8.0, ..at(6.0) };
        assert!(!watch.stalled(&loading, after(31)), "a slow connection");
        assert!(!watch.stalled(&at(6.5), after(32)), "it goes on");
        let paused = PlayerSnapshot { paused: true, ..at(6.5) };
        assert!((33..100).all(|secs| !watch.stalled(&paused, after(secs))));
        assert!(!watch.stalled(&at(6.5), after(100)), "just resumed");
        assert!(!watch.stalled(&at(6.5), after(900)), "the computer slept");
        assert!(!Watch::default().stalled(&at(6.0), after(200)));
    }

    fn track(index: i32, kind: &str) -> MediaStreamTrack {
        serde_json::from_value(serde_json::json!({
            "index": index, "streamType": kind, "codec": "", "displayTitle": format!("{kind} {index}"),
        }))
        .unwrap()
    }

    #[test]
    fn the_viewer_chooses_from_the_files_tracks_though_the_stream_has_one() {
        let file = |url: &str| SubtitleDelivery::External { url: url.into(), mime: "text/vtt" };
        let mut stream = VideoStream {
            url: "http://s/master.m3u8".into(),
            method: crustyfin_core::reporter::PlayMethod::Transcode,
            play_session_id: "p".into(),
            audio: Some(2),
            subtitle: Some(4),
            subtitles: vec![(3, file("http://s/3.vtt")), (4, SubtitleDelivery::BurnedIn)],
        };
        let kinds = [(0, "Video"), (1, "Audio"), (2, "Audio"), (3, "Subtitle"), (4, "Subtitle"), (5, "Subtitle")];
        let tracks = || kinds.map(|(i, kind)| track(i, kind)).to_vec();
        let info = converted(&stream, 5_000_000, tracks());
        let offered: Vec<_> = info.tracks.iter().map(|t| t.index).collect();
        assert_eq!(offered, [1, 2, 3, 4], "the server doesn't send 5");
        assert_eq!(info.track_map.drawn, Some(4));
        assert_eq!(info.subtitle_file(3).unwrap().title, "Subtitle 3");
        assert!(info.subtitle_file(4).is_none());

        // mpv numbers the one sound track 1, whichever of the file's it is.
        let sound = super::super::inbuilt_player::PlayerTrack {
            id: 1, track_type: "audio".into(), title: None, lang: None, selected: true, external_file: None,
        };
        let snap = PlayerSnapshot { tracks: vec![sound], ..PlayerSnapshot::default() };
        assert_eq!(info.track_map.playing(&snap), (Some(2), Some(4)));
        stream.subtitle = None;
        let info = converted(&stream, 5_000_000, tracks());
        assert_eq!(info.track_map.playing(&snap), (Some(2), Some(-1)));
    }
}

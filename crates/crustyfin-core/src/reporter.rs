//! Telling the server what is being played, so it can show it, resume it and mark it watched.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use tokio::sync::{Notify, mpsc, oneshot, watch};

use crate::jellyfin::JellyfinService;
use crate::library::MemberErrorSink;
use crate::live_channel::{ChannelHold, TunedChannel};
use crate::progress::Playing;

/// How the video gets here.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlayMethod {
    /// The file as it is.
    #[default]
    DirectPlay,
    /// A stream the server makes from it, though it may copy the picture or the sound.
    Transcode,
}

impl PlayMethod {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::DirectPlay => "DirectPlay",
            Self::Transcode => "Transcode",
        }
    }
}

/// When a playback counts as begun.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ReporterPolicy {
    /// The desktop: with its first report, whichever that is.
    #[default]
    DesktopLegacy,
    /// Android, and what a remote sent to the desktop: with the first picture. Until then the
    /// server hears nothing, so a video that never started neither shows as playing nor loses its
    /// resume point.
    FirstFrame,
}

/// Identifiers tying Start / Progress / Stopped playstate calls to one Jellyfin playback session,
/// and how it is being played.
#[derive(Debug, Clone)]
pub struct PlaybackReportMeta {
    pub item_id: String,
    pub media_source_id: Option<String>,
    pub play_session_id: String,
    /// Live TV, which can't be sought in.
    pub live: bool,
    /// Its tuner. No report names it: the server would then close it whenever the remote control
    /// socket drops.
    pub channel: ChannelHold,
    pub play_method: PlayMethod,
    /// The tracks by Jellyfin stream index, when known. -1: subtitles are off.
    pub audio_stream_index: Option<i32>,
    pub subtitle_stream_index: Option<i32>,
    /// 0 to 100, when known.
    pub volume: Option<i32>,
    pub muted: bool,
    /// The file plays as it is, with a sound file the server streams beside it.
    pub streams_sound: bool,
    pub policy: ReporterPolicy,
}

/// A play session id no other playback of this app has. The server ties what it streams for a
/// playback, and what it is told about it, by this id.
pub fn new_play_session_id() -> String {
    static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);
    let seq = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    format!("cf-{:x}-{:x}", ts, seq)
}

impl PlaybackReportMeta {
    pub fn new(item_id: impl Into<String>, media_source_id: Option<String>) -> Self {
        Self {
            item_id: item_id.into(),
            media_source_id: media_source_id.filter(|s| !s.trim().is_empty()),
            play_session_id: new_play_session_id(),
            live: false,
            channel: ChannelHold::default(),
            play_method: PlayMethod::default(),
            audio_stream_index: None,
            subtitle_stream_index: None,
            volume: None,
            muted: false,
            streams_sound: false,
            policy: ReporterPolicy::default(),
        }
    }

    /// Reports for a live stream the server opened, under the play session it opened it in.
    pub fn for_live_stream(item_id: impl Into<String>, tuned: &TunedChannel) -> Self {
        let live = &tuned.stream;
        let mut meta = Self::new(item_id, Some(live.media_source_id.clone()));
        if let Some(ps) = live.play_session_id.clone().filter(|s| !s.is_empty()) {
            meta.play_session_id = ps;
        }
        meta.live = true;
        meta.channel = tuned.hold.clone();
        meta
    }
}

/// Computes the safest final position (in seconds) to send on playback stop.
/// Guards against overwriting an existing resume bookmark with `0` if playback never loaded.
pub fn effective_playback_stop_secs(
    position_secs: f64,
    duration_secs: f64,
    observed_playback: bool,
    eof_reached: bool,
    initial_position_secs: f64,
) -> f64 {
    if eof_reached {
        return duration_secs.max(position_secs).max(0.0);
    }
    if !observed_playback && position_secs <= 0.1 && initial_position_secs > 5.0 {
        return initial_position_secs;
    }
    if duration_secs > 10.0 && position_secs >= duration_secs - 5.0 {
        return duration_secs;
    }
    position_secs.max(0.0)
}

/// The stream a playback goes on with after the server was asked again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rebind {
    pub play_session_id: String,
    pub play_method: PlayMethod,
    pub audio_stream_index: Option<i32>,
    pub subtitle_stream_index: Option<i32>,
    /// The file plays as it is, with a sound file the server streams beside it.
    pub streams_sound: bool,
}

impl From<&crate::playback::VideoStream> for Rebind {
    fn from(stream: &crate::playback::VideoStream) -> Self {
        Self {
            play_session_id: stream.play_session_id.clone(),
            play_method: stream.method,
            audio_stream_index: stream.audio,
            subtitle_stream_index: Some(stream.subtitle.unwrap_or(-1)),
            streams_sound: false,
        }
    }
}

/// How long a new playback lets an earlier one's stop go first.
const STOP_FIRST: Duration = Duration::from_secs(3);

/// Stops that were asked for and haven't been answered, by the sign-in they are sent with. The
/// server keeps one playback for each, so a stop that comes after the next title's start would
/// clear that title.
static STOPPING: LazyLock<Mutex<HashMap<String, Vec<watch::Receiver<()>>>>> =
    LazyLock::new(Mutex::default);

/// Note a stop. It is over when the returned sender is dropped.
fn stop_asked(token: &str) -> watch::Sender<()> {
    let (over, on_over) = watch::channel(());
    let mut stopping = STOPPING.lock().unwrap_or_else(|e| e.into_inner());
    stopping.retain(|_, stops| {
        stops.retain(|stop| stop.has_changed().is_ok());
        !stops.is_empty()
    });
    stopping.entry(token.to_owned()).or_default().push(on_over);
    over
}

/// Tell the server where a playback was left that this app didn't get to end.
pub(crate) async fn stopped_earlier(
    jf: &JellyfinService,
    server_url: &str,
    token: &str,
    meta: &PlaybackReportMeta,
    pos_secs: f64,
) -> anyhow::Result<()> {
    // What is played next waits for it.
    let _over = stop_asked(token);
    let ticks = PlaybackSessionReporter::secs_to_ticks(pos_secs);
    jf.report_playback_stopped(server_url, meta, ticks, false, token)
        .await
}

/// Before signing out: give the stops asked for with this sign-in time to arrive.
pub async fn wait_for_stops(token: &str) {
    let _ = tokio::time::timeout(STOP_FIRST, stops_over(token)).await;
}

/// Wait for the stops asked for until now.
async fn stops_over(token: &str) {
    let stops = {
        let stopping = STOPPING.lock().unwrap_or_else(|e| e.into_inner());
        stopping.get(token).cloned().unwrap_or_default()
    };
    for mut stop in stops {
        while stop.changed().await.is_ok() {}
    }
}

#[derive(Debug, Default)]
struct ReporterStatus {
    started: bool,
    stopped: bool,
}

enum Command {
    Start {
        ticks: i64,
        paused: bool,
    },
    Progress {
        ticks: i64,
        paused: bool,
        event_name: &'static str,
        ack: Option<oneshot::Sender<()>>,
    },
    Tracks {
        audio: Option<i32>,
        subtitle: Option<i32>,
    },
    Sound {
        volume: Option<i32>,
        muted: bool,
    },
    Rebind(Rebind),
    Stop {
        ticks: i64,
        failed: bool,
        /// Told whether the server got it.
        ack: oneshot::Sender<bool>,
        over: watch::Sender<()>,
    },
}

/// Serializes `/Sessions/Playing` -> `/Progress` -> `/Stopped` requests per playback session
/// so Jellyfin always receives them in order and callers can await stop completion before refreshing UI.
#[derive(Debug, Clone)]
pub struct PlaybackSessionReporter {
    tx: mpsc::UnboundedSender<Command>,
    item_id: String,
    initial_position_secs: f64,
    status: Arc<Mutex<ReporterStatus>>,
    token: Arc<str>,
    channel: ChannelHold,
    policy: ReporterPolicy,
    /// Told when the stop is asked for.
    stop_now: Arc<Notify>,
    /// Keeps where it is on this device until the server has it.
    kept: Option<Arc<Playing>>,
    no_server: bool,
}

/// Sends the requests, one after the other.
struct Worker {
    jf: Arc<JellyfinService>,
    server_url: String,
    token: String,
    meta: PlaybackReportMeta,
    /// Told of the errors this server gives, by the id it is saved under.
    errors: Option<(String, MemberErrorSink)>,
    kept: Option<Arc<Playing>>,
    stop_now: Arc<Notify>,
    /// Earlier stops had their chance to go first.
    waited: bool,
    /// Playback was seen to begin.
    observed: bool,
    /// The server knows it began.
    started: bool,
    stopped: bool,
}

/// Answers in place of a server that isn't there: what was played is kept for it.
async fn alone(mut rx: mpsc::UnboundedReceiver<Command>) {
    while let Some(command) = rx.recv().await {
        match command {
            Command::Progress { ack: Some(ack), .. } => drop(ack.send(())),
            Command::Stop { ack, .. } => drop(ack.send(false)),
            _ => {}
        }
    }
}

impl Worker {
    async fn run(mut self, mut rx: mpsc::UnboundedReceiver<Command>) {
        while let Some(command) = rx.recv().await {
            match command {
                Command::Start { ticks, paused } => {
                    if !self.stopped && !self.started {
                        self.observed = true;
                        self.start(ticks, paused).await;
                    }
                }
                Command::Progress {
                    ticks,
                    paused,
                    event_name,
                    ack,
                } => {
                    if !self.stopped && self.may_report() {
                        if !self.started {
                            self.start(ticks, paused).await;
                        }
                        let (jf, meta) = (&self.jf, &self.meta);
                        let sent = jf
                            .report_playback_progress(
                                &self.server_url,
                                meta,
                                ticks,
                                paused,
                                event_name,
                                &self.token,
                            )
                            .await;
                        self.check(sent);
                    }
                    if let Some(ack) = ack {
                        let _ = ack.send(());
                    }
                }
                Command::Tracks { audio, subtitle } => {
                    self.meta.audio_stream_index = audio;
                    self.meta.subtitle_stream_index = subtitle;
                }
                Command::Sound { volume, muted } => {
                    self.meta.volume = volume;
                    self.meta.muted = muted;
                }
                Command::Rebind(to) => {
                    let replaced = self.meta.play_session_id != to.play_session_id;
                    if self.stopped {
                        // Playback ended while the server was asked for this one.
                        if replaced && (to.play_method == PlayMethod::Transcode || to.streams_sound) {
                            self.end(&to.play_session_id).await;
                        }
                        continue;
                    }
                    if replaced {
                        self.end_encoding().await;
                    }
                    self.meta.streams_sound = to.streams_sound;
                    self.meta.play_session_id = to.play_session_id;
                    self.meta.play_method = to.play_method;
                    self.meta.audio_stream_index = to.audio_stream_index;
                    self.meta.subtitle_stream_index = to.subtitle_stream_index;
                }
                Command::Stop {
                    ticks,
                    failed,
                    ack,
                    over,
                } => {
                    let mut arrived = false;
                    if !self.stopped {
                        let channel = self.meta.channel.clone();
                        (arrived, _) = tokio::join!(self.stop(ticks, failed), channel.close());
                        self.stopped = true;
                    }
                    drop(over);
                    if let Some(kept) = &self.kept
                        && self.observed
                    {
                        let (jf, url, token) = (&self.jf, &self.server_url, &self.token);
                        arrived = kept.settle(jf, url, token, arrived).await;
                    }
                    let _ = ack.send(arrived);
                }
            }
        }
        // Dropped without a stop: prepared, but never played.
        if !self.stopped {
            self.end_encoding().await;
        }
    }

    /// Whether the server may hear of this playback yet.
    fn may_report(&self) -> bool {
        self.observed || self.meta.policy == ReporterPolicy::DesktopLegacy
    }

    async fn start(&mut self, ticks: i64, paused: bool) {
        if !self.waited {
            self.waited = true;
            tokio::select! {
                _ = tokio::time::timeout(STOP_FIRST, stops_over(&self.token)) => {}
                // Being stopped itself, perhaps because the app quits. Then nothing waits.
                _ = self.stop_now.notified() => {}
            }
        }
        let sent = self
            .jf
            .report_playback_start(&self.server_url, &self.meta, ticks, paused, &self.token)
            .await;
        self.started = self.check(sent);
        if let Some(kept) = self.kept.as_ref().filter(|_| self.started) {
            kept.begun();
        }
    }

    /// Returns whether the server got the stop.
    async fn stop(&mut self, ticks: i64, failed: bool) -> bool {
        if !self.may_report() {
            self.end_encoding().await;
            return false;
        }
        if !self.started {
            self.start(ticks, false).await;
        }
        let mut sent = self.send_stopped(ticks, failed).await;
        if sent.is_err() && self.meta.policy == ReporterPolicy::DesktopLegacy {
            tokio::time::sleep(Duration::from_millis(200)).await;
            sent = self.send_stopped(ticks, failed).await;
        }
        self.check(sent)
    }

    async fn send_stopped(&self, ticks: i64, failed: bool) -> anyhow::Result<()> {
        self.jf
            .report_playback_stopped(&self.server_url, &self.meta, ticks, failed, &self.token)
            .await
    }

    /// Have the server stop making the stream. A reported stop does that too.
    async fn end_encoding(&self) {
        if self.meta.play_method == PlayMethod::Transcode || self.meta.streams_sound {
            self.end(&self.meta.play_session_id).await;
        }
    }

    /// Later reports don't wait long for it.
    async fn end(&self, session: &str) {
        let sent = self
            .jf
            .stop_encoding(&self.server_url, session, &self.token);
        if let Ok(sent) = tokio::time::timeout(STOP_FIRST, sent).await {
            self.check(sent);
        }
    }

    /// Note a report that failed. Returns whether it arrived.
    fn check(&self, sent: anyhow::Result<()>) -> bool {
        if let Err(err) = &sent {
            log::warn!("Jellyfin playback report failed: {err:#}");
            if let Some((server, errors)) = &self.errors {
                errors.report(server, err);
            }
        }
        sent.is_ok()
    }
}

impl PlaybackSessionReporter {
    pub fn spawn(
        jf: Arc<JellyfinService>,
        server_url: String,
        token: String,
        meta: PlaybackReportMeta,
        initial_position_secs: f64,
    ) -> Self {
        Self::spawn_with_handle(
            jf,
            server_url,
            token,
            meta,
            initial_position_secs,
            crate::tokio_rt::runtime().handle().clone(),
        )
    }

    pub fn spawn_with_handle(
        jf: Arc<JellyfinService>,
        server_url: String,
        token: String,
        meta: PlaybackReportMeta,
        initial_position_secs: f64,
        handle: tokio::runtime::Handle,
    ) -> Self {
        Self::spawn_watched(
            jf,
            server_url,
            token,
            meta,
            initial_position_secs,
            handle,
            None,
            None,
        )
    }

    /// Like [`Self::spawn`], and `kept` holds on to where the title is until the server has it.
    pub fn spawn_kept(
        jf: Arc<JellyfinService>,
        server_url: String,
        token: String,
        meta: PlaybackReportMeta,
        initial_position_secs: f64,
        kept: Option<Playing>,
    ) -> Self {
        Self::spawn_watched(
            jf,
            server_url,
            token,
            meta,
            initial_position_secs,
            crate::tokio_rt::runtime().handle().clone(),
            None,
            kept,
        )
    }

    /// Like [`Self::spawn_with_handle`], and tells `errors` of what goes wrong, with the id the
    /// server is saved under.
    #[expect(clippy::too_many_arguments)]
    pub(crate) fn spawn_watched(
        jf: Arc<JellyfinService>,
        server_url: String,
        token: String,
        meta: PlaybackReportMeta,
        initial_position_secs: f64,
        handle: tokio::runtime::Handle,
        errors: Option<(String, MemberErrorSink)>,
        kept: Option<Playing>,
    ) -> Self {
        let kept = kept.map(Arc::new);
        let (tx, rx) = mpsc::unbounded_channel();
        let item_id = meta.item_id.clone();
        let shared_token = Arc::from(token.as_str());
        let channel = meta.channel.clone();
        let policy = meta.policy;
        let stop_now = Arc::new(Notify::new());
        let worker = Worker {
            jf,
            server_url,
            token,
            meta,
            errors,
            kept: kept.clone(),
            stop_now: stop_now.clone(),
            waited: false,
            observed: false,
            started: false,
            stopped: false,
        };
        let no_server = worker.server_url.is_empty();
        if no_server {
            handle.spawn(alone(rx));
        } else {
            handle.spawn(worker.run(rx));
        }
        Self {
            no_server,
            tx,
            item_id,
            initial_position_secs: initial_position_secs.max(0.0),
            status: Arc::default(),
            token: shared_token,
            channel,
            policy,
            stop_now,
            kept,
        }
    }

    pub fn item_id(&self) -> &str {
        &self.item_id
    }

    /// The tuner of a Live TV channel; nothing for anything else.
    pub fn channel(&self) -> &ChannelHold {
        &self.channel
    }

    pub fn initial_position_secs(&self) -> f64 {
        self.initial_position_secs
    }

    pub fn is_started(&self) -> bool {
        self.status.lock().is_ok_and(|s| s.started)
    }

    /// It was begun without a server to report to.
    pub fn has_no_server(&self) -> bool {
        self.no_server
    }

    /// The server heard nothing of this playback, because it never got to its first picture.
    pub fn is_untold(&self) -> bool {
        self.policy == ReporterPolicy::FirstFrame && !self.is_started()
    }

    pub fn is_stopped(&self) -> bool {
        self.status.lock().map(|s| s.stopped).unwrap_or(false)
    }

    fn secs_to_ticks(pos_secs: f64) -> i64 {
        if pos_secs.is_finite() {
            (pos_secs.max(0.0) * 10_000_000.0).round() as i64
        } else {
            0
        }
    }

    /// Playback has begun. Only the first call counts.
    pub fn report_start(&self, pos_secs: f64, paused: bool) {
        let should_send = self
            .status
            .lock()
            .map(|mut s| {
                if s.started || s.stopped {
                    false
                } else {
                    s.started = true;
                    true
                }
            })
            .unwrap_or(false);
        if should_send {
            if let Some(kept) = &self.kept {
                kept.at(pos_secs);
            }
            let _ = self.tx.send(Command::Start {
                ticks: Self::secs_to_ticks(pos_secs),
                paused,
            });
        }
    }

    pub fn report_progress(&self, pos_secs: f64, paused: bool, event_name: &'static str) {
        if self.is_stopped() {
            return;
        }
        if let Some(kept) = self.kept_since_start() {
            kept.at(pos_secs);
        }
        let _ = self.tx.send(Command::Progress {
            ticks: Self::secs_to_ticks(pos_secs),
            paused,
            event_name,
            ack: None,
        });
    }

    pub fn report_progress_blocking(&self, pos_secs: f64, paused: bool, timeout: Duration) {
        if self.is_stopped() {
            return;
        }
        if let Some(kept) = self.kept_since_start() {
            kept.at_last(pos_secs);
        }
        let (ack_tx, ack_rx) = oneshot::channel();
        if self
            .tx
            .send(Command::Progress {
                ticks: Self::secs_to_ticks(pos_secs),
                paused,
                event_name: "timeupdate",
                ack: Some(ack_tx),
            })
            .is_err()
        {
            return;
        }
        let _ = crate::tokio_rt::runtime()
            .block_on(async move { tokio::time::timeout(timeout, ack_rx).await });
    }

    fn kept_since_start(&self) -> Option<&Playing> {
        self.kept.as_deref().filter(|_| self.is_started())
    }

    /// The player knows how long the title is.
    pub fn set_duration(&self, secs: f64) {
        if let Some(kept) = &self.kept {
            kept.set_duration(secs);
        }
    }

    /// The player switched tracks by itself. The next report names them.
    pub fn tracks_changed(&self, audio: Option<i32>, subtitle: Option<i32>) {
        let _ = self.tx.send(Command::Tracks { audio, subtitle });
    }

    /// How loud it is, 0 to 100, when known. The next report says so.
    pub fn sound_changed(&self, volume: Option<f64>, muted: bool) {
        let volume = volume.map(|v| v.round().clamp(0.0, 100.0) as i32);
        let _ = self.tx.send(Command::Sound { volume, muted });
    }

    /// Playback goes on with another stream of the same file. The one the server was making is
    /// ended first.
    pub fn rebind(&self, to: Rebind) {
        if let Some(kept) = &self.kept {
            kept.rebind(&to.play_session_id);
        }
        let _ = self.tx.send(Command::Rebind(to));
    }

    /// Sends playback stop and awaits completion. Returns `true` if this call initiated the stop.
    pub fn stop_future(
        &self,
        pos_secs: f64,
    ) -> Option<impl std::future::Future<Output = ()> + Send + 'static> {
        let stopped = self.stop_with(pos_secs, false)?;
        Some(async move {
            stopped.await;
        })
    }

    /// Like [`Self::stop_future`]; `failed` says playback broke off with an error. The answer is
    /// whether the server got it, and has where to go on from.
    pub fn stop_with(
        &self,
        pos_secs: f64,
        failed: bool,
    ) -> Option<impl std::future::Future<Output = bool> + Send + 'static> {
        let should_stop = self
            .status
            .lock()
            .map(|mut s| {
                if s.stopped {
                    false
                } else {
                    s.stopped = true;
                    true
                }
            })
            .unwrap_or(false);
        if !should_stop {
            return None;
        }
        if let Some(kept) = self.kept_since_start() {
            kept.stop(pos_secs);
        }
        let (ack, acked) = oneshot::channel();
        let ticks = Self::secs_to_ticks(pos_secs);
        let over = stop_asked(&self.token);
        let stop = Command::Stop {
            ticks,
            failed,
            ack,
            over,
        };
        if self.tx.send(stop).is_err() {
            if let Some(kept) = self.kept_since_start() {
                kept.wait();
            }
            return None;
        }
        self.stop_now.notify_one();
        Some(async move {
            let answer = tokio::time::timeout(Duration::from_secs(4), acked).await;
            matches!(answer, Ok(Ok(true)))
        })
    }

    pub fn stop_blocking(&self, pos_secs: f64, timeout: Duration) {
        let Some(fut) = self.stop_future(pos_secs) else {
            return;
        };
        let _ = crate::tokio_rt::runtime()
            .block_on(async move { tokio::time::timeout(timeout, fut).await });
    }
}

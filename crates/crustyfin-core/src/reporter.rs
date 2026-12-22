//! Telling the server what is being played, so it can show it, resume it and mark it watched.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};

use crate::jellyfin::JellyfinService;
use crate::library::MemberErrorSink;
use crate::models::LiveStreamInfo;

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
    /// Android: with the first picture. Until then the server hears nothing, so a video that
    /// never started neither shows as playing nor loses its resume point.
    FirstFrame,
}

/// Identifiers tying Start / Progress / Stopped playstate calls to one Jellyfin playback session,
/// and how it is being played.
#[derive(Debug, Clone)]
pub struct PlaybackReportMeta {
    pub item_id: String,
    pub media_source_id: Option<String>,
    pub play_session_id: String,
    /// Set for Live TV. Reporting it with the stop lets the server close the tuner stream.
    pub live_stream_id: Option<String>,
    pub play_method: PlayMethod,
    /// The tracks by Jellyfin stream index, when known. -1: subtitles are off.
    pub audio_stream_index: Option<i32>,
    pub subtitle_stream_index: Option<i32>,
    pub policy: ReporterPolicy,
}

impl PlaybackReportMeta {
    pub fn new(item_id: impl Into<String>, media_source_id: Option<String>) -> Self {
        static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);
        let seq = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        Self {
            item_id: item_id.into(),
            media_source_id: media_source_id.filter(|s| !s.trim().is_empty()),
            play_session_id: format!("cf-{:x}-{:x}", ts, seq),
            live_stream_id: None,
            play_method: PlayMethod::default(),
            audio_stream_index: None,
            subtitle_stream_index: None,
            policy: ReporterPolicy::default(),
        }
    }

    /// Reports for a live stream the server opened, under the play session it opened it in.
    pub fn for_live_stream(item_id: impl Into<String>, live: &LiveStreamInfo) -> Self {
        let mut meta = Self::new(item_id, Some(live.media_source_id.clone()));
        if let Some(ps) = live.play_session_id.clone().filter(|s| !s.is_empty()) {
            meta.play_session_id = ps;
        }
        meta.live_stream_id = live.live_stream_id.clone();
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
    Rebind(Rebind),
    Stop {
        ticks: i64,
        failed: bool,
        ack: oneshot::Sender<()>,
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
}

/// Sends the requests, one after the other.
struct Worker {
    jf: Arc<JellyfinService>,
    server_url: String,
    token: String,
    meta: PlaybackReportMeta,
    /// Told of the errors this server gives, by the id it is saved under.
    errors: Option<(String, MemberErrorSink)>,
    /// Playback was seen to begin.
    observed: bool,
    /// The server knows it began.
    started: bool,
    stopped: bool,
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
                Command::Rebind(to) => {
                    if self.meta.play_session_id != to.play_session_id {
                        self.end_encoding().await;
                    }
                    self.meta.play_session_id = to.play_session_id;
                    self.meta.play_method = to.play_method;
                    self.meta.audio_stream_index = to.audio_stream_index;
                    self.meta.subtitle_stream_index = to.subtitle_stream_index;
                }
                Command::Stop { ticks, failed, ack } => {
                    if !self.stopped {
                        self.stop(ticks, failed).await;
                        self.stopped = true;
                    }
                    let _ = ack.send(());
                }
            }
        }
    }

    /// Whether the server may hear of this playback yet.
    fn may_report(&self) -> bool {
        self.observed || self.meta.policy == ReporterPolicy::DesktopLegacy
    }

    async fn start(&mut self, ticks: i64, paused: bool) {
        let sent = self
            .jf
            .report_playback_start(&self.server_url, &self.meta, ticks, paused, &self.token)
            .await;
        self.started = self.check(sent);
    }

    async fn stop(&mut self, ticks: i64, failed: bool) {
        if !self.may_report() {
            self.end_encoding().await;
            return;
        }
        if !self.started {
            self.start(ticks, false).await;
        }
        let mut sent = self.send_stopped(ticks, failed).await;
        if sent.is_err() && self.meta.policy == ReporterPolicy::DesktopLegacy {
            tokio::time::sleep(Duration::from_millis(200)).await;
            sent = self.send_stopped(ticks, failed).await;
        }
        self.check(sent);
    }

    async fn send_stopped(&self, ticks: i64, failed: bool) -> anyhow::Result<()> {
        self.jf
            .report_playback_stopped(&self.server_url, &self.meta, ticks, failed, &self.token)
            .await
    }

    /// Have the server stop making the stream. A reported stop does that too.
    async fn end_encoding(&self) {
        if self.meta.play_method == PlayMethod::Transcode {
            let session = &self.meta.play_session_id;
            let sent = self
                .jf
                .stop_encoding(&self.server_url, session, &self.token);
            self.check(sent.await);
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
        )
    }

    /// Like [`Self::spawn_with_handle`], and tells `errors` of what goes wrong, with the id the
    /// server is saved under.
    pub(crate) fn spawn_watched(
        jf: Arc<JellyfinService>,
        server_url: String,
        token: String,
        meta: PlaybackReportMeta,
        initial_position_secs: f64,
        handle: tokio::runtime::Handle,
        errors: Option<(String, MemberErrorSink)>,
    ) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let item_id = meta.item_id.clone();
        let worker = Worker {
            jf,
            server_url,
            token,
            meta,
            errors,
            observed: false,
            started: false,
            stopped: false,
        };
        handle.spawn(worker.run(rx));
        Self {
            tx,
            item_id,
            initial_position_secs: initial_position_secs.max(0.0),
            status: Arc::default(),
        }
    }

    pub fn item_id(&self) -> &str {
        &self.item_id
    }

    pub fn initial_position_secs(&self) -> f64 {
        self.initial_position_secs
    }

    pub fn is_started(&self) -> bool {
        self.status.lock().is_ok_and(|s| s.started)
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

    /// The player switched tracks by itself. The next report names them.
    pub fn tracks_changed(&self, audio: Option<i32>, subtitle: Option<i32>) {
        let _ = self.tx.send(Command::Tracks { audio, subtitle });
    }

    /// Playback goes on with another stream of the same file. The one the server was making is
    /// ended first.
    pub fn rebind(&self, to: Rebind) {
        let _ = self.tx.send(Command::Rebind(to));
    }

    /// Sends playback stop and awaits completion. Returns `true` if this call initiated the stop.
    pub fn stop_future(
        &self,
        pos_secs: f64,
    ) -> Option<impl std::future::Future<Output = ()> + Send + 'static> {
        self.stop_with(pos_secs, false)
    }

    /// Like [`Self::stop_future`]; `failed` says playback broke off with an error.
    pub fn stop_with(
        &self,
        pos_secs: f64,
        failed: bool,
    ) -> Option<impl std::future::Future<Output = ()> + Send + 'static> {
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
        let (ack, acked) = oneshot::channel();
        let ticks = Self::secs_to_ticks(pos_secs);
        self.tx.send(Command::Stop { ticks, failed, ack }).ok()?;
        Some(async move {
            let _ = tokio::time::timeout(Duration::from_secs(4), acked).await;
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

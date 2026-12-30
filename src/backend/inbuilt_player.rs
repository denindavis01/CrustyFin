#![allow(dead_code)]

use std::ffi::{CStr, CString, c_char, c_double, c_int, c_ulong, c_void};
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use futures::channel::oneshot;
use libloading::{Library, Symbol};

use super::gl_policy::{self, CopyBackSwitch, GlLog, SwitchAction};
use super::models::SubtitleStyleSettings;
use super::mpv_runner::libmpv_candidates;
use super::lower_quality::{LimitedQuestion, PLAYER_AGENT, StreamInfo, settle_limit, unless_closed};
use super::track_map::{StartTracks, TrackMap};
use crustyfin_core::downloads::LocalFiles;
use crate::i18n::tr;
use super::wake_lock::{WakeLockGuard, wake_mode_for};

// ── libmpv C ABI constants & structs (verified against libmpv v0.42.0 headers) ──

const MPV_FORMAT_STRING: c_int = 1;
const MPV_FORMAT_FLAG: c_int = 3;
const MPV_FORMAT_INT64: c_int = 4;
const MPV_FORMAT_DOUBLE: c_int = 5;

const MPV_EVENT_NONE: c_int = 0;
const MPV_EVENT_SHUTDOWN: c_int = 1;
const MPV_EVENT_LOG_MESSAGE: c_int = 2;
const MPV_EVENT_COMMAND_REPLY: c_int = 5;
const MPV_EVENT_END_FILE: c_int = 7;
const MPV_EVENT_FILE_LOADED: c_int = 8;
const MPV_EVENT_PROPERTY_CHANGE: c_int = 22;

const MPV_END_FILE_REASON_EOF: c_int = 0;
const MPV_END_FILE_REASON_ERROR: c_int = 4;

const MPV_RENDER_PARAM_INVALID: c_int = 0;
const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
const MPV_RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
const MPV_RENDER_PARAM_OPENGL_FBO: c_int = 3;
const MPV_RENDER_PARAM_FLIP_Y: c_int = 4;
#[cfg(target_os = "linux")]
const MPV_RENDER_PARAM_NEXT_FRAME_INFO: c_int = 11;
const MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME: c_int = 12;
const MPV_RENDER_PARAM_DRM_DISPLAY_V2: c_int = 16;
const MPV_RENDER_PARAM_SW_SIZE: c_int = 17;
const MPV_RENDER_PARAM_SW_FORMAT: c_int = 18;
const MPV_RENDER_PARAM_SW_STRIDE: c_int = 19;
const MPV_RENDER_PARAM_SW_POINTER: c_int = 20;
const MPV_RENDER_PARAM_D3D11_INIT_PARAMS: c_int = 21;
const MPV_RENDER_PARAM_D3D11_FBO: c_int = 22;
/// Client API 2.7 (mpv 0.43) and later only.
const MPV_RENDER_PARAM_RENDERER: c_int = 23;

const MPV_RENDER_UPDATE_FRAME: u64 = 1 << 0;

#[repr(C)]
struct MpvD3d11InitParams {
    device: *mut c_void,
}

#[repr(C)]
struct MpvOpenglInitParams {
    get_proc_address: Option<unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void>,
    get_proc_address_ctx: *mut c_void,
}

#[repr(C)]
struct MpvOpenglFbo {
    fbo: c_int,
    w: c_int,
    h: c_int,
    internal_format: c_int,
}

#[repr(C)]
struct MpvOpenglDrmParamsV2 {
    fd: c_int,
    crtc_id: c_int,
    connector_id: c_int,
    atomic_request_ptr: *mut *mut c_void,
    render_fd: c_int,
}

#[repr(C)]
struct MpvD3d11Fbo {
    tex: *mut c_void,
}

#[repr(C)]
struct MpvHandle {
    _private: [u8; 0],
}

#[repr(C)]
struct MpvRenderContext {
    _private: [u8; 0],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MpvRenderParam {
    param_type: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct MpvEvent {
    event_id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *mut c_void,
}

#[repr(C)]
struct MpvEventProperty {
    name: *const c_char,
    format: c_int,
    data: *mut c_void,
}

/// `mpv_render_frame_info`.
#[cfg(target_os = "linux")]
#[repr(C)]
struct MpvRenderFrameInfo {
    flags: u64,
    target_time: i64,
}

#[repr(C)]
struct MpvEventLogMessage {
    prefix: *const c_char,
    level: *const c_char,
    text: *const c_char,
    log_level: c_int,
}

#[repr(C)]
struct MpvEventEndFile {
    reason: c_int,
    error: c_int,
    playlist_entry_id: i64,
    playlist_insert_id: i64,
    playlist_insert_num_entries: c_int,
}

type FnMpvClientApiVersion = unsafe extern "C" fn() -> c_ulong;
type FnMpvErrorString = unsafe extern "C" fn(c_int) -> *const c_char;
type FnMpvFree = unsafe extern "C" fn(*mut c_void);
type FnMpvCreate = unsafe extern "C" fn() -> *mut MpvHandle;
type FnMpvInitialize = unsafe extern "C" fn(*mut MpvHandle) -> c_int;
type FnMpvTerminateDestroy = unsafe extern "C" fn(*mut MpvHandle);
type FnMpvSetOptionString =
    unsafe extern "C" fn(*mut MpvHandle, *const c_char, *const c_char) -> c_int;
type FnMpvCommand = unsafe extern "C" fn(*mut MpvHandle, *const *const c_char) -> c_int;
type FnMpvCommandAsync =
    unsafe extern "C" fn(*mut MpvHandle, u64, *const *const c_char) -> c_int;
type FnMpvSetProperty =
    unsafe extern "C" fn(*mut MpvHandle, *const c_char, c_int, *mut c_void) -> c_int;
type FnMpvSetPropertyString =
    unsafe extern "C" fn(*mut MpvHandle, *const c_char, *const c_char) -> c_int;
type FnMpvGetProperty =
    unsafe extern "C" fn(*mut MpvHandle, *const c_char, c_int, *mut c_void) -> c_int;
type FnMpvGetPropertyString = unsafe extern "C" fn(*mut MpvHandle, *const c_char) -> *mut c_char;
type FnMpvObserveProperty =
    unsafe extern "C" fn(*mut MpvHandle, u64, *const c_char, c_int) -> c_int;
type FnMpvWaitEvent = unsafe extern "C" fn(*mut MpvHandle, c_double) -> *mut MpvEvent;
type FnMpvWakeup = unsafe extern "C" fn(*mut MpvHandle);
type FnMpvRequestLogMessages = unsafe extern "C" fn(*mut MpvHandle, *const c_char) -> c_int;

type MpvRenderUpdateFn = Option<unsafe extern "C" fn(*mut c_void)>;
type FnMpvRenderContextCreate = unsafe extern "C" fn(
    *mut *mut MpvRenderContext,
    *mut MpvHandle,
    *mut MpvRenderParam,
) -> c_int;
type FnMpvRenderContextSetUpdateCallback =
    unsafe extern "C" fn(*mut MpvRenderContext, MpvRenderUpdateFn, *mut c_void);
type FnMpvRenderContextUpdate = unsafe extern "C" fn(*mut MpvRenderContext) -> u64;
#[cfg(target_os = "linux")]
type FnMpvRenderContextGetInfo =
    unsafe extern "C" fn(*mut MpvRenderContext, MpvRenderParam) -> c_int;
#[cfg(target_os = "linux")]
type FnMpvGetTimeUs = unsafe extern "C" fn(*mut MpvHandle) -> i64;
type FnMpvRenderContextRender =
    unsafe extern "C" fn(*mut MpvRenderContext, *mut MpvRenderParam) -> c_int;
type FnMpvRenderContextFree = unsafe extern "C" fn(*mut MpvRenderContext);

struct LibMpvApi {
    _lib: Library,
    client_api_version: FnMpvClientApiVersion,
    error_string: FnMpvErrorString,
    free: FnMpvFree,
    create: FnMpvCreate,
    initialize: FnMpvInitialize,
    terminate_destroy: FnMpvTerminateDestroy,
    set_option_string: FnMpvSetOptionString,
    command: FnMpvCommand,
    command_async: FnMpvCommandAsync,
    set_property: FnMpvSetProperty,
    set_property_string: FnMpvSetPropertyString,
    get_property: FnMpvGetProperty,
    get_property_string: FnMpvGetPropertyString,
    observe_property: FnMpvObserveProperty,
    wait_event: FnMpvWaitEvent,
    wakeup: FnMpvWakeup,
    request_log_messages: FnMpvRequestLogMessages,
    render_context_create: FnMpvRenderContextCreate,
    render_context_set_update_callback: FnMpvRenderContextSetUpdateCallback,
    render_context_update: FnMpvRenderContextUpdate,
    #[cfg(target_os = "linux")]
    render_context_get_info: FnMpvRenderContextGetInfo,
    #[cfg(target_os = "linux")]
    get_time_us: FnMpvGetTimeUs,
    render_context_render: FnMpvRenderContextRender,
    render_context_free: FnMpvRenderContextFree,
}

unsafe impl Send for LibMpvApi {}
unsafe impl Sync for LibMpvApi {}

const LIBMPV_NOT_INSTALLED: &str = "Inbuilt MPV library (libmpv) is not installed. Install it from Settings -> MPV Engine & Hardware.";

/// The first libmpv on this machine that loads, so a broken copy doesn't hide a good one further
/// down the list.
fn load_installed_libmpv() -> Result<Arc<LibMpvApi>> {
    let candidates = libmpv_candidates();
    first_that_loads(
        candidates.iter().map(|(path, _)| path.as_path()),
        LibMpvApi::load,
    )
}

/// Tries `load` on each path in turn and returns the first success. When none load, the error is
/// the first path's: the copy the app prefers, and the one the user would fix.
fn first_that_loads<'a, T>(
    paths: impl IntoIterator<Item = &'a Path>,
    load: impl Fn(&Path) -> Result<T>,
) -> Result<T> {
    let mut first_error = None;
    for path in paths {
        match load(path) {
            Ok(loaded) => return Ok(loaded),
            Err(e) => {
                first_error.get_or_insert(e);
            }
        }
    }
    Err(first_error.unwrap_or_else(|| anyhow!(crate::i18n::tr(LIBMPV_NOT_INSTALLED))))
}

/// Why a library didn't load, on one short line: Windows' OS error, or the first line of dlopen's
/// message without the "dlopen(<path>, <flags>): " it starts with.
fn load_failure_reason(err: &libloading::Error) -> String {
    match std::error::Error::source(err) {
        Some(os_error) => loader_reason(&os_error.to_string()),
        None => loader_reason(&err.to_string()),
    }
}

fn loader_reason(text: &str) -> String {
    const MAX_CHARS: usize = 120;
    let first = text.lines().next().unwrap_or_default().trim();
    let reason = first
        .strip_prefix("dlopen(")
        .and_then(|rest| rest.split_once("): "))
        .map_or(first, |(_, reason)| reason)
        .trim();
    if reason.chars().count() > MAX_CHARS {
        format!("{}…", reason.chars().take(MAX_CHARS).collect::<String>())
    } else {
        reason.to_string()
    }
}

impl LibMpvApi {
    fn load(path: &Path) -> Result<Arc<Self>> {
        unsafe {
            let lib = Library::new(path).map_err(|e| {
                log::warn!("Couldn't load libmpv from {}: {e}", path.display());
                anyhow!(
                    "Couldn't load libmpv from {} ({}). Reinstall it from Settings -> MPV Engine & Hardware.",
                    path.display(),
                    load_failure_reason(&e)
                )
            })?;

            macro_rules! sym {
                ($name:literal, $ty:ty) => {{
                    let s: Symbol<$ty> = lib
                        .get($name)
                        .with_context(|| format!("Missing libmpv symbol {:?}", $name))?;
                    *s
                }};
            }

            Ok(Arc::new(Self {
                client_api_version: sym!(b"mpv_client_api_version\0", FnMpvClientApiVersion),
                error_string: sym!(b"mpv_error_string\0", FnMpvErrorString),
                free: sym!(b"mpv_free\0", FnMpvFree),
                create: sym!(b"mpv_create\0", FnMpvCreate),
                initialize: sym!(b"mpv_initialize\0", FnMpvInitialize),
                terminate_destroy: sym!(b"mpv_terminate_destroy\0", FnMpvTerminateDestroy),
                set_option_string: sym!(b"mpv_set_option_string\0", FnMpvSetOptionString),
                command: sym!(b"mpv_command\0", FnMpvCommand),
                command_async: sym!(b"mpv_command_async\0", FnMpvCommandAsync),
                set_property: sym!(b"mpv_set_property\0", FnMpvSetProperty),
                set_property_string: sym!(b"mpv_set_property_string\0", FnMpvSetPropertyString),
                get_property: sym!(b"mpv_get_property\0", FnMpvGetProperty),
                get_property_string: sym!(b"mpv_get_property_string\0", FnMpvGetPropertyString),
                observe_property: sym!(b"mpv_observe_property\0", FnMpvObserveProperty),
                wait_event: sym!(b"mpv_wait_event\0", FnMpvWaitEvent),
                wakeup: sym!(b"mpv_wakeup\0", FnMpvWakeup),
                request_log_messages: sym!(
                    b"mpv_request_log_messages\0",
                    FnMpvRequestLogMessages
                ),
                render_context_create: sym!(
                    b"mpv_render_context_create\0",
                    FnMpvRenderContextCreate
                ),
                render_context_set_update_callback: sym!(
                    b"mpv_render_context_set_update_callback\0",
                    FnMpvRenderContextSetUpdateCallback
                ),
                render_context_update: sym!(
                    b"mpv_render_context_update\0",
                    FnMpvRenderContextUpdate
                ),
                #[cfg(target_os = "linux")]
                render_context_get_info: sym!(
                    b"mpv_render_context_get_info\0",
                    FnMpvRenderContextGetInfo
                ),
                #[cfg(target_os = "linux")]
                get_time_us: sym!(b"mpv_get_time_us\0", FnMpvGetTimeUs),
                render_context_render: sym!(
                    b"mpv_render_context_render\0",
                    FnMpvRenderContextRender
                ),
                render_context_free: sym!(b"mpv_render_context_free\0", FnMpvRenderContextFree),
                _lib: lib,
            }))
        }
    }

    fn err_msg(&self, code: c_int) -> String {
        unsafe {
            let ptr = (self.error_string)(code);
            if ptr.is_null() {
                format!("error code {}", code)
            } else {
                CStr::from_ptr(ptr).to_string_lossy().into_owned()
            }
        }
    }

    unsafe fn set_opt(&self, mpv: *mut MpvHandle, name: &str, val: &str) -> Result<()> {
        let cname = CString::new(name)?;
        let cval = CString::new(val)?;
        let rc = unsafe { (self.set_option_string)(mpv, cname.as_ptr(), cval.as_ptr()) };
        if rc < 0 {
            bail!("mpv option {}={} failed: {}", name, val, self.err_msg(rc));
        }
        Ok(())
    }

    unsafe fn get_prop_str(&self, mpv: *mut MpvHandle, name: &str) -> Option<String> {
        let cname = CString::new(name).ok()?;
        let ptr = unsafe { (self.get_property_string)(mpv, cname.as_ptr()) };
        if ptr.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { (self.free)(ptr as *mut c_void) };
        Some(s)
    }

    unsafe fn get_prop_i64(&self, mpv: *mut MpvHandle, name: &str) -> Option<i64> {
        let cname = CString::new(name).ok()?;
        let mut out: i64 = 0;
        let rc = unsafe {
            (self.get_property)(
                mpv,
                cname.as_ptr(),
                MPV_FORMAT_INT64,
                (&mut out as *mut i64) as *mut c_void,
            )
        };
        if rc >= 0 { Some(out) } else { None }
    }

    unsafe fn get_prop_flag(&self, mpv: *mut MpvHandle, name: &str) -> Option<bool> {
        let cname = CString::new(name).ok()?;
        let mut out: c_int = 0;
        let rc = unsafe {
            (self.get_property)(
                mpv,
                cname.as_ptr(),
                MPV_FORMAT_FLAG,
                (&mut out as *mut c_int) as *mut c_void,
            )
        };
        if rc >= 0 { Some(out != 0) } else { None }
    }

    unsafe fn get_prop_f64(&self, mpv: *mut MpvHandle, name: &str) -> Option<f64> {
        let cname = CString::new(name).ok()?;
        let mut out: c_double = 0.0;
        let rc = unsafe {
            (self.get_property)(
                mpv,
                cname.as_ptr(),
                MPV_FORMAT_DOUBLE,
                (&mut out as *mut c_double) as *mut c_void,
            )
        };
        if rc >= 0 && out.is_finite() {
            Some(out)
        } else {
            None
        }
    }

    unsafe fn observe(&self, mpv: *mut MpvHandle, userdata: u64, name: &str, fmt: c_int) {
        if let Ok(cname) = CString::new(name) {
            unsafe { (self.observe_property)(mpv, userdata, cname.as_ptr(), fmt) };
        }
    }
}

// ── Public Player Types ───────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerTrack {
    pub id: i64,
    pub track_type: String, // "video", "audio", "sub"
    pub title: Option<String>,
    pub lang: Option<String>,
    pub selected: bool,
    /// Where a track that isn't inside the stream was loaded from.
    pub external_file: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct PlayerStreamStats {
    pub file_format: Option<String>,
    pub file_size_bytes: Option<i64>,
    pub video_codec: Option<String>,
    pub video_format: Option<String>,
    pub video_width: Option<i64>,
    pub video_height: Option<i64>,
    pub video_fps: Option<f64>,
    pub video_bitrate: Option<i64>,
    pub video_primaries: Option<String>,
    pub video_gamma: Option<String>,
    pub video_pixel_fmt: Option<String>,
    pub hwdec_current: Option<String>,
    pub audio_codec: Option<String>,
    pub audio_channels: Option<i64>,
    pub audio_samplerate: Option<i64>,
    pub audio_bitrate: Option<i64>,
    pub cache_fw_bytes: Option<i64>,
    pub dropped_frames: Option<i64>,
    pub decoder_dropped_frames: Option<i64>,
}

/// Which renderer draws a session's video.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RendererKind {
    /// mpv's `sw` render API: every frame drawn on the CPU.
    Software,
    /// mpv's GPU renderer on Direct3D 11 (Windows).
    Direct3D11,
    /// mpv's GPU renderer on OpenGL, read back into memory (Linux).
    OpenGl,
}

/// How the session's renderer is doing, for the stats overlay. Kept apart from `stats`, which
/// each refresh replaces whole.
#[derive(Debug, Clone, Default)]
pub struct RendererStats {
    pub kind: Option<RendererKind>,
    /// The OpenGL driver's name for the GPU.
    pub gl_renderer: Option<String>,
    /// mpv 0.40 and 0.41 leak a GL fence per frame; CrustyFin hands them none.
    pub fence_workaround: bool,
    pub output_size: Option<(u32, u32)>,
    /// Frames mpv rendered.
    pub frames_rendered: u64,
    /// Frames handed to the view.
    pub frames_published: u64,
    /// Frames replaced by a newer one before the view took them.
    pub frames_replaced: u64,
    /// Frames the view took to draw.
    pub frames_taken: u64,
    /// Render plus read-back per frame: the average over the last 2 seconds.
    pub frame_ms_avg: Option<f64>,
    /// The longest since the overlay was opened.
    pub frame_ms_max: Option<f64>,
    /// While the overlay is open, the GPU's render and the read-back apart.
    pub render_ms_avg: Option<f64>,
    pub readback_ms_avg: Option<f64>,
}

/// What the render thread counts, for `RendererStats`.
#[derive(Default)]
struct RenderCounters {
    rendered: AtomicU64,
    published: AtomicU64,
    replaced: AtomicU64,
    taken: AtomicU64,
    out_w: AtomicU32,
    out_h: AtomicU32,
    /// Microseconds; 0 until known.
    frame_us_avg: AtomicU64,
    frame_us_max: AtomicU64,
    render_us_avg: AtomicU64,
    readback_us_avg: AtomicU64,
    /// Frames the GL renderer finished before their time, and after it.
    held: AtomicU64,
    late: AtomicU64,
    /// Set for a session started with `CRUSTYFIN_PLAYER_STATS=1`.
    log: Option<StatsLog>,
}

/// What `CRUSTYFIN_PLAYER_STATS=1` writes to the terminal beside the overlay's numbers: how evenly
/// frames are drawn, how evenly they are shown, and how evenly the window takes them.
#[derive(Default)]
struct StatsLog {
    /// Microseconds, since the last line.
    frame_us_max: AtomicU64,
    /// Finished by the GL renderer, before they wait for their time.
    drawn: Mutex<FrameGaps>,
    published: Mutex<FrameGaps>,
    taken: Mutex<FrameGaps>,
    window: WindowStats,
}

impl StatsLog {
    const EVERY: Duration = Duration::from_secs(5);

    fn from_env() -> Option<Self> {
        std::env::var("CRUSTYFIN_PLAYER_STATS")
            .is_ok_and(|v| v.trim() == "1")
            .then(Self::default)
    }

    /// The numbers since the last call, which start afresh. Holds no title, path or address.
    fn line(&self, s: &PlayerSnapshot, held: u64, late: u64) -> String {
        let or_dash = |v: Option<String>| v.unwrap_or_else(|| "-".into());
        let ms = |v: Option<f64>| or_dash(v.map(|v| format!("{v:.1}")));
        let count = |v: Option<i64>| or_dash(v.map(|v| v.to_string()));
        let gaps = |g: &Mutex<FrameGaps>| g.lock().map(|mut g| g.take()).unwrap_or_default();
        let (r, st) = (&s.renderer, &s.stats);
        format!(
            "Player stats: {} | {} | hwdec {} | {} fps | dropped vo {} dec {} | frame ms avg {} max {:.1} | gpu {} read-back {} | rendered {} taken {} replaced {} | held {held} late {late} | gaps drawn [{}] | gaps shown [{}] | gaps at window [{}] | {}",
            or_dash(r.kind.map(|k| format!("{k:?}"))),
            or_dash(r.output_size.map(|(w, h)| format!("{w}x{h}"))),
            st.hwdec_current.as_deref().unwrap_or("-"),
            or_dash(st.video_fps.map(|f| format!("{f:.3}"))),
            count(st.dropped_frames),
            count(st.decoder_dropped_frames),
            ms(r.frame_ms_avg),
            self.frame_us_max.swap(0, Ordering::Relaxed) as f64 / 1000.0,
            ms(r.render_ms_avg),
            ms(r.readback_ms_avg),
            r.frames_rendered,
            r.frames_taken,
            r.frames_replaced,
            gaps(&self.drawn),
            gaps(&self.published),
            gaps(&self.taken),
            self.window.take(),
        )
    }
}

/// Times to the nearest 5 ms, and how often each came up.
#[derive(Default)]
struct TimeCounts(std::collections::BTreeMap<u64, u32>);

impl TimeCounts {
    fn add(&mut self, time: Duration) {
        let us = time.as_micros() as u64;
        *self.0.entry((us + 2_500) / 5_000 * 5).or_default() += 1;
    }

    /// `35ms x60, 50ms x59`, emptied for the next line.
    fn take(&mut self) -> String {
        let counts = std::mem::take(&mut self.0);
        let parts: Vec<_> = counts.iter().map(|(ms, n)| format!("{ms}ms x{n}")).collect();
        parts.join(", ")
    }
}

/// The time between one frame and the next.
#[derive(Default)]
struct FrameGaps {
    last: Option<Instant>,
    counts: TimeCounts,
}

impl FrameGaps {
    fn frame(&mut self, now: Instant) {
        if let Some(last) = self.last.replace(now) {
            self.counts.add(now.saturating_duration_since(last));
        }
    }

    fn take(&mut self) -> String {
        self.counts.take()
    }
}

/// What the window does with the frames it is handed, for `CRUSTYFIN_PLAYER_STATS=1`: how often it
/// gets to draw, how long a frame waits for that, and how long drawing and presenting take.
#[derive(Default)]
pub struct WindowStats {
    /// Raised by each window that starts reporting: the player and PiP hand the session back and
    /// forth, and only the latest counts.
    watcher: AtomicU64,
    /// The window reporting now; 0 for none.
    window: AtomicU64,
    times: Mutex<WindowTimes>,
}

#[derive(Default)]
struct WindowTimes {
    refreshes: FrameGaps,
    waits: TimeCounts,
    draws: TimeCounts,
    presents: TimeCounts,
    /// The refresh being drawn, whether it took a new frame, and when that frame was painted.
    refreshed_at: Option<Instant>,
    took_frame: bool,
    painted_at: Option<Instant>,
}

impl WindowStats {
    /// A number for a window that isn't reporting yet, to pass to `refreshed`.
    pub fn watch(&self, window_id: u64) -> Option<u64> {
        (self.window.swap(window_id, Ordering::Relaxed) != window_id)
            .then(|| self.watcher.fetch_add(1, Ordering::Relaxed) + 1)
    }

    /// The window can draw now. False once another window has taken over.
    pub fn refreshed(&self, watcher: u64, now: Instant) -> bool {
        if self.watcher.load(Ordering::Relaxed) != watcher {
            return false;
        }
        if let Ok(mut t) = self.times.lock() {
            t.refreshes.frame(now);
            t.refreshed_at = Some(now);
            t.took_frame = false;
            t.painted_at = None;
        }
        true
    }

    fn took_frame(&self, waited: Option<Duration>) {
        if let Ok(mut t) = self.times.lock() {
            if let Some(waited) = waited {
                t.waits.add(waited);
            }
            t.took_frame = true;
        }
    }

    /// The video's picture was handed to the graphics card, which copies it.
    pub fn painted(&self, now: Instant) {
        if let Ok(mut t) = self.times.lock() {
            t.painted_at = Some(now);
        }
    }

    /// The window finished drawing and presenting. Counts only a refresh that took a new frame.
    pub fn presented(&self, now: Instant) {
        if let Ok(mut t) = self.times.lock() {
            let (refreshed, painted) = (t.refreshed_at.take(), t.painted_at.take());
            if std::mem::take(&mut t.took_frame)
                && let (Some(refreshed), Some(painted)) = (refreshed, painted)
            {
                t.draws.add(painted.saturating_duration_since(refreshed));
                t.presents.add(now.saturating_duration_since(painted));
            }
        }
    }

    fn take(&self) -> String {
        let Ok(mut t) = self.times.lock() else {
            return String::new();
        };
        format!(
            "window refreshes [{}] | waits for window [{}] | window draws [{}] | window presents [{}]",
            t.refreshes.take(),
            t.waits.take(),
            t.draws.take(),
            t.presents.take(),
        )
    }
}

impl RenderCounters {
    fn copy_into(&self, r: &mut RendererStats) {
        let ms = |a: &AtomicU64| {
            let us = a.load(Ordering::Relaxed);
            (us > 0).then(|| us as f64 / 1000.0)
        };
        let (w, h) = (self.out_w.load(Ordering::Relaxed), self.out_h.load(Ordering::Relaxed));
        r.output_size = (w > 0 && h > 0).then_some((w, h));
        r.frames_rendered = self.rendered.load(Ordering::Relaxed);
        r.frames_published = self.published.load(Ordering::Relaxed);
        r.frames_replaced = self.replaced.load(Ordering::Relaxed);
        r.frames_taken = self.taken.load(Ordering::Relaxed);
        r.frame_ms_avg = ms(&self.frame_us_avg);
        r.frame_ms_max = ms(&self.frame_us_max);
        r.render_ms_avg = ms(&self.render_us_avg);
        r.readback_ms_avg = ms(&self.readback_us_avg);
    }
}

/// Times frames on a render thread: averages over 2-second windows, and the longest frame since
/// the overlay opened.
struct FrameTimes {
    window_start: Instant,
    sum: Duration,
    frames: u32,
    render_sum: Duration,
    readback_sum: Duration,
    split_frames: u32,
    max: Duration,
    overlay_open: bool,
}

impl FrameTimes {
    const WINDOW: Duration = Duration::from_secs(2);

    fn new() -> Self {
        Self {
            window_start: Instant::now(),
            sum: Duration::ZERO,
            frames: 0,
            render_sum: Duration::ZERO,
            readback_sum: Duration::ZERO,
            split_frames: 0,
            max: Duration::ZERO,
            overlay_open: false,
        }
    }

    /// `split`: the render and the read-back apart, measured only while the overlay is open.
    fn record(
        &mut self,
        total: Duration,
        split: Option<(Duration, Duration)>,
        overlay_open: bool,
        counters: &RenderCounters,
    ) {
        if overlay_open && !self.overlay_open {
            // Opened: the longest frame and the split times start afresh.
            self.max = Duration::ZERO;
            self.render_sum = Duration::ZERO;
            self.readback_sum = Duration::ZERO;
            self.split_frames = 0;
            counters.render_us_avg.store(0, Ordering::Relaxed);
            counters.readback_us_avg.store(0, Ordering::Relaxed);
        }
        self.overlay_open = overlay_open;
        self.max = self.max.max(total);
        counters
            .frame_us_max
            .store(self.max.as_micros() as u64, Ordering::Relaxed);
        if let Some(log) = &counters.log {
            log.frame_us_max.fetch_max(total.as_micros() as u64, Ordering::Relaxed);
        }
        self.sum += total;
        self.frames += 1;
        if let Some((render, readback)) = split {
            self.render_sum += render;
            self.readback_sum += readback;
            self.split_frames += 1;
        }
        if self.window_start.elapsed() < Self::WINDOW {
            return;
        }
        let avg = |sum: Duration, n: u32| if n > 0 { (sum / n).as_micros() as u64 } else { 0 };
        counters
            .frame_us_avg
            .store(avg(self.sum, self.frames), Ordering::Relaxed);
        counters
            .render_us_avg
            .store(avg(self.render_sum, self.split_frames), Ordering::Relaxed);
        counters
            .readback_us_avg
            .store(avg(self.readback_sum, self.split_frames), Ordering::Relaxed);
        let max = self.max;
        *self = Self {
            max,
            overlay_open,
            ..Self::new()
        };
    }
}

/// Hands a rendered frame to the view.
fn publish_frame(
    frame: RawVideoFrame,
    slot: &Mutex<Option<RawVideoFrame>>,
    seq: &FrameSignal,
    counters: &RenderCounters,
) {
    counters.out_w.store(frame.width, Ordering::Relaxed);
    counters.out_h.store(frame.height, Ordering::Relaxed);
    if let Ok(mut slot) = slot.lock()
        && slot.replace(frame).is_some()
    {
        counters.replaced.fetch_add(1, Ordering::Relaxed);
    }
    counters.published.fetch_add(1, Ordering::Relaxed);
    if let Some(log) = &counters.log
        && let Ok(mut gaps) = log.published.lock()
    {
        gaps.frame(Instant::now());
    }
    seq.publish();
}

#[derive(Debug, Clone)]
pub struct PlayerSnapshot {
    pub item_id: String,
    pub title: String,
    pub paused: bool,
    pub buffering: bool,
    pub position_secs: f64,
    /// The position mpv last reported. Seeks write `position_secs` before mpv has moved; this
    /// moves only when mpv does. Starts at the resume point.
    pub confirmed_position_secs: f64,
    pub duration_secs: f64,
    pub cache_duration_secs: f64,
    pub cache_end_secs: f64,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub aid: String,
    pub sid: String,
    /// mpv's `sub-visibility`: false hides the selected subtitle track without turning it off,
    /// so showing it again needs no fresh read of the stream.
    pub sub_visible: bool,
    pub tracks: Vec<PlayerTrack>,
    pub stats: PlayerStreamStats,
    pub file_loaded: bool,
    pub eof_reached: bool,
    pub error: Option<String>,
    /// The video's display aspect ratio (width / height, pixel aspect applied), once mpv knows it.
    pub video_aspect: Option<f64>,
    /// Clockwise rotation from the file's metadata, in degrees. mpv applies it when drawing.
    pub video_rotate: i64,
    /// Something to tell the viewer once, such as why another sound track plays than the one chosen.
    pub notice: Option<String>,
    /// The address of a subtitle file that is shown as soon as it has loaded.
    pub sub_wanted: Option<String>,
    /// The converted stream failed, ended early or stands still: time to go on with the file.
    pub broke_off: bool,
    pub renderer: RendererStats,
}

impl Default for PlayerSnapshot {
    fn default() -> Self {
        Self {
            item_id: String::new(),
            title: String::new(),
            paused: false,
            buffering: false,
            position_secs: 0.0,
            confirmed_position_secs: 0.0,
            duration_secs: 0.0,
            cache_duration_secs: 0.0,
            cache_end_secs: 0.0,
            volume: 100.0,
            muted: false,
            speed: 1.0,
            aid: "auto".into(),
            sid: "no".into(),
            sub_visible: true,
            tracks: Vec::new(),
            stats: PlayerStreamStats::default(),
            file_loaded: false,
            eof_reached: false,
            error: None,
            video_aspect: None,
            video_rotate: 0,
            notice: None,
            sub_wanted: None,
            broke_off: false,
            renderer: RendererStats::default(),
        }
    }
}

impl PlayerSnapshot {
    /// Width / height of the picture as shown, with any 90-degree rotation applied.
    pub fn shown_aspect(&self) -> Option<f64> {
        let aspect = self
            .video_aspect
            .filter(|a| a.is_finite() && *a > 0.01 && *a < 100.0)?;
        Some(if self.video_rotate.rem_euclid(180) == 90 {
            1.0 / aspect
        } else {
            aspect
        })
    }
}

pub struct RawVideoFrame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// A subtitle file the server delivers apart from the video stream (an `.srt` next to the video).
/// mpv only sees the tracks inside the stream, so these are added once the file has loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalSubtitle {
    pub url: String,
    pub title: String,
    pub lang: Option<String>,
    /// The id mpv gives it: external tracks are numbered after the stream's own subtitle tracks.
    pub mpv_track_id: usize,
    /// Show this track when playback starts.
    pub select: bool,
}

/// A sound track stored next to the video as a file of its own, such as a dub saved as an `.mka`.
/// The server never plays it as it is, only streams it apart from the video, and only to an
/// account it may convert for, so it is asked first.
pub struct AudioFile {
    pub url: String,
    pub title: String,
    pub lang: Option<String>,
    /// Whether the server streams it to this account. Runs before the stream is loaded.
    pub ask: futures::future::BoxFuture<'static, bool>,
    /// What plays when it doesn't: the best tracks inside the stream.
    pub otherwise: StartTracks,
    /// Its id when given to mpv on the command line: after the stream's own sound tracks.
    pub command_line_id: usize,
}

/// The sound file to add once the stream is in, and the track to play should it not load.
struct AddedAudio {
    url: String,
    title: String,
    lang: Option<String>,
    otherwise: Option<String>,
}

/// Told when the sound file that was to play doesn't, so that the viewer knows why another plays.
pub fn audio_file_refused() -> String {
    tr("The chosen sound track is a separate file the server won't stream to your account, so another one plays")
        .to_string()
}

/// Has `req` play `tracks` instead of what it was going to.
pub fn play_instead(req: &mut InbuiltPlaybackRequest, tracks: &StartTracks) {
    req.audio_id = tracks.audio_id.clone();
    req.subtitle_id = tracks.subtitle_id.clone();
    req.subtitle_hidden = tracks.subtitle_hidden;
    for sub in &mut req.external_subtitles {
        sub.select = tracks.subtitle_file.as_deref() == Some(sub.url.as_str());
    }
}

pub struct InbuiltPlaybackRequest {
    pub item_id: String,
    pub stream_url: String,
    pub title: String,
    pub start_seconds: Option<u64>,
    pub hwdec: String,
    pub cache_size: String,
    pub audio_passthrough: bool,
    pub token: Option<String>,
    /// The download that plays. `stream_url` is then the path of its video.
    pub local: Option<Arc<LocalFiles>>,
    pub audio_id: Option<String>,
    pub subtitle_id: Option<String>,
    /// Start with the `subtitle_id` track loaded but hidden (mpv's `sub-visibility=no`), so
    /// turning subtitles on later does not make mpv read the stream again for it.
    pub subtitle_hidden: bool,
    pub audio_lang: Option<String>,
    pub subtitle_lang: Option<String>,
    pub subtitle_style: SubtitleStyleSettings,
    /// The font for text subtitles, whatever font they name. `None`: their own.
    pub subtitle_font: Option<String>,
    pub external_subtitles: Vec<ExternalSubtitle>,
    /// The sound file next to the video that plays, if the sound isn't one inside the stream.
    pub audio_file: Option<AudioFile>,
    /// The play session the server is to know this playback by, when the request had to name one
    /// (the sound file is streamed under it). Reports then use it too.
    pub play_session_id: Option<String>,
    pub track_map: TrackMap,
    /// The sound and subtitles it starts with, by the server's numbers.
    pub starts_with: (Option<i32>, Option<i32>),
    /// The lower quality that plays instead of all this, if the server makes it.
    pub limited: Option<LimitedQuestion>,
    pub audio_only: bool,
    pub initial_volume: Option<f64>,
    pub initial_muted: bool,
    pub initial_paused: bool,
    pub initial_speed: Option<f64>,
    /// The film's length, when another player already played it.
    pub initial_duration: f64,
    /// Draw video with OpenGL on the graphics card where that works (Linux only).
    pub gpu_renderer: bool,
}

/// Set once the GPU renderer has failed in this run of the app, so later videos use the software
/// renderer.
static GL_RENDERER_FAILED: AtomicBool = AtomicBool::new(false);

/// Gives up the GPU renderer: for the rest of this run of the app, and then for this session,
/// which pauses and shows why. In that order, so whoever sees the session held also sees the rest.
fn mark_renderer_failed(session: &AtomicBool) {
    GL_RENDERER_FAILED.store(true, Ordering::SeqCst);
    session.store(true, Ordering::SeqCst);
}

/// What the viewer is told when the GPU renderer fails during playback.
pub fn gpu_renderer_failed_message() -> String {
    tr("The GPU renderer stopped working. Start the video again to play it with the software renderer.")
        .to_string()
}

/// Failures the GL tests cause on purpose. Each has its own switch.
#[cfg(all(test, target_os = "linux"))]
mod gl_test_hooks {
    use std::sync::atomic::{AtomicBool, AtomicU64};

    /// Render on Mesa's software EGL device, which needs no graphics card, instead of a render
    /// node. Skips the check that refuses software rendering.
    pub static SOFTWARE_DEVICE: AtomicBool = AtomicBool::new(false);
    /// Fail the test render once the mpv render context exists.
    pub static FAIL_TEST_RENDER: AtomicBool = AtomicBool::new(false);
    /// Set when `FAIL_TEST_RENDER` failed a test render.
    pub static TEST_RENDER_FAILED: AtomicBool = AtomicBool::new(false);
    /// Fail every frame after this many were shown (0: never).
    pub static FAIL_AFTER_FRAMES: AtomicU64 = AtomicU64::new(0);

    pub fn reset() {
        for flag in [&SOFTWARE_DEVICE, &FAIL_TEST_RENDER, &TEST_RENDER_FAILED] {
            flag.store(false, std::sync::atomic::Ordering::SeqCst);
        }
        FAIL_AFTER_FRAMES.store(0, std::sync::atomic::Ordering::SeqCst);
        super::GL_RENDERER_FAILED.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

enum PlayerCmd {
    TogglePause,
    SetPaused(bool),
    SeekAbsolute(f64),
    SeekRelative(f64),
    SetVolume(f64),
    ToggleMute,
    SetMuted(bool),
    SetSpeed(f64),
    /// One frame on (true) or back, pausing.
    FrameStep(bool),
    SetPropertyStr(&'static str, String),
    SetPropertyDouble(&'static str, f64),
    SetSubtitleFont(Option<String>),
    ShowSubtitleFile(ExternalSubtitle),
    RefreshStats,
    Stop,
}

struct SendMpvHandle(*mut MpvHandle);
unsafe impl Send for SendMpvHandle {}

struct SendRenderCtx(*mut MpvRenderContext);
unsafe impl Send for SendRenderCtx {}

struct RenderSignal {
    lock: Mutex<bool>,
    cv: Condvar,
}

impl RenderSignal {
    fn new() -> Self {
        Self {
            lock: Mutex::new(false),
            cv: Condvar::new(),
        }
    }

    fn signal(&self) {
        if let Ok(mut dirty) = self.lock.lock() {
            *dirty = true;
            self.cv.notify_all();
        }
    }
}

unsafe extern "C" fn on_mpv_render_update(ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    let sig = unsafe { &*(ctx as *const RenderSignal) };
    sig.signal();
}

// The handle and the library providing its wakeup function become available
// together. Commands sent before initialization stay queued on the channel.
struct MpvHandleCell(Mutex<Option<(SendMpvHandle, Arc<LibMpvApi>)>>);

/// Counts rendered frames and wakes the view that shows them, so the UI redraws once per
/// video frame instead of polling every display refresh.
pub struct FrameSignal {
    seq: AtomicU64,
    waker: Mutex<Option<futures::channel::mpsc::Sender<()>>>,
}

impl FrameSignal {
    fn new() -> Self {
        Self { seq: AtomicU64::new(0), waker: Mutex::new(None) }
    }

    fn publish(&self) {
        self.seq.fetch_add(1, Ordering::Release);
        if let Ok(mut waker) = self.waker.lock()
            && let Some(tx) = waker.as_mut()
        {
            // Full means a wake is already pending; the view takes the newest frame anyway.
            let _ = tx.try_send(());
        }
    }
}

pub struct InbuiltMpvPlayer {
    snapshot: Arc<Mutex<PlayerSnapshot>>,
    latest_frame: Arc<Mutex<Option<RawVideoFrame>>>,
    frame_seq: Arc<FrameSignal>,
    target_w: Arc<AtomicU32>,
    target_h: Arc<AtomicU32>,
    stats_enabled: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    render_signal: Arc<RenderSignal>,
    mpv_cell: Arc<MpvHandleCell>,
    cmd_tx: Sender<PlayerCmd>,
    ctrl_thread: Mutex<Option<JoinHandle<()>>>,
    stream: Arc<Mutex<Arc<StreamInfo>>>,
    /// Dropped when the player closes, so that it doesn't wait for the server's answers.
    open: Mutex<Option<oneshot::Sender<()>>>,
    /// The GPU renderer failed: the session holds paused at the last position mpv reported.
    renderer_failed: Arc<AtomicBool>,
    counters: Arc<RenderCounters>,
}

pub fn inbuilt_hwdec_option(hwdec: &str) -> String {
    let l = hwdec.trim().to_ascii_lowercase();
    match l.as_str() {
        "" | "auto" | "auto-safe" | "auto-copy" => "auto-copy".to_string(),
        "no" | "off" => "no".to_string(),
        "nvdec" => "nvdec-copy".to_string(),
        "d3d11va" => "d3d11va-copy".to_string(),
        "videotoolbox" => "videotoolbox-copy".to_string(),
        "vaapi" => "vaapi-copy".to_string(),
        "vulkan" => "vulkan-copy".to_string(),
        _ if l.ends_with("-copy") => l,
        _ => "auto-copy".to_string(),
    }
}

/// Hardware decoding mode for the Direct3D 11 GPU renderer backend (`d3d11`).
/// Preserves zero-copy `d3d11va`/`auto-safe` while safely using copyback for CUDA/Vulkan.
pub fn inbuilt_hwdec_option_for_d3d11(hwdec: &str) -> String {
    let l = hwdec.trim().to_ascii_lowercase();
    match l.as_str() {
        "" | "auto" | "auto-safe" => "auto-safe".to_string(),
        "d3d11va" => "d3d11va".to_string(),
        "no" | "off" => "no".to_string(),
        "nvdec" | "nvdec-copy" => "nvdec-copy".to_string(),
        "vulkan" | "vulkan-copy" => "vulkan-copy".to_string(),
        _ => inbuilt_hwdec_option(hwdec),
    }
}

/// Output scalers for the inbuilt player (both render paths).
const SCALER_OPTIONS: &[(&str, &str)] = &[
    ("scale", "spline36"),
    ("cscale", "spline36"),
    ("dscale", "mitchell"),
    ("correct-downscaling", "yes"),
    ("linear-downscaling", "yes"),
    ("sigmoid-upscaling", "yes"),
    ("dither-depth", "auto"),
];

/// Extra quality options for the software render path (used when D3D11 isn't available).
const SW_SCALER_OPTIONS: &[(&str, &str)] = &[
    ("sws-allow-zimg", "yes"),
    ("sws-scaler", "lanczos"),
    ("sws-fast", "no"),
];

/// Sets mpv up for its software renderer: hardware decoders copy each frame back to memory, and
/// libswscale/zimg do the scaling. Also works after `mpv_initialize`, before a file loads.
fn use_software_renderer_options(
    api: &LibMpvApi,
    mpv: *mut MpvHandle,
    resolved_hwdec: &str,
) -> Result<()> {
    unsafe {
        api.set_opt(mpv, "hwdec", &inbuilt_hwdec_option(resolved_hwdec))?;
        for (name, val) in SW_SCALER_OPTIONS {
            let _ = api.set_opt(mpv, name, val);
        }
    }
    Ok(())
}

/// Largest frame the GPU (D3D11) path renders: 4K UHD keeps 1440p/4K/HiDPI displays sharp.
const GPU_RENDER_MAX: (u32, u32) = (3840, 2160);

/// Largest frame the software path renders. Every frame is drawn and copied on the CPU there
/// (always the case on macOS and Linux), so stay at 1080p and let the GPU scale it up.
const SW_RENDER_MAX: (u32, u32) = (1920, 1080);

pub fn clamp_render_dimensions(raw_w: u32, raw_h: u32, max: (u32, u32)) -> (u32, u32) {
    let w = raw_w.max(320);
    let h = raw_h.max(180);
    let scale = (max.0 as f64 / w as f64).min(max.1 as f64 / h as f64).min(1.0);
    let scaled_w = ((w as f64 * scale).round() as u32).max(320);
    let scaled_h = ((h as f64 * scale).round() as u32).max(180);
    // Keep even dimensions without rounding width to 16px so exact viewport aspect ratio is preserved.
    let even_w = (scaled_w & !1).max(320);
    let even_h = (scaled_h & !1).max(180);
    (even_w, even_h)
}

pub fn sw_stride_for_width(w: u32) -> usize {
    ((w as usize) * 4).div_ceil(64) * 64
}

impl InbuiltMpvPlayer {
    pub fn start(req: InbuiltPlaybackRequest) -> Result<Self> {
        Self::start_with_loader(req, load_installed_libmpv)
    }

    fn start_with_loader(
        req: InbuiltPlaybackRequest,
        load: impl FnOnce() -> Result<Arc<LibMpvApi>> + Send + 'static,
    ) -> Result<Self> {
        let is_valid = match &req.local {
            // Nothing a server says names a file: only a download does.
            Some(local) => {
                req.token.is_none()
                    && local.video.is_absolute()
                    && local.video.to_str() == Some(&req.stream_url)
            }
            None => url::Url::parse(&req.stream_url).is_ok_and(|u| {
                matches!(u.scheme(), "http" | "https") && u.host_str().is_some()
            }),
        };
        if req.stream_url.contains('\0') || !is_valid {
            bail!("Refusing invalid playback stream URL");
        }
        let snapshot = Arc::new(Mutex::new(PlayerSnapshot {
            item_id: req.item_id.clone(),
            title: req.title.clone(),
            buffering: true,
            position_secs: req.start_seconds.unwrap_or(0) as f64,
            confirmed_position_secs: req.start_seconds.unwrap_or(0) as f64,
            cache_end_secs: req.start_seconds.unwrap_or(0) as f64,
            aid: req.audio_id.clone().unwrap_or_else(|| "auto".into()),
            sid: req.subtitle_id.clone().unwrap_or_else(|| "no".into()),
            sub_visible: !req.subtitle_hidden,
            paused: req.initial_paused,
            volume: req.initial_volume.map_or(100.0, |volume| volume.clamp(0.0, 100.0)),
            muted: req.initial_muted,
            speed: req.initial_speed.unwrap_or(1.0),
            duration_secs: req.initial_duration,
            ..PlayerSnapshot::default()
        }));
        let stream = Arc::new(Mutex::new(Arc::new(StreamInfo::of(&req))));
        let (open, closed) = oneshot::channel();

        let latest_frame = Arc::new(Mutex::new(None));
        let frame_seq = Arc::new(FrameSignal::new());
        let target_w = Arc::new(AtomicU32::new(1280));
        let target_h = Arc::new(AtomicU32::new(720));
        let stats_enabled = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let render_signal = Arc::new(RenderSignal::new());
        let mpv_cell = Arc::new(MpvHandleCell(Mutex::new(None)));
        let renderer_failed = Arc::new(AtomicBool::new(false));
        let counters = Arc::new(RenderCounters {
            log: StatsLog::from_env(),
            ..RenderCounters::default()
        });

        let (cmd_tx, cmd_rx) = mpsc::channel::<PlayerCmd>();
        let session = SessionShared {
            snapshot: snapshot.clone(),
            latest_frame: latest_frame.clone(),
            frame_seq: frame_seq.clone(),
            target_w: target_w.clone(),
            target_h: target_h.clone(),
            stats_enabled: stats_enabled.clone(),
            stop_flag: stop_flag.clone(),
            render_signal: render_signal.clone(),
            mpv_cell: mpv_cell.clone(),
            renderer_failed: renderer_failed.clone(),
            counters: counters.clone(),
        };
        let snap_t = snapshot.clone();
        let stop_t = stop_flag.clone();
        let stream_t = stream.clone();

        // Linux shows thread names of 15 characters.
        let ctrl_thread = thread::Builder::new()
            .name("cf-mpv-control".into())
            .spawn(move || {
                // Never wait for dynamic linking, GPU setup or loadfile on the
                // UI thread. The player already displays buffering and errors
                // from this snapshot, and reports Start only after FILE_LOADED.
                let result = load().and_then(|api| {
                    if stop_t.load(Ordering::Acquire) {
                        return Ok(());
                    }
                    run_mpv_session(req, api, session, cmd_rx, stream_t.clone(), closed)
                });
                if let Err(err) = result {
                    let converted = stream_t.lock().is_ok_and(|s| s.limit.is_some());
                    if let Ok(mut snap) = snap_t.lock() {
                        snap.buffering = false;
                        if converted {
                            log::warn!("The converted stream didn't start: {err:#}");
                            snap.broke_off = true;
                        } else {
                            snap.error = Some(super::jellyfin::user_facing_error(&err));
                        }
                    }
                    stop_t.store(true, Ordering::Release);
                }
            })
            .context("Failed spawning inbuilt MPV control thread")?;

        Ok(Self {
            snapshot,
            latest_frame,
            frame_seq,
            target_w,
            target_h,
            stats_enabled,
            stop_flag,
            render_signal,
            mpv_cell,
            cmd_tx,
            ctrl_thread: Mutex::new(Some(ctrl_thread)),
            stream,
            open: Mutex::new(Some(open)),
            renderer_failed,
            counters,
        })
    }

    pub fn client_api_version_str(&self) -> String {
        let guard = self.mpv_cell.0.lock().unwrap_or_else(|e| e.into_inner());
        let Some((_, api)) = guard.as_ref() else { return "unavailable".into() };
        let v = unsafe { (api.client_api_version)() };
        format!("{}.{}", v >> 16, v & 0xffff)
    }

    pub fn set_target_size(&self, raw_w: u32, raw_h: u32) {
        let (w, h) = clamp_render_dimensions(raw_w, raw_h, GPU_RENDER_MAX);
        let prev_w = self.target_w.swap(w, Ordering::Relaxed);
        let prev_h = self.target_h.swap(h, Ordering::Relaxed);
        if prev_w != w || prev_h != h {
            self.render_signal.signal();
        }
    }

    pub fn set_stats_enabled(&self, enabled: bool) {
        // The terminal's stats need the same numbers with the overlay closed.
        let enabled = enabled || self.counters.log.is_some();
        let prev = self.stats_enabled.swap(enabled, Ordering::Relaxed);
        if enabled && !prev {
            let _ = self.cmd_tx.send(PlayerCmd::RefreshStats);
        }
    }

    pub fn frame_seq(&self) -> u64 {
        self.frame_seq.seq.load(Ordering::Acquire)
    }

    /// A stream that yields after each newly rendered frame. Only the latest subscriber is
    /// woken: the main player and PiP hand the session back and forth.
    pub fn subscribe_frames(&self) -> futures::channel::mpsc::Receiver<()> {
        let (tx, rx) = futures::channel::mpsc::channel(1);
        if let Ok(mut waker) = self.frame_seq.waker.lock() {
            *waker = Some(tx);
        }
        rx
    }

    pub fn take_latest_frame(&self) -> Option<RawVideoFrame> {
        let frame = self.latest_frame.lock().ok().and_then(|mut g| g.take());
        if frame.is_some() {
            self.counters.taken.fetch_add(1, Ordering::Relaxed);
            if let Some(log) = &self.counters.log {
                let now = Instant::now();
                if let Ok(mut gaps) = log.taken.lock() {
                    gaps.frame(now);
                }
                let shown = log.published.lock().ok().and_then(|gaps| gaps.last);
                log.window.took_frame(shown.map(|at| now.saturating_duration_since(at)));
            }
        }
        frame
    }

    /// Where the window reports its own times, with `CRUSTYFIN_PLAYER_STATS=1`.
    pub fn window_stats(&self) -> Option<&WindowStats> {
        self.counters.log.as_ref().map(|log| &log.window)
    }

    /// Once the GPU renderer has failed, the session is held from the moment the flag is set,
    /// before the control thread gets to it: paused at the last position mpv reported (a seek sent
    /// just before the failure was dropped, and must not reach the server or the resume point),
    /// never at the end (which would start the next episode), with the reason.
    pub fn snapshot(&self) -> PlayerSnapshot {
        self.snapshot
            .lock()
            .map(|g| {
                let mut snap = g.clone();
                if self.renderer_failed.load(Ordering::Acquire) {
                    snap.position_secs = snap.confirmed_position_secs;
                    snap.paused = true;
                    snap.buffering = false;
                    snap.eof_reached = false;
                    // Not the server's doing, on a converted stream either.
                    snap.broke_off = false;
                    if snap.error.is_none() {
                        snap.error = Some(gpu_renderer_failed_message());
                    }
                }
                snap
            })
            .unwrap_or_default()
    }

    pub fn stream(&self) -> Arc<StreamInfo> {
        self.stream.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Nothing can take over from it: say so. Playing on, it would only break off again.
    pub fn give_up(&self, error: String) {
        self.shutdown();
        if let Ok(mut s) = self.snapshot.lock() {
            s.broke_off = false;
            s.error = Some(error);
        }
    }

    /// What there is to tell the viewer, once.
    pub fn take_notice(&self) -> Option<String> {
        self.snapshot.lock().ok().and_then(|mut s| s.notice.take())
    }

    fn send_cmd(&self, cmd: PlayerCmd) {
        let _ = self.cmd_tx.send(cmd);
        if let Ok(guard) = self.mpv_cell.0.lock()
            && let Some((handle, api)) = guard.as_ref() {
                unsafe { (api.wakeup)(handle.0) };
            }
    }

    pub fn toggle_pause(&self) {
        self.send_cmd(PlayerCmd::TogglePause);
    }

    pub fn set_paused(&self, paused: bool) {
        self.send_cmd(PlayerCmd::SetPaused(paused));
    }

    pub fn seek_absolute(&self, secs: f64) {
        let target = secs.max(0.0);
        // Shown at once, unless the session holds after a renderer failure and ignores seeks.
        // Checked under the lock the hold takes to restore the position, so a seek either lands
        // before that or sees the flag.
        if let Ok(mut s) = self.snapshot.lock()
            && !self.renderer_failed.load(Ordering::Acquire)
        {
            s.position_secs = target;
        }
        self.send_cmd(PlayerCmd::SeekAbsolute(target));
    }

    pub fn seek_relative(&self, delta_secs: f64) {
        self.send_cmd(PlayerCmd::SeekRelative(delta_secs));
    }

    pub fn set_volume(&self, volume: f64) {
        let clamped = volume.clamp(0.0, 150.0);
        if let Ok(mut s) = self.snapshot.lock() {
            s.volume = clamped;
        }
        self.send_cmd(PlayerCmd::SetVolume(clamped));
    }

    pub fn toggle_mute(&self) {
        if let Ok(mut s) = self.snapshot.lock() {
            s.muted = !s.muted;
        }
        self.send_cmd(PlayerCmd::ToggleMute);
    }

    pub fn set_muted(&self, muted: bool) {
        if let Ok(mut s) = self.snapshot.lock() {
            s.muted = muted;
        }
        self.send_cmd(PlayerCmd::SetMuted(muted));
    }

    pub fn set_speed(&self, speed: f64) {
        self.send_cmd(PlayerCmd::SetSpeed(speed.clamp(0.25, 4.0)));
    }

    /// Shows the next frame (`forward`) or the one before, and pauses there.
    pub fn frame_step(&self, forward: bool) {
        self.send_cmd(PlayerCmd::FrameStep(forward));
    }

    pub fn set_audio_track(&self, aid: &str) {
        self.send_cmd(PlayerCmd::SetPropertyStr("aid", aid.to_string()));
    }

    /// Shows or hides the selected subtitle track. Unlike switching the track off and on, this
    /// keeps mpv reading it, so it takes effect at once without the stream rebuffering.
    pub fn set_subtitles_visible(&self, visible: bool) {
        // Noted at once, so a second `V` straight after reads the new state rather than the old.
        if let Ok(mut s) = self.snapshot.lock() {
            s.sub_visible = visible;
            if !visible {
                s.sub_wanted = None;
            }
        }
        self.send_cmd(PlayerCmd::SetPropertyStr(
            "sub-visibility",
            if visible { "yes" } else { "no" }.to_string(),
        ));
    }

    pub fn set_subtitle_track(&self, sid: &str) {
        self.send_cmd(PlayerCmd::SetPropertyStr("sid", sid.to_string()));
    }

    /// Shows a subtitle file the server sends beside the stream. It is loaded while the film goes
    /// on: the server may need a while to get one out of a big file.
    pub fn show_subtitle_file(&self, sub: ExternalSubtitle) {
        if let Ok(mut s) = self.snapshot.lock() {
            s.sub_wanted = Some(sub.url.clone());
        }
        self.send_cmd(PlayerCmd::ShowSubtitleFile(sub));
    }

    /// Raises subtitles: mpv's `sub-pos`, where 100 is the normal spot at the bottom and lower
    /// values lift them by that share of the screen height.
    pub fn set_subtitle_position(&self, sub_pos: i64) {
        self.send_cmd(PlayerCmd::SetPropertyDouble("sub-pos", sub_pos.clamp(0, 100) as f64));
    }

    pub fn apply_subtitle_style(&self, style: SubtitleStyleSettings) {
        let (border_style, back_color, border_size, shadow_off) = style.background.mpv_params();
        self.send_cmd(PlayerCmd::SetPropertyDouble("sub-scale", style.size.scale()));
        self.send_cmd(PlayerCmd::SetPropertyStr("sub-color", style.color.mpv_hex().to_string()));
        self.send_cmd(PlayerCmd::SetPropertyStr("sub-border-style", border_style.to_string()));
        self.send_cmd(PlayerCmd::SetPropertyStr("sub-back-color", back_color.to_string()));
        self.send_cmd(PlayerCmd::SetPropertyStr("sub-border-size", border_size.to_string()));
        self.send_cmd(PlayerCmd::SetPropertyStr("sub-shadow-offset", shadow_off.to_string()));
    }

    /// Show text subtitles in `font`, or again in their own.
    pub fn set_subtitle_font(&self, font: Option<String>) {
        self.send_cmd(PlayerCmd::SetSubtitleFont(font));
    }

    pub fn is_stopped(&self) -> bool {
        self.stop_flag.load(Ordering::Acquire)
    }

    pub fn shutdown(&self) {
        let handle = self
            .ctrl_thread
            .lock()
            .ok()
            .and_then(|mut g| g.take());
        if let Some(handle) = handle {
            self.stop_flag.store(true, Ordering::SeqCst);
            drop(self.open.lock().unwrap_or_else(|e| e.into_inner()).take());
            self.send_cmd(PlayerCmd::Stop);
            self.render_signal.signal();
            let _ = handle.join();
        }
    }
}

impl Drop for InbuiltMpvPlayer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(target_os = "windows")]
mod d3d11_backend {
    use super::*;
    use windows::Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::{
                D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_1,
                D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
            },
            Direct3D11::{
                D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION,
                D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11CreateDevice,
                ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
            },
            Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
        },
    };
    use windows::core::Interface;

    pub(super) struct D3d11Renderer {
        pub(super) device: ID3D11Device,
        context: ID3D11DeviceContext,
        rt_tex: Option<ID3D11Texture2D>,
        staging_tex: Option<ID3D11Texture2D>,
        tex_w: u32,
        tex_h: u32,
    }

    // All render_* methods execute exclusively on `cf-mpv-render`.
    unsafe impl Send for D3d11Renderer {}

    impl D3d11Renderer {
        pub(super) fn create() -> Result<Self> {
            let levels = [
                D3D_FEATURE_LEVEL_11_1,
                D3D_FEATURE_LEVEL_11_0,
                D3D_FEATURE_LEVEL_10_1,
            ];
            let mut device: Option<ID3D11Device> = None;
            let mut context: Option<ID3D11DeviceContext> = None;
            let hw_res = unsafe {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
            };
            if hw_res.is_err() {
                device = None;
                context = None;
                unsafe {
                    D3D11CreateDevice(
                        None,
                        D3D_DRIVER_TYPE_WARP,
                        HMODULE::default(),
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                        Some(&levels),
                        D3D11_SDK_VERSION,
                        Some(&mut device),
                        None,
                        Some(&mut context),
                    )
                }
                .context("D3D11CreateDevice failed for both hardware and WARP adapters")?;
            }
            Ok(Self {
                device: device.context("D3D11CreateDevice did not return ID3D11Device")?,
                context: context
                    .context("D3D11CreateDevice did not return ID3D11DeviceContext")?,
                rt_tex: None,
                staging_tex: None,
                tex_w: 0,
                tex_h: 0,
            })
        }

        pub(super) fn device_raw(&self) -> *mut c_void {
            self.device.as_raw()
        }

        fn ensure_textures(&mut self, w: u32, h: u32) -> Result<()> {
            if self.tex_w == w && self.tex_h == h && self.rt_tex.is_some() && self.staging_tex.is_some()
            {
                return Ok(());
            }
            let rt_desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut rt = None;
            unsafe { self.device.CreateTexture2D(&rt_desc, None, Some(&mut rt)) }
                .context("Failed creating D3D11 render target texture")?;

            let st_desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            };
            let mut staging = None;
            unsafe { self.device.CreateTexture2D(&st_desc, None, Some(&mut staging)) }
                .context("Failed creating D3D11 staging readback texture")?;

            self.rt_tex = rt;
            self.staging_tex = staging;
            self.tex_w = w;
            self.tex_h = h;
            Ok(())
        }

        pub(super) fn render_frame(
            &mut self,
            api: &LibMpvApi,
            render_ctx: *mut MpvRenderContext,
            w: u32,
            h: u32,
        ) -> Option<RawVideoFrame> {
            self.ensure_textures(w, h).ok()?;
            let rt_tex = self.rt_tex.as_ref()?;
            let staging_tex = self.staging_tex.as_ref()?;

            let mut fbo = MpvD3d11Fbo {
                tex: rt_tex.as_raw(),
            };
            // Never block inside libmpv: update_callback + GPUI VSync pace presentation.
            let mut block_flag: c_int = 0;
            let mut params = [
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_D3D11_FBO,
                    data: (&mut fbo as *mut MpvD3d11Fbo) as *mut c_void,
                },
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                    data: (&mut block_flag as *mut c_int) as *mut c_void,
                },
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_INVALID,
                    data: ptr::null_mut(),
                },
            ];
            let rc = unsafe { (api.render_context_render)(render_ctx, params.as_mut_ptr()) };
            if rc < 0 {
                return None;
            }

            unsafe { self.context.CopyResource(staging_tex, rt_tex) };
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if unsafe {
                self.context
                    .Map(staging_tex, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            }
            .is_err()
            {
                return None;
            }

            let row_bytes = (w as usize) * 4;
            let total_bytes = row_bytes * (h as usize);
            let mut bgra = Vec::with_capacity(total_bytes);
            let pitch = mapped.RowPitch as usize;
            if pitch >= row_bytes && !mapped.pData.is_null() {
                unsafe {
                    if pitch == row_bytes {
                        ptr::copy_nonoverlapping(
                            mapped.pData as *const u8,
                            bgra.as_mut_ptr(),
                            total_bytes,
                        );
                    } else {
                        for y in 0..(h as usize) {
                            ptr::copy_nonoverlapping(
                                (mapped.pData as *const u8).add(pitch * y),
                                bgra.as_mut_ptr().add(row_bytes * y),
                                row_bytes,
                            );
                        }
                    }
                    bgra.set_len(total_bytes);
                }
            } else {
                bgra.resize(total_bytes, 0);
            }
            unsafe { self.context.Unmap(staging_tex, 0) };

            Some(RawVideoFrame {
                width: w,
                height: h,
                bgra,
            })
        }
    }
}

enum RenderBackend {
    #[cfg(target_os = "windows")]
    D3d11(d3d11_backend::D3d11Renderer),
    Sw,
}

/// What a session shares between the player, its control thread and its render thread.
#[derive(Clone)]
struct SessionShared {
    snapshot: Arc<Mutex<PlayerSnapshot>>,
    latest_frame: Arc<Mutex<Option<RawVideoFrame>>>,
    frame_seq: Arc<FrameSignal>,
    target_w: Arc<AtomicU32>,
    target_h: Arc<AtomicU32>,
    stats_enabled: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    render_signal: Arc<RenderSignal>,
    mpv_cell: Arc<MpvHandleCell>,
    renderer_failed: Arc<AtomicBool>,
    counters: Arc<RenderCounters>,
}

/// Where a session's video goes.
enum VideoOut {
    /// Sound only.
    None,
    /// The control thread owns the render context: mpv's software or Direct3D 11 renderer.
    Owned(*mut MpvRenderContext, RenderBackend),
    /// The OpenGL render thread owns it, and already runs (Linux).
    Gl(gl_backend::GlRunning),
}

/// How starting the OpenGL renderer went.
enum GlStart {
    /// It wasn't wanted or can't run here: the software renderer, as before.
    NotTried,
    Running(gl_backend::GlRunning),
    /// Setup failed and was undone: the software renderer on the same core.
    Failed,
    /// Setup failed and its render context couldn't be freed: the core can't take another.
    Abandoned,
}

/// Waits until mpv has something to render or `stop` is set. False when the render thread should
/// end.
fn wait_for_render_signal(sig: &RenderSignal, stop: &AtomicBool) -> bool {
    let Ok(mut dirty) = sig.lock.lock() else {
        return false;
    };
    while !*dirty && !stop.load(Ordering::Acquire) {
        match sig.cv.wait_timeout(dirty, Duration::from_millis(80)) {
            Ok((g, _)) => dirty = g,
            Err(_) => return false,
        }
    }
    *dirty = false;
    true
}

/// mpv waits 200 ms for a frame to be rendered, then makes it the current frame without flagging
/// it (`flip_page` in vo_libmpv), so a frame that comes while the render thread is busy for that
/// long is never reported, and the last one before a pause or the end would stay undrawn. After a
/// pass of the render loop this long, the next wake redraws what mpv has. Not every wake: mpv
/// also wakes the thread for its own requests, such as the software decoder's buffers.
const MPV_MAY_GIVE_UP_AFTER: Duration = Duration::from_millis(150);

/// How often the stats overlay's numbers refresh while it is open.
const STATS_REFRESH: Duration = Duration::from_millis(750);

/// Leaves a core whose GPU render context can't be freed to idle for the rest of the process.
/// Freeing that context without its GL context current is undefined, and destroying a core with a
/// render context still set aborts. Can't happen by design: nothing makes the context current
/// again after setup.
fn abandon_core(api: &Arc<LibMpvApi>, mpv: *mut MpvHandle) {
    log::error!("Leaving this player's mpv core idle: its GPU render context can't be freed safely");
    unsafe {
        if let Ok(stop) = CString::new("stop") {
            let args = [stop.as_ptr(), ptr::null()];
            (api.command)(mpv, args.as_ptr());
        }
        if let Ok(no) = CString::new("no") {
            (api.request_log_messages)(mpv, no.as_ptr());
        }
    }
    // The core's thread runs libmpv's code until the process ends: libmpv must stay loaded.
    std::mem::forget(api.clone());
}

/// What an `END_FILE` event changes. Once the GPU renderer has failed, the session keeps its error
/// and stays where it is: neither an error end (from the video chain going) nor the end of the
/// file replaces them.
fn apply_end_file(
    s: &mut PlayerSnapshot,
    reason: c_int,
    error: impl FnOnce() -> String,
    renderer_failed: bool,
) {
    s.buffering = false;
    if renderer_failed {
        return;
    }
    if reason == MPV_END_FILE_REASON_EOF {
        s.eof_reached = true;
    } else if reason == MPV_END_FILE_REASON_ERROR {
        s.error = Some(format!("Playback error: {}", error()));
    }
}

/// Pauses the session for good after the GPU renderer failed, back at the last position mpv
/// reported (a seek may have been dropped), and tells the viewer.
fn enter_renderer_hold(api: &LibMpvApi, mpv: *mut MpvHandle, snapshot: &Mutex<PlayerSnapshot>) {
    log::warn!("The GPU renderer failed: holding this video paused");
    let mut yes: c_int = 1;
    if let Ok(cname) = CString::new("pause") {
        unsafe {
            (api.set_property)(
                mpv,
                cname.as_ptr(),
                MPV_FORMAT_FLAG,
                (&mut yes as *mut c_int) as *mut c_void,
            )
        };
    }
    if let Ok(mut s) = snapshot.lock() {
        s.position_secs = s.confirmed_position_secs;
        s.error = Some(gpu_renderer_failed_message());
        s.buffering = false;
        // At once, with the error: mpv's own report follows.
        s.paused = true;
    }
}

fn refresh_renderer_stats(counters: &RenderCounters, snapshot: &Mutex<PlayerSnapshot>) {
    if let Ok(mut s) = snapshot.lock() {
        counters.copy_into(&mut s.renderer);
    }
}

fn run_mpv_session(
    req: InbuiltPlaybackRequest,
    api: Arc<LibMpvApi>,
    shared: SessionShared,
    cmd_rx: mpsc::Receiver<PlayerCmd>,
    stream: Arc<Mutex<Arc<StreamInfo>>>,
    mut closed: oneshot::Receiver<()>,
) -> Result<()> {
    let gl_shared = shared.clone();
    let SessionShared {
        snapshot,
        latest_frame,
        frame_seq,
        target_w,
        target_h,
        stats_enabled,
        stop_flag,
        render_signal,
        mpv_cell,
        renderer_failed,
        counters,
    } = shared;
    let mut req = req;
    let Some(mut watch) = settle_limit(&mut req, &snapshot, &stream, &mut closed) else {
        return Ok(());
    };
    let mut added_audio = settle_audio_file(&mut req, &snapshot, &mut closed);
    if stop_flag.load(Ordering::Acquire) {
        return Ok(());
    }
    let mpv = unsafe { (api.create)() };
    if mpv.is_null() {
        bail!("mpv_create returned null");
    }
    let resolved_hwdec = crate::platform::hwdec::detect().resolve_hwdec(&req.hwdec);
    // Set when the core must never be destroyed (see `abandon_core`).
    let mut abandoned = false;

    let setup_res = (|| -> Result<VideoOut> {
        unsafe {
            #[cfg(target_os = "windows")]
            let d3d11_dev = if req.audio_only {
                None
            } else {
                d3d11_backend::D3d11Renderer::create().ok()
            };
            #[cfg(not(target_os = "windows"))]
            let d3d11_dev: Option<()> = None;

            if req.audio_only {
                api.set_opt(mpv, "vid", "no")?;
                api.set_opt(mpv, "vo", "null")?;
                api.set_opt(mpv, "keep-open", "no")?;
            } else {
                api.set_opt(mpv, "vo", "libmpv")?;
                if d3d11_dev.is_some() {
                    #[cfg(target_os = "windows")]
                    api.set_opt(mpv, "hwdec", &inbuilt_hwdec_option_for_d3d11(resolved_hwdec))?;
                    let _ = api.set_opt(mpv, "fbo-format", "rgba16f");
                } else {
                    // Also where the OpenGL renderer starts from: it changes only what it needs
                    // once it runs, so a session it gives up on is like any software session.
                    use_software_renderer_options(&api, mpv, resolved_hwdec)?;
                }
                for (name, val) in SCALER_OPTIONS {
                    let _ = api.set_opt(mpv, name, val);
                }
                // HDR tone mapping and BT.2020 -> BT.709 gamut mapping. Only mpv's GPU renderers
                // (Direct3D 11, and OpenGL on Linux) use these. The software renderer converts HDR
                // to SDR without tone mapping, so highlights clip (#19).
                let _ = api.set_opt(mpv, "tone-mapping", "auto");
                let _ = api.set_opt(mpv, "gamut-mapping-mode", "auto");
                let _ = api.set_opt(mpv, "hdr-compute-peak", "yes");
                let _ = api.set_opt(mpv, "target-prim", "bt.709");
                let _ = api.set_opt(mpv, "target-trc", "srgb");
                let _ = api.set_opt(mpv, "target-colorspace-hint", "no");
                let _ = api.set_opt(mpv, "background", "color");
                let _ = api.set_opt(mpv, "background-color", "#FF000000");
                api.set_opt(mpv, "keep-open", "yes")?;
            }

            if let Some(vol) = req.initial_volume {
                let clamped = vol.clamp(0.0, 100.0);
                let _ = api.set_opt(mpv, "volume", &format!("{:.1}", clamped));
            }
            if req.initial_muted {
                let _ = api.set_opt(mpv, "mute", "yes");
            }
            if req.initial_paused {
                let _ = api.set_opt(mpv, "pause", "yes");
            }
            if let Some(speed) = req.initial_speed {
                let _ = api.set_opt(mpv, "speed", &speed.to_string());
            }
            if watch.is_on() {
                let _ = api.set_opt(mpv, "user-agent", PLAYER_AGENT);
                // Should it end early, the original goes on, which isn't to be paused then.
                let _ = api.set_opt(mpv, "keep-open-pause", "no");
            }

            api.set_opt(mpv, "osc", "no")?;
            api.set_opt(mpv, "osd-level", "0")?;
            api.set_opt(mpv, "input-default-bindings", "no")?;
            api.set_opt(mpv, "input-vo-keyboard", "no")?;
            api.set_opt(mpv, "terminal", "no")?;
            api.set_opt(mpv, "msg-level", "all=warn")?;
            // Hardening: this embedded instance only ever plays Jellyfin streams. Never run the
            // ytdl hook (it would spawn yt-dlp/youtube-dl from PATH on a load failure), user
            // scripts, mpv.conf or auto-profiles from the user's mpv config dir.
            let _ = api.set_opt(mpv, "ytdl", "no");
            let _ = api.set_opt(mpv, "load-scripts", "no");
            let _ = api.set_opt(mpv, "config", "no");
            let _ = api.set_opt(mpv, "load-auto-profiles", "no");
            api.set_opt(mpv, "cache", "yes")?;
            let cache_mb = req.cache_size.trim();
            if !cache_mb.is_empty() {
                let _ = api.set_opt(mpv, "demuxer-max-bytes", &format!("{}M", cache_mb));
            }
            let _ = api.set_opt(mpv, "demuxer-readahead-secs", "40");
            if req.audio_passthrough {
                let _ = api.set_opt(mpv, "audio-spdif", "ac3,dts,eac3,truehd,dtshd");
            }
            if let Some(sec) = req.start_seconds
                && sec > 0 {
                    let _ = api.set_opt(mpv, "start", &sec.to_string());
                }
            if let Some(aid) = req.audio_id.as_deref()
                && !aid.trim().is_empty() {
                    let _ = api.set_opt(mpv, "aid", aid.trim());
                }
            if let Some(sid) = req.subtitle_id.as_deref()
                && !sid.trim().is_empty() {
                    let _ = api.set_opt(mpv, "sid", sid.trim());
                }
            if req.subtitle_hidden {
                let _ = api.set_opt(mpv, "sub-visibility", "no");
            }
            if let Some(alang) = req.audio_lang.as_deref()
                && !alang.trim().is_empty() {
                    let _ = api.set_opt(mpv, "alang", alang.trim());
                }
            if let Some(slang) = req.subtitle_lang.as_deref()
                && !slang.trim().is_empty() {
                    let _ = api.set_opt(mpv, "slang", slang.trim());
                }
            let (sub_bstyle, sub_back, sub_bsize, sub_shadow) = req.subtitle_style.background.mpv_params();
            let _ = api.set_opt(mpv, "sub-scale", &format!("{:.2}", req.subtitle_style.size.scale()));
            let _ = api.set_opt(mpv, "sub-color", req.subtitle_style.color.mpv_hex());
            let _ = api.set_opt(mpv, "sub-border-style", sub_bstyle);
            let _ = api.set_opt(mpv, "sub-back-color", sub_back);
            let _ = api.set_opt(mpv, "sub-border-size", sub_bsize);
            let _ = api.set_opt(mpv, "sub-shadow-offset", sub_shadow);
            if req.subtitle_font.is_some() {
                set_subtitle_font(req.subtitle_font.as_deref(), |name, value| {
                    api.set_opt(mpv, name, value).is_ok()
                });
            }
            if let Some(tok) = req.token.as_deref()
                && let Some(headers) = build_mpv_http_header_fields(tok) {
                    let _ = api.set_opt(mpv, "http-header-fields", &headers);
                }

            let rc = (api.initialize)(mpv);
            if rc < 0 {
                bail!("mpv_initialize failed: {}", api.err_msg(rc));
            }
            if req.audio_passthrough
                && let Ok(lvl) = CString::new("v") {
                    (api.request_log_messages)(mpv, lvl.as_ptr());
                }

            api.observe(mpv, 1, "time-pos", MPV_FORMAT_DOUBLE);
            api.observe(mpv, 2, "duration", MPV_FORMAT_DOUBLE);
            api.observe(mpv, 3, "pause", MPV_FORMAT_FLAG);
            api.observe(mpv, 4, "volume", MPV_FORMAT_DOUBLE);
            api.observe(mpv, 5, "mute", MPV_FORMAT_FLAG);
            api.observe(mpv, 6, "paused-for-cache", MPV_FORMAT_FLAG);
            api.observe(mpv, 7, "speed", MPV_FORMAT_DOUBLE);
            api.observe(mpv, 8, "aid", MPV_FORMAT_STRING);
            api.observe(mpv, 9, "sid", MPV_FORMAT_STRING);
            api.observe(mpv, 10, "track-list/count", MPV_FORMAT_INT64);
            api.observe(mpv, 11, "demuxer-cache-duration", MPV_FORMAT_DOUBLE);
            api.observe(mpv, 12, "demuxer-cache-time", MPV_FORMAT_DOUBLE);
            api.observe(mpv, 13, "eof-reached", MPV_FORMAT_FLAG);
            api.observe(mpv, 14, "video-params/aspect", MPV_FORMAT_DOUBLE);
            api.observe(mpv, 15, "video-params/rotate", MPV_FORMAT_INT64);
            api.observe(mpv, 16, "sub-visibility", MPV_FORMAT_FLAG);

            if req.audio_only {
                return Ok(VideoOut::None);
            }

            match gl_backend::start(&api, mpv, &req, resolved_hwdec, &gl_shared) {
                GlStart::Running(gl) => return Ok(VideoOut::Gl(gl)),
                GlStart::Abandoned => {
                    abandoned = true;
                    mark_renderer_failed(&renderer_failed);
                    bail!(gpu_renderer_failed_message());
                }
                GlStart::Failed => {
                    if let Err(e) = use_software_renderer_options(&api, mpv, resolved_hwdec) {
                        log::warn!("Couldn't set up decoding for the software renderer: {e:#}");
                    }
                }
                GlStart::NotTried => {}
            }

            #[cfg(target_os = "windows")]
            if let Some(d3d11) = d3d11_dev {
                let api_d3d11 = CString::new("d3d11")?;
                let mut d3d11_init = MpvD3d11InitParams {
                    device: d3d11.device_raw(),
                };
                let mut params = [
                    MpvRenderParam {
                        param_type: MPV_RENDER_PARAM_API_TYPE,
                        data: api_d3d11.as_ptr() as *mut c_void,
                    },
                    MpvRenderParam {
                        param_type: MPV_RENDER_PARAM_D3D11_INIT_PARAMS,
                        data: (&mut d3d11_init as *mut MpvD3d11InitParams) as *mut c_void,
                    },
                    MpvRenderParam {
                        param_type: MPV_RENDER_PARAM_INVALID,
                        data: ptr::null_mut(),
                    },
                ];
                let mut render_ctx: *mut MpvRenderContext = ptr::null_mut();
                let rc_r = (api.render_context_create)(
                    &mut render_ctx,
                    mpv,
                    params.as_mut_ptr(),
                );
                if rc_r >= 0 && !render_ctx.is_null() {
                    log::info!("Video renderer: Direct3D 11");
                    return Ok(VideoOut::Owned(render_ctx, RenderBackend::D3d11(d3d11)));
                }
                // Fall back to the software renderer, which needs each decoded frame copied back
                // from the GPU: the decoder was set up for this renderer instead.
                log::warn!(
                    "mpv's Direct3D 11 renderer failed ({}); using the software renderer",
                    api.err_msg(rc_r)
                );
                if let Err(e) = use_software_renderer_options(&api, mpv, resolved_hwdec) {
                    log::warn!("Couldn't set up decoding for the software renderer: {e:#}");
                }
            }

            let api_sw = CString::new("sw")?;
            let mut params = [
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_API_TYPE,
                    data: api_sw.as_ptr() as *mut c_void,
                },
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_INVALID,
                    data: ptr::null_mut(),
                },
            ];
            let mut render_ctx: *mut MpvRenderContext = ptr::null_mut();
            let rc_r = (api.render_context_create)(
                &mut render_ctx,
                mpv,
                params.as_mut_ptr(),
            );
            if rc_r < 0 || render_ctx.is_null() {
                bail!("mpv_render_context_create failed: {}", api.err_msg(rc_r));
            }
            log::info!("Video renderer: software");
            Ok(VideoOut::Owned(render_ctx, RenderBackend::Sw))
        }
    })();

    let video = match setup_res {
        Ok(video) => video,
        Err(e) => {
            if abandoned {
                abandon_core(&api, mpv);
            } else {
                unsafe { (api.terminate_destroy)(mpv) };
            }
            return Err(e);
        }
    };
    let mut gl: Option<gl_backend::GlRunning> = None;
    let (render_ctx, mut backend) = match video {
        VideoOut::None => (ptr::null_mut(), RenderBackend::Sw),
        VideoOut::Owned(ctx, backend) => (ctx, backend),
        VideoOut::Gl(running) => {
            gl = Some(running);
            (ptr::null_mut(), RenderBackend::Sw)
        }
    };
    let kind = if gl.is_some() {
        Some(RendererKind::OpenGl)
    } else if render_ctx.is_null() {
        None
    } else {
        match backend {
            #[cfg(target_os = "windows")]
            RenderBackend::D3d11(_) => Some(RendererKind::Direct3D11),
            RenderBackend::Sw => Some(RendererKind::Software),
        }
    };
    if let Ok(mut s) = snapshot.lock() {
        s.renderer.kind = kind;
    }

    if let Ok(mut guard) = mpv_cell.0.lock() {
        *guard = Some((SendMpvHandle(mpv), api.clone()));
    }

    // Store callback pointer using Arc::into_raw when a video render context exists. The GL
    // render thread registers its own.
    let cb_ptr: Option<*mut c_void> = if !render_ctx.is_null() {
        let p = Arc::into_raw(render_signal.clone()) as *mut c_void;
        unsafe {
            (api.render_context_set_update_callback)(render_ctx, Some(on_mpv_render_update), p);
        }
        Some(p)
    } else {
        None
    };

    let cleanup_early = |api: &Arc<LibMpvApi>, gl: Option<gl_backend::GlRunning>| {
        if let Ok(mut guard) = mpv_cell.0.lock() {
            *guard = None;
        }
        unsafe {
            if let Some(cb) = cb_ptr {
                (api.render_context_set_update_callback)(render_ctx, None, ptr::null_mut());
                (api.render_context_free)(render_ctx);
                drop(Arc::from_raw(cb as *const RenderSignal));
            }
            match gl.map(|gl| gl.stop(&stop_flag, &render_signal)) {
                Some(stopped) => stopped.finish(api, mpv),
                None => (api.terminate_destroy)(mpv),
            }
        }
    };

    // The user may have closed the player while the renderer was starting.
    if stop_flag.load(Ordering::Acquire) {
        cleanup_early(&api, gl.take());
        return Ok(());
    }

    // Load media URL
    match (CString::new("loadfile"), CString::new(req.stream_url.as_str())) {
        (Ok(cmd), Ok(url)) => {
            let args = [cmd.as_ptr(), url.as_ptr(), ptr::null()];
            let rc = unsafe { (api.command)(mpv, args.as_ptr()) };
            if rc < 0 {
                cleanup_early(&api, gl.take());
                bail!(crate::i18n::trf("Failed loading media stream: {}", &[&api.err_msg(rc)]));
            }
        }
        _ => {
            cleanup_early(&api, gl.take());
            bail!("Stream URL contains invalid NUL byte");
        }
    }

    // Spawn dedicated render worker thread only when rendering video frames.
    let render_thread = if !render_ctx.is_null() {
        let api_r = api.clone();
        let frame_r = latest_frame;
        let seq_r = frame_seq;
        let tw_r = target_w;
        let th_r = target_h;
        let stop_r = stop_flag.clone();
        let sig_r = render_signal.clone();
        let stats_r = stats_enabled.clone();
        let counters_r = counters.clone();
        let send_ctx = SendRenderCtx(render_ctx);

        Some(
            thread::Builder::new()
                .name("cf-mpv-render".into())
                .spawn(move || {
            let ctx = send_ctx;
            let ctx = ctx.0;
            let fmt_c = CString::new("bgra").unwrap();
            let mut last_rendered_size: (u32, u32) = (0, 0);
            let mut has_rendered_any_frame = false;
            let mut sw_scratch: Vec<u8> = Vec::new();
            let mut times = FrameTimes::new();
            let mut catch_up = false;
            loop {
                if !wait_for_render_signal(&sig_r, &stop_r) {
                    break;
                }
                if stop_r.load(Ordering::Acquire) {
                    break;
                }
                let woke = Instant::now();

                let flags = unsafe { (api_r.render_context_update)(ctx) };
                let needs_frame = (flags & MPV_RENDER_UPDATE_FRAME) != 0;
                let w = tw_r.load(Ordering::Acquire).max(320);
                let h = th_r.load(Ordering::Acquire).max(180);
                let (w, h) = if matches!(backend, RenderBackend::Sw) {
                    clamp_render_dimensions(w, h, SW_RENDER_MAX)
                } else {
                    (w, h)
                };
                let size_changed = has_rendered_any_frame && (w, h) != last_rendered_size;
                let redraw = std::mem::take(&mut catch_up) && has_rendered_any_frame;
                if !needs_frame && !size_changed && !redraw {
                    continue;
                }

                let started = Instant::now();
                let rendered = match &mut backend {
                    #[cfg(target_os = "windows")]
                    RenderBackend::D3d11(d3d11) => d3d11.render_frame(&api_r, ctx, w, h),
                    RenderBackend::Sw => {
                        let row_bytes = (w as usize) * 4;
                        let stride = sw_stride_for_width(w);
                        let needed = stride * (h as usize);
                        if sw_scratch.len() != needed {
                            // The last buffer went to the UI with its frame, so each frame needs
                            // a new one. The system zeroes its pages: about 2,000 per 1080p frame.
                            sw_scratch = vec![0u8; needed];
                        }
                        let mut size = [w as c_int, h as c_int];
                        let mut stride_c = stride;
                        let mut block_flag: c_int = 0;
                        let mut params = [
                            MpvRenderParam {
                                param_type: MPV_RENDER_PARAM_SW_SIZE,
                                data: size.as_mut_ptr() as *mut c_void,
                            },
                            MpvRenderParam {
                                param_type: MPV_RENDER_PARAM_SW_FORMAT,
                                data: fmt_c.as_ptr() as *mut c_void,
                            },
                            MpvRenderParam {
                                param_type: MPV_RENDER_PARAM_SW_STRIDE,
                                data: (&mut stride_c as *mut usize) as *mut c_void,
                            },
                            MpvRenderParam {
                                param_type: MPV_RENDER_PARAM_SW_POINTER,
                                data: sw_scratch.as_mut_ptr() as *mut c_void,
                            },
                            MpvRenderParam {
                                param_type: MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                                data: (&mut block_flag as *mut c_int) as *mut c_void,
                            },
                            MpvRenderParam {
                                param_type: MPV_RENDER_PARAM_INVALID,
                                data: ptr::null_mut(),
                            },
                        ];

                        let rc = unsafe { (api_r.render_context_render)(ctx, params.as_mut_ptr()) };
                        if rc >= 0 {
                            let bgra = if stride == row_bytes {
                                // Hand the buffer over instead of copying it; the next frame
                                // allocates a fresh one.
                                std::mem::take(&mut sw_scratch)
                            } else {
                                let mut packed = Vec::with_capacity(row_bytes * (h as usize));
                                for y in 0..(h as usize) {
                                    let src_off = y * stride;
                                    packed.extend_from_slice(&sw_scratch[src_off..src_off + row_bytes]);
                                }
                                packed
                            };
                            Some(RawVideoFrame {
                                width: w,
                                height: h,
                                bgra,
                            })
                        } else {
                            None
                        }
                    }
                };

                if let Some(frame) = rendered {
                    last_rendered_size = (w, h);
                    has_rendered_any_frame = true;
                    counters_r.rendered.fetch_add(1, Ordering::Relaxed);
                    times.record(
                        started.elapsed(),
                        None,
                        stats_r.load(Ordering::Relaxed),
                        &counters_r,
                    );
                    publish_frame(frame, &frame_r, &seq_r, &counters_r);
                }
                catch_up = woke.elapsed() >= MPV_MAY_GIVE_UP_AFTER;
            }
        }),
        )
    } else {
        None
    };

    // Control + event loop on mpv core handle
    // Until when a paused picture is drawn again for subtitles that are on their way, and which.
    let mut redraw_until: Option<(Instant, i64)> = None;
    // The font ASS subtitles are to get before the next track shows.
    let mut ass_font_waits: Option<Option<String>> = None;
    let mut next_redraw = Instant::now();
    let mut next_stats = Instant::now();
    let mut next_stats_line = Instant::now() + StatsLog::EVERY;
    // Keeps the screen awake while this session plays; released when the loop ends.
    let mut wake_lock = WakeLockGuard::new();
    let mut external_subs_added = false;
    let mut loading_subs: Vec<Option<ExternalSubtitle>> = Vec::new();
    // Chosen before there was a film to show them on.
    let mut early_sub: Option<ExternalSubtitle> = None;
    // Only the GL renderer watches mpv's log for frames it fails to show.
    let mut switch = gl.as_ref().map(|gl| CopyBackSwitch::new(gl.zero_copy()));
    let mut held = false;
    while !stop_flag.load(Ordering::Acquire) {
        // A failed GPU renderer (from either thread) holds the session before anything else.
        if !held && renderer_failed.load(Ordering::Acquire) {
            held = true;
            if let Some(switch) = switch.as_mut() {
                switch.give_up();
            }
            enter_renderer_hold(&api, mpv, &snapshot);
        }
        if let Some(sw) = switch.as_mut()
            && sw.waiting_for_decoder()
        {
            let current = unsafe { api.get_prop_str(mpv, "hwdec-current") };
            let stalled = snapshot.lock().map(|s| s.paused || s.buffering).unwrap_or(false);
            if sw.on_decoder(current.as_deref(), stalled, Instant::now()) == SwitchAction::Fatal {
                log::error!("mpv named no decoder within 5 s of switching to copy-back");
                mark_renderer_failed(&renderer_failed);
                render_signal.signal();
                continue;
            }
        }
        if let Ok(mut s) = snapshot.lock() {
            if watch.stalled(&s, Instant::now()) {
                s.broke_off = true;
            }
            wake_lock.set(wake_mode_for(
                s.file_loaded,
                s.paused,
                s.eof_reached,
                s.error.is_some(),
                req.audio_only,
            ));
        }
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                PlayerCmd::Stop => {
                    stop_flag.store(true, Ordering::SeqCst);
                    break;
                }
                // Held after a renderer failure: nothing may unpause or move it. (A forward frame
                // step unpauses while a video chain exists.)
                PlayerCmd::TogglePause
                | PlayerCmd::SetPaused(false)
                | PlayerCmd::FrameStep(_)
                | PlayerCmd::SeekAbsolute(_)
                | PlayerCmd::SeekRelative(_)
                    if renderer_failed.load(Ordering::Acquire) => {}
                PlayerCmd::TogglePause => {
                    let cur = unsafe { api.get_prop_flag(mpv, "pause") }.unwrap_or(false);
                    let mut next: c_int = if cur { 0 } else { 1 };
                    if let Ok(cname) = CString::new("pause") {
                        unsafe {
                            (api.set_property)(
                                mpv,
                                cname.as_ptr(),
                                MPV_FORMAT_FLAG,
                                (&mut next as *mut c_int) as *mut c_void,
                            )
                        };
                    }
                }
                PlayerCmd::SetPaused(p) => {
                    let mut v: c_int = if p { 1 } else { 0 };
                    if let Ok(cname) = CString::new("pause") {
                        unsafe {
                            (api.set_property)(
                                mpv,
                                cname.as_ptr(),
                                MPV_FORMAT_FLAG,
                                (&mut v as *mut c_int) as *mut c_void,
                            )
                        };
                    }
                }
                PlayerCmd::SeekAbsolute(secs) => {
                    if let (Ok(c), Ok(t), Ok(m)) = (
                        CString::new("seek"),
                        CString::new(format!("{:.3}", secs)),
                        CString::new("absolute"),
                    ) {
                        let args = [c.as_ptr(), t.as_ptr(), m.as_ptr(), ptr::null()];
                        unsafe { (api.command)(mpv, args.as_ptr()) };
                    }
                }
                PlayerCmd::FrameStep(forward) => {
                    let name = if forward { "frame-step" } else { "frame-back-step" };
                    if let Ok(c) = CString::new(name) {
                        let args = [c.as_ptr(), ptr::null()];
                        unsafe { (api.command)(mpv, args.as_ptr()) };
                    }
                }
                PlayerCmd::SeekRelative(delta) => {
                    // Exact: a plain relative seek lands on a keyframe, which in some files is
                    // 10 s or more from where "10 seconds on" should be.
                    if let (Ok(c), Ok(t), Ok(m)) = (
                        CString::new("seek"),
                        CString::new(format!("{:.3}", delta)),
                        CString::new("relative+exact"),
                    ) {
                        let args = [c.as_ptr(), t.as_ptr(), m.as_ptr(), ptr::null()];
                        unsafe { (api.command)(mpv, args.as_ptr()) };
                    }
                }
                PlayerCmd::SetVolume(vol) => {
                    let mut v: c_double = vol;
                    if let Ok(cname) = CString::new("volume") {
                        unsafe {
                            (api.set_property)(
                                mpv,
                                cname.as_ptr(),
                                MPV_FORMAT_DOUBLE,
                                (&mut v as *mut c_double) as *mut c_void,
                            )
                        };
                    }
                }
                PlayerCmd::ToggleMute => {
                    let cur = unsafe { api.get_prop_flag(mpv, "mute") }.unwrap_or(false);
                    let mut next: c_int = if cur { 0 } else { 1 };
                    if let Ok(cname) = CString::new("mute") {
                        unsafe {
                            (api.set_property)(
                                mpv,
                                cname.as_ptr(),
                                MPV_FORMAT_FLAG,
                                (&mut next as *mut c_int) as *mut c_void,
                            )
                        };
                    }
                }
                PlayerCmd::SetMuted(muted) => {
                    let mut next: c_int = if muted { 1 } else { 0 };
                    if let Ok(cname) = CString::new("mute") {
                        unsafe {
                            (api.set_property)(
                                mpv,
                                cname.as_ptr(),
                                MPV_FORMAT_FLAG,
                                (&mut next as *mut c_int) as *mut c_void,
                            )
                        };
                    }
                }
                PlayerCmd::SetSpeed(spd) => {
                    let mut v: c_double = spd;
                    if let Ok(cname) = CString::new("speed") {
                        unsafe {
                            (api.set_property)(
                                mpv,
                                cname.as_ptr(),
                                MPV_FORMAT_DOUBLE,
                                (&mut v as *mut c_double) as *mut c_void,
                            )
                        };
                    }
                }
                PlayerCmd::SetPropertyStr(prop, val) => {
                    if prop == "sid" {
                        give_ass_font_to(&api, mpv, &val, &mut ass_font_waits);
                    }
                    if let (Ok(cp), Ok(cv)) = (CString::new(prop), CString::new(val)) {
                        unsafe { (api.set_property_string)(mpv, cp.as_ptr(), cv.as_ptr()) };
                    }
                    if prop == "aid" || prop == "sid" {
                        refresh_tracks(&api, mpv, &snapshot);
                        refresh_stream_stats(&api, mpv, &snapshot);
                    }
                }
                PlayerCmd::SetSubtitleFont(font) => {
                    let shown = shown_subtitle(&api, mpv);
                    // For new ASS styles mpv starts any text track over and keeps only the last line
                    // it read. Choosing the track again brings back the others that are on screen.
                    // Plain text shows its new font without that, so the styles wait for a new track.
                    set_plain_font(font.as_deref(), |name, value| set_text(&api, mpv, name, value));
                    ass_font_waits = Some(font);
                    match shown {
                        Some((sid, true)) => {
                            give_ass_font(&api, mpv, &mut ass_font_waits);
                            set_text(&api, mpv, "sid", "no");
                            set_text(&api, mpv, "sid", &sid.to_string());
                            redraw_until = Some((Instant::now() + SUBTITLE_REDRAWS, sid));
                        }
                        Some((_, false)) => {}
                        None => give_ass_font(&api, mpv, &mut ass_font_waits),
                    }
                }
                PlayerCmd::SetPropertyDouble(prop, val) => {
                    let mut v: c_double = val;
                    if let Ok(cp) = CString::new(prop) {
                        unsafe {
                            (api.set_property)(
                                mpv,
                                cp.as_ptr(),
                                MPV_FORMAT_DOUBLE,
                                (&mut v as *mut c_double) as *mut c_void,
                            )
                        };
                    }
                }
                PlayerCmd::ShowSubtitleFile(sub) => {
                    if snapshot.lock().is_ok_and(|s| s.file_loaded) {
                        show_subtitle_file(&api, mpv, sub, &snapshot, &mut loading_subs, &mut ass_font_waits);
                    } else {
                        early_sub = Some(sub);
                    }
                }
                PlayerCmd::RefreshStats => {
                    refresh_stream_stats(&api, mpv, &snapshot);
                    refresh_renderer_stats(&counters, &snapshot);
                }
            }
        }

        if stop_flag.load(Ordering::Acquire) {
            break;
        }

        let ev_ptr = unsafe { (api.wait_event)(mpv, 0.25) };
        if let Some((until, sid)) = redraw_until
            && Instant::now() >= next_redraw
        {
            next_redraw = Instant::now() + Duration::from_millis(200);
            if snapshot.lock().is_ok_and(|s| s.paused)
                && shown_subtitle(&api, mpv).is_some_and(|(id, _)| id == sid)
            {
                redraw_paused(&api, mpv);
            }
            redraw_until = redraw_until.filter(|_| Instant::now() < until);
            if redraw_until.is_none() {
                set_text(&api, mpv, "osd-scale", "1.0");
            }
        }
        // On a clock: a steady stream of events (time-pos alone changes every frame) would
        // otherwise hold back a refresh that waits for a quiet moment.
        if stats_enabled.load(Ordering::Acquire) && Instant::now() >= next_stats {
            refresh_stream_stats(&api, mpv, &snapshot);
            refresh_renderer_stats(&counters, &snapshot);
            next_stats = Instant::now() + STATS_REFRESH;
        }
        if let Some(log) = &counters.log
            && Instant::now() >= next_stats_line
        {
            next_stats_line = Instant::now() + StatsLog::EVERY;
            let line = snapshot.lock().ok().map(|s| {
                let (held, late) = (&counters.held, &counters.late);
                let line = log.line(&s, held.load(Ordering::Relaxed), late.load(Ordering::Relaxed));
                (s.file_loaded && !s.paused, line)
            });
            if let Some((true, line)) = line {
                log::info!("{line}");
            }
        }
        if ev_ptr.is_null() {
            continue;
        }
        let ev = unsafe { &*ev_ptr };
        match ev.event_id {
            MPV_EVENT_LOG_MESSAGE => {
                if !ev.data.is_null() {
                    let lm = unsafe { &*(ev.data as *const MpvEventLogMessage) };
                    if !lm.text.is_null() {
                        let txt = unsafe { CStr::from_ptr(lm.text) }.to_string_lossy();
                        #[cfg(test)]
                        if !lm.prefix.is_null() {
                            let prefix = unsafe { CStr::from_ptr(lm.prefix) }.to_string_lossy();
                            eprintln!("mpv {mpv:?} [{prefix}] {}: {}", lm.log_level, txt.trim_end());
                        }
                        if is_spdif_pcm_fallback_log(&txt) {
                            recover_pcm_audio_after_spdif_fallback(&api, mpv);
                        }
                        if let Some(sw) = switch.as_mut() {
                            let prefix = if lm.prefix.is_null() {
                                Default::default()
                            } else {
                                unsafe { CStr::from_ptr(lm.prefix) }.to_string_lossy()
                            };
                            // Never logged as it is: it can hold the stream's URL.
                            match gl_policy::classify_gl_log(&prefix, lm.log_level, &txt) {
                                GlLog::Overflow => {
                                    log::warn!("libmpv dropped log messages the GPU renderer watches")
                                }
                                kind => match sw.on_log(kind, Instant::now()) {
                                    SwitchAction::Nothing => {}
                                    SwitchAction::UseCopyBack => {
                                        let set = match (CString::new("hwdec"), CString::new("vaapi-copy")) {
                                            (Ok(cp), Ok(cv)) => {
                                                let rc = unsafe {
                                                    (api.set_property_string)(mpv, cp.as_ptr(), cv.as_ptr())
                                                };
                                                rc >= 0
                                            }
                                            _ => false,
                                        };
                                        if set {
                                            log::warn!(
                                                "The GPU renderer couldn't show VAAPI frames directly: copying them back from now on"
                                            );
                                        } else {
                                            log::error!("Couldn't switch the GPU renderer to copy-back decoding");
                                            sw.give_up();
                                            mark_renderer_failed(&renderer_failed);
                                            render_signal.signal();
                                        }
                                    }
                                    SwitchAction::Fatal => {
                                        log::error!(
                                            "The GPU renderer can't show this video ({})",
                                            if kind == GlLog::ShaderFailure {
                                                "a shader failed"
                                            } else {
                                                "frames still fail after copy-back"
                                            }
                                        );
                                        mark_renderer_failed(&renderer_failed);
                                        render_signal.signal();
                                    }
                                },
                            }
                        }
                    }
                }
            }
            MPV_EVENT_NONE => {}
            MPV_EVENT_SHUTDOWN => {
                stop_flag.store(true, Ordering::SeqCst);
                break;
            }
            MPV_EVENT_FILE_LOADED => {
                if let Ok(mut s) = snapshot.lock() {
                    s.file_loaded = true;
                    s.buffering = false;
                }
                if let Some(audio) = added_audio.take() {
                    add_audio_file(&api, mpv, &audio, &snapshot);
                }
                if !external_subs_added {
                    external_subs_added = true;
                    add_external_subtitles(&api, mpv, &req.external_subtitles);
                }
                refresh_tracks(&api, mpv, &snapshot);
                refresh_stream_stats(&api, mpv, &snapshot);
                let info = stream.lock().map(|s| s.clone()).unwrap_or_default();
                let first = || info.starts_with.1.and_then(|i| info.subtitle_file(i));
                if info.limit.is_some()
                    && let Some(sub) = early_sub.take().or_else(first)
                {
                    // Not if something else was chosen, or none, while the film was loading.
                    let wanted = snapshot.lock().is_ok_and(|s| s.sub_wanted.as_ref() == Some(&sub.url));
                    if wanted {
                        show_subtitle_file(&api, mpv, sub, &snapshot, &mut loading_subs, &mut ass_font_waits);
                    }
                }
            }
            MPV_EVENT_COMMAND_REPLY => {
                let place = usize::try_from(ev.reply_userdata).ok();
                let loaded = place.and_then(|p| loading_subs.get_mut(p)).and_then(Option::take);
                if let Some(sub) = loaded {
                    refresh_tracks(&api, mpv, &snapshot);
                    let wanted = snapshot.lock().is_ok_and(|s| s.sub_wanted.as_ref() == Some(&sub.url));
                    if wanted
                        && !(ev.error >= 0 && show_loaded_subtitle(&api, mpv, &sub.url, &snapshot, &mut ass_font_waits))
                        && let Ok(mut s) = snapshot.lock()
                    {
                        s.sub_wanted = None;
                        s.notice = Some(tr("The subtitles didn't load").to_string());
                    }
                }
            }
            MPV_EVENT_END_FILE => {
                if !ev.data.is_null() {
                    let end = unsafe { &*(ev.data as *const MpvEventEndFile) };
                    let failed = renderer_failed.load(Ordering::Acquire);
                    if let Ok(mut s) = snapshot.lock() {
                        let broke_off = match end.reason {
                            MPV_END_FILE_REASON_EOF => watch.ended_early(&s),
                            MPV_END_FILE_REASON_ERROR => watch.is_on(),
                            _ => false,
                        };
                        if broke_off && !failed {
                            s.buffering = false;
                            s.broke_off = true;
                        } else {
                            apply_end_file(&mut s, end.reason, || api.err_msg(end.error), failed);
                        }
                    }
                }
            }
            MPV_EVENT_PROPERTY_CHANGE => {
                if ev.data.is_null() {
                    continue;
                }
                let prop = unsafe { &*(ev.data as *const MpvEventProperty) };
                if prop.data.is_null() {
                    continue;
                }
                match ev.reply_userdata {
                    1 if prop.format == MPV_FORMAT_DOUBLE => {
                        let val = unsafe { *(prop.data as *const c_double) };
                        if val.is_finite()
                            && let Ok(mut s) = snapshot.lock()
                            && watch.is_there(val, &s) {
                                s.position_secs = val.max(0.0);
                                s.confirmed_position_secs = s.position_secs;
                            }
                    }
                    2 if prop.format == MPV_FORMAT_DOUBLE => {
                        let val = unsafe { *(prop.data as *const c_double) };
                        if val.is_finite()
                            && let Ok(mut s) = snapshot.lock() {
                                s.duration_secs = watch.length(val.max(0.0));
                            }
                    }
                    3 if prop.format == MPV_FORMAT_FLAG => {
                        let val = unsafe { *(prop.data as *const c_int) } != 0;
                        if let Ok(mut s) = snapshot.lock() {
                            s.paused = val;
                        }
                    }
                    4 if prop.format == MPV_FORMAT_DOUBLE => {
                        let val = unsafe { *(prop.data as *const c_double) };
                        if val.is_finite()
                            && let Ok(mut s) = snapshot.lock() {
                                s.volume = val;
                            }
                    }
                    5 if prop.format == MPV_FORMAT_FLAG => {
                        let val = unsafe { *(prop.data as *const c_int) } != 0;
                        if let Ok(mut s) = snapshot.lock() {
                            s.muted = val;
                        }
                    }
                    // Held after a renderer failure: never buffering again.
                    6 if prop.format == MPV_FORMAT_FLAG
                        && !renderer_failed.load(Ordering::Acquire) =>
                    {
                        let val = unsafe { *(prop.data as *const c_int) } != 0;
                        if let Ok(mut s) = snapshot.lock() {
                            s.buffering = val;
                        }
                    }
                    7 if prop.format == MPV_FORMAT_DOUBLE => {
                        let val = unsafe { *(prop.data as *const c_double) };
                        if val.is_finite()
                            && let Ok(mut s) = snapshot.lock() {
                                s.speed = val;
                            }
                    }
                    8 if prop.format == MPV_FORMAT_STRING => {
                        let cptr = unsafe { *(prop.data as *const *const c_char) };
                        if !cptr.is_null() {
                            let val = unsafe { CStr::from_ptr(cptr) }
                                .to_string_lossy()
                                .into_owned();
                            if let Ok(mut s) = snapshot.lock() {
                                s.aid = val;
                            }
                        }
                    }
                    9 if prop.format == MPV_FORMAT_STRING => {
                        let cptr = unsafe { *(prop.data as *const *const c_char) };
                        if !cptr.is_null() {
                            let val = unsafe { CStr::from_ptr(cptr) }
                                .to_string_lossy()
                                .into_owned();
                            if let Ok(mut s) = snapshot.lock() {
                                s.sid = val;
                            }
                        }
                    }
                    10 if prop.format == MPV_FORMAT_INT64 => {
                        refresh_tracks(&api, mpv, &snapshot);
                    }
                    11 if prop.format == MPV_FORMAT_DOUBLE => {
                        let val = unsafe { *(prop.data as *const c_double) };
                        if val.is_finite()
                            && let Ok(mut s) = snapshot.lock() {
                                s.cache_duration_secs = val.max(0.0);
                                let computed_end = s.position_secs + s.cache_duration_secs;
                                if s.cache_end_secs < computed_end {
                                    s.cache_end_secs = computed_end;
                                }
                            }
                    }
                    12 if prop.format == MPV_FORMAT_DOUBLE => {
                        let val = unsafe { *(prop.data as *const c_double) };
                        if val.is_finite() {
                            watch.loaded_secs = val;
                        }
                        if val.is_finite()
                            && let Ok(mut s) = snapshot.lock() {
                                s.cache_end_secs = val.max(s.position_secs);
                            }
                    }
                    // Held after a renderer failure: the end of the file would close the player
                    // or start the next episode over the error.
                    13 if prop.format == MPV_FORMAT_FLAG
                        && !renderer_failed.load(Ordering::Acquire) =>
                    {
                        let val = unsafe { *(prop.data as *const c_int) } != 0;
                        if val
                            && let Ok(mut s) = snapshot.lock()
                                && s.file_loaded {
                                    if watch.ended_early(&s) {
                                        s.broke_off = true;
                                    } else {
                                        s.eof_reached = true;
                                    }
                                }
                    }
                    14 if prop.format == MPV_FORMAT_DOUBLE => {
                        let val = unsafe { *(prop.data as *const c_double) };
                        if val.is_finite()
                            && val > 0.0
                            && let Ok(mut s) = snapshot.lock()
                        {
                            s.video_aspect = Some(val);
                        }
                    }
                    16 if prop.format == MPV_FORMAT_FLAG => {
                        let val = unsafe { *(prop.data as *const c_int) } != 0;
                        if let Ok(mut s) = snapshot.lock() {
                            s.sub_visible = val;
                        }
                    }
                    15 if prop.format == MPV_FORMAT_INT64 => {
                        let val = unsafe { *(prop.data as *const i64) };
                        if let Ok(mut s) = snapshot.lock() {
                            s.video_rotate = val;
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    drop(wake_lock);

    // Strict shutdown sequence per libmpv render.h:
    // 1. Clear wakeup handle pointer so external threads stop calling mpv_wakeup
    if let Ok(mut guard) = mpv_cell.0.lock() {
        *guard = None;
    }
    // 2. Unset render update callback & signal + join render thread BEFORE freeing render_ctx
    if cb_ptr.is_some() {
        unsafe {
            (api.render_context_set_update_callback)(render_ctx, None, ptr::null_mut());
        }
    }
    stop_flag.store(true, Ordering::SeqCst);
    render_signal.signal();
    if let Some(Ok(jh)) = render_thread {
        let _ = jh.join();
    }
    // The GL render thread frees its own render context on the way out.
    let gl_stopped = gl.take().map(|gl| gl.stop(&stop_flag, &render_signal));
    // 3. Free render context BEFORE mpv core destroy, then reclaim callback Arc cleanly.
    unsafe {
        if !render_ctx.is_null() {
            (api.render_context_free)(render_ctx);
        }
        match gl_stopped {
            Some(stopped) => stopped.finish(&api, mpv),
            None => (api.terminate_destroy)(mpv),
        }
        if let Some(cb) = cb_ptr {
            drop(Arc::from_raw(cb as *const RenderSignal));
        }
    }
    Ok(())
}

/// The OpenGL renderer exists only on Linux.
#[cfg(not(target_os = "linux"))]
mod gl_backend {
    use super::*;

    /// Never made off Linux.
    pub(super) enum GlRunning {}

    pub(super) enum GlStopped {}

    impl GlRunning {
        pub(super) fn zero_copy(&self) -> bool {
            match *self {}
        }

        pub(super) fn stop(self, _stop_flag: &AtomicBool, _sig: &RenderSignal) -> GlStopped {
            match self {}
        }
    }

    impl GlStopped {
        pub(super) unsafe fn finish(self, _api: &Arc<LibMpvApi>, _mpv: *mut MpvHandle) {
            match self {}
        }
    }

    pub(super) unsafe fn start(
        _api: &Arc<LibMpvApi>,
        _mpv: *mut MpvHandle,
        _req: &InbuiltPlaybackRequest,
        _resolved_hwdec: &str,
        _shared: &SessionShared,
    ) -> GlStart {
        GlStart::NotTried
    }
}

/// mpv's OpenGL render API on a graphics card's render node, read back for GPUI (#19). The render
/// thread owns the EGL context, the GL objects, the mpv render context and its update callback;
/// the control thread waits for it to set up before loading the file.
#[cfg(target_os = "linux")]
mod gl_backend {
    use std::mem::ManuallyDrop;
    use std::os::fd::{AsRawFd, OwnedFd, RawFd};
    use std::path::PathBuf;

    use super::*;
    use crate::backend::frame_pacer::{self, FramePacer};
    use crate::backend::gl_offscreen::{GlErrors, GlOffscreen, GlTarget, TARGET_INTERNAL_FORMAT};
    use crate::backend::gl_policy::{FrameResult, GlScalers, RenderFailures};

    /// The OpenGL renderer, set up and running.
    pub(super) struct GlRunning {
        thread: JoinHandle<()>,
        /// The render node mpv's VAAPI decoder uses until the core is destroyed.
        node_fd: Option<OwnedFd>,
        abandoned: Arc<AtomicBool>,
        zero_copy: bool,
    }

    /// The render thread has ended; the core is still to be destroyed.
    pub(super) struct GlStopped {
        node_fd: Option<OwnedFd>,
        abandoned: bool,
    }

    impl GlRunning {
        /// Whether mpv shows VAAPI frames without copying them back.
        pub(super) fn zero_copy(&self) -> bool {
            self.zero_copy
        }

        /// Ends the render thread, which frees its render context on the way out. Call with
        /// `mpv_cell` cleared.
        pub(super) fn stop(self, stop_flag: &AtomicBool, sig: &RenderSignal) -> GlStopped {
            stop_flag.store(true, Ordering::SeqCst);
            sig.signal();
            if self.thread.join().is_err() {
                log::error!("The GPU render thread panicked");
            }
            GlStopped {
                node_fd: self.node_fd,
                abandoned: self.abandoned.load(Ordering::SeqCst),
            }
        }
    }

    impl GlStopped {
        /// Destroys the core, then closes the render node. Leaves both if the render context
        /// couldn't be freed.
        pub(super) unsafe fn finish(self, api: &Arc<LibMpvApi>, mpv: *mut MpvHandle) {
            if self.abandoned {
                abandon_core(api, mpv);
                std::mem::forget(self.node_fd);
            } else {
                unsafe { (api.terminate_destroy)(mpv) };
                drop(self.node_fd);
            }
        }
    }

    enum TargetSpec {
        Node(PathBuf, RawFd),
        #[cfg(test)]
        Software,
    }

    struct GlThreadArgs {
        api: Arc<LibMpvApi>,
        mpv: SendMpvHandle,
        target: TargetSpec,
        fence_stub: bool,
        renderer_param: bool,
        shared: SessionShared,
        abandoned: Arc<AtomicBool>,
    }

    struct GlInfo {
        renderer: String,
        /// A GPU reset is reported as a lost context.
        robust: bool,
        priority: &'static str,
    }

    fn env(name: &str) -> Option<String> {
        std::env::var(name).ok()
    }

    /// Tries the OpenGL renderer: after `mpv_initialize`, before `loadfile`. Sets only
    /// `gpu-hwdec-interop` before it knows the renderer runs, so a session it gives up on is set
    /// up like any software session.
    pub(super) unsafe fn start(
        api: &Arc<LibMpvApi>,
        mpv: *mut MpvHandle,
        req: &InbuiltPlaybackRequest,
        resolved_hwdec: &str,
        shared: &SessionShared,
    ) -> GlStart {
        let version = unsafe { (api.client_api_version)() } as u64;
        let not_tried = |why: &str| {
            log::info!("Not using the GPU renderer: {why}");
            GlStart::NotTried
        };
        if !req.gpu_renderer {
            return not_tried("the GPU renderer is off in Settings");
        }
        if gl_policy::env_says_off(env("CRUSTYFIN_GPU_RENDERER").as_deref()) {
            return not_tried("CRUSTYFIN_GPU_RENDERER turns the GPU renderer off");
        }
        if !gl_policy::gl_supported_by(version) {
            return not_tried("the GPU renderer needs mpv 0.36 or newer");
        }
        if GL_RENDERER_FAILED.load(Ordering::Acquire) {
            return not_tried("the GPU renderer failed earlier");
        }
        #[cfg(test)]
        let test_target = gl_test_hooks::SOFTWARE_DEVICE.load(Ordering::SeqCst).then(|| {
            (
                TargetSpec::Software,
                None::<OwnedFd>,
                "Mesa's software device".to_string(),
            )
        });
        #[cfg(not(test))]
        let test_target: Option<(TargetSpec, Option<OwnedFd>, String)> = None;
        let (target, node_fd, node_name) = match test_target {
            Some(target) => target,
            None if gl_policy::decodes_on_cpu(resolved_hwdec) => {
                return not_tried("Software (CPU) decoding is chosen in Settings");
            }
            None => match crate::platform::hwdec::gl_render_node() {
                Some((path, fd)) => {
                    let name = path.display().to_string();
                    (TargetSpec::Node(path, fd.as_raw_fd()), Some(fd), name)
                }
                None => return not_tried("no Intel or AMD render node to use"),
            },
        };
        let node_path = match &target {
            TargetSpec::Node(path, _) => Some(path.clone()),
            #[cfg(test)]
            TargetSpec::Software => None,
        };

        // Before the render context exists: mpv loads interops when it is created, and a named
        // one stops it from loading any other. Left at `auto`, it would load CUDA's too, which
        // wakes an NVIDIA card.
        let decoding = gl_policy::gl_decoding(resolved_hwdec);
        let interop = unsafe { set_interop(api, mpv, decoding.interop) };
        let fence_stub = gl_policy::leaks_gl_fences(version);

        let abandoned = Arc::new(AtomicBool::new(false));
        let (result_tx, result_rx) = mpsc::sync_channel(1);
        let args = GlThreadArgs {
            api: api.clone(),
            mpv: SendMpvHandle(mpv),
            target,
            fence_stub,
            renderer_param: gl_policy::takes_renderer_param(version),
            shared: shared.clone(),
            abandoned: abandoned.clone(),
        };
        let thread = match thread::Builder::new()
            .name("cf-mpv-render".into())
            .spawn(move || run(args, result_tx))
        {
            Ok(thread) => thread,
            Err(e) => {
                log::warn!("The GPU renderer didn't start ({e}): using the software renderer");
                return GlStart::Failed;
            }
        };
        // No timeout: mpv allows one render context per core, and the render thread might still
        // make one after a timeout, so nothing could safely take over. A driver that hangs here
        // holds this thread, and closing the player waits for it. Accepted.
        let reason = match result_rx.recv() {
            Ok(Ok(info)) => {
                unsafe { set_gl_options(api, mpv, &decoding, node_path.as_deref(), fence_stub) };
                // Errors only, unless passthrough already asked for more: asking again would
                // replace its level and drop what is buffered.
                // The tests show mpv's verbose messages.
                let level = if cfg!(test) { "v" } else { "error" };
                if !req.audio_passthrough
                    && let Ok(level) = CString::new(level)
                {
                    unsafe { (api.request_log_messages)(mpv, level.as_ptr()) };
                }
                log::info!(
                    "Video renderer: OpenGL on {node_name} ({}{}, GPU priority {})",
                    info.renderer,
                    if info.robust { ", robust context" } else { "" },
                    info.priority
                );
                if fence_stub {
                    log::info!("mpv 0.40/0.41 fence workaround on");
                }
                if let Ok(mut s) = shared.snapshot.lock() {
                    s.renderer.gl_renderer = Some(info.renderer);
                    s.renderer.fence_workaround = fence_stub;
                }
                return GlStart::Running(GlRunning {
                    thread,
                    node_fd,
                    abandoned,
                    zero_copy: interop == Some("vaapi"),
                });
            }
            Ok(Err(reason)) => reason,
            Err(_) => "its thread ended during setup".to_string(),
        };
        if thread.join().is_err() {
            log::error!("The GPU render thread panicked during setup");
        }
        if abandoned.load(Ordering::SeqCst) {
            // The core keeps using the render node until the process ends.
            std::mem::forget(node_fd);
            return GlStart::Abandoned;
        }
        log::warn!("The GPU renderer didn't start ({reason}): using the software renderer");
        // Nothing uses the node now: no file is loaded, and freeing the render context let go
        // of its VAAPI display.
        drop(node_fd);
        GlStart::Failed
    }

    /// `gpu-hwdec-interop`, or `no` if mpv was built without the one asked for. Returns what was
    /// set.
    unsafe fn set_interop(
        api: &LibMpvApi,
        mpv: *mut MpvHandle,
        wanted: &'static str,
    ) -> Option<&'static str> {
        for value in [wanted, "no"] {
            match unsafe { api.set_opt(mpv, "gpu-hwdec-interop", value) } {
                Ok(()) => return Some(value),
                Err(e) => log::warn!("mpv refused gpu-hwdec-interop={value}: {e:#}"),
            }
            if value == "no" {
                break;
            }
        }
        None
    }

    /// The GL renderer's options, set once it runs: decoding, scalers and tone mapping.
    unsafe fn set_gl_options(
        api: &LibMpvApi,
        mpv: *mut MpvHandle,
        decoding: &gl_policy::GlDecoding,
        node: Option<&std::path::Path>,
        fence_stub: bool,
    ) {
        unsafe {
            if let Err(e) = api.set_opt(mpv, "hwdec", &decoding.hwdec) {
                log::warn!("mpv refused hwdec={}: {e:#}", decoding.hwdec);
            }
            let set = |name: &str, val: &str| {
                if let Err(e) = api.set_opt(mpv, name, val) {
                    log::warn!("mpv refused {name}={val}: {e:#}");
                }
            };
            // Copy-back decodes on the GPU that renders.
            if let Some(node) = node {
                set("vaapi-device", &node.display().to_string());
            }
            match GlScalers::from_env(env("CRUSTYFIN_GL_SCALERS").as_deref()) {
                GlScalers::Light => {
                    for (name, val) in gl_policy::GL_LIGHT_SCALERS {
                        set(name, val);
                    }
                }
                GlScalers::Mpv => {
                    log::info!("CRUSTYFIN_GL_SCALERS=mpv: mpv's own scalers");
                    for (name, _) in gl_policy::GL_LIGHT_SCALERS {
                        match api.get_prop_str(mpv, &format!("option-info/{name}/default-value")) {
                            Some(default) => set(name, &default),
                            None => log::warn!("mpv has no default for {name}"),
                        }
                    }
                }
            }
            // Before 0.42, mpv left two floats in each row of a 6-tap scaler's weight table unset,
            // such as spline36's when it upscales (fixed by mpv's commit 72d43dc). GPUs evidently
            // give them no weight: mpv's own default upscaler, lanczos, had the same gaps. On
            // llvmpipe, which the tests draw with, they blackened about half the runs with
            // Ubuntu 24.04's mpv 0.37, whole frames or thin lines (#19), so the tests upscale
            // with spline64, whose table has no gaps.
            #[cfg(test)]
            set("scale", "spline64");
            set("tone-mapping", "bt.2390");
            set("hdr-compute-peak", "no");
            if fence_stub {
                // A guard: direct rendering's buffers are fenced, and fences are stubbed out.
                // mpv uses it only with MPV_RENDER_PARAM_ADVANCED_CONTROL, which is never passed.
                set("vd-lavc-dr", "no");
            }
        }
    }

    /// The render thread's EGL context and mpv render context, freed in order on drop (also
    /// when unwinding).
    struct GlSession {
        api: Arc<LibMpvApi>,
        gl: ManuallyDrop<GlOffscreen>,
        render_ctx: *mut MpvRenderContext,
        /// The `Arc<RenderSignal>` mpv's update callback holds.
        callback: *mut c_void,
        abandoned: Arc<AtomicBool>,
        /// A GL error after mpv's draw was logged (once a session).
        draw_error_logged: bool,
    }

    impl Drop for GlSession {
        fn drop(&mut self) {
            // Current from setup on; a lost context stays current too.
            let current = self.gl.is_current() || self.gl.make_current();
            if !current && !self.render_ctx.is_null() {
                // Freeing would be undefined, and the core can't be destroyed with it set.
                // Leaks the callback's Arc, the render context and the EGL context, so a late
                // callback still finds valid memory.
                log::error!("The GPU renderer's context can't be made current to free it");
                self.abandoned.store(true, Ordering::SeqCst);
                return;
            }
            unsafe {
                if !self.render_ctx.is_null() {
                    // Takes the lock mpv's update() runs under: no callback runs after this.
                    (self.api.render_context_set_update_callback)(
                        self.render_ctx,
                        None,
                        ptr::null_mut(),
                    );
                    if !self.callback.is_null() {
                        drop(Arc::from_raw(self.callback as *const RenderSignal));
                    }
                    (self.api.render_context_free)(self.render_ctx);
                }
                // Deletes the target and destroys the context, current or not.
                ManuallyDrop::drop(&mut self.gl);
            }
        }
    }

    /// Created once setup succeeded, and dropped before the `GlSession`: if the render thread
    /// ends while the video plays (a panic), the control thread hears of it first.
    struct RenderExit<'a> {
        args: &'a GlThreadArgs,
    }

    impl Drop for RenderExit<'_> {
        fn drop(&mut self) {
            if !self.args.shared.stop_flag.load(Ordering::Acquire) {
                log::error!("The GPU render thread ended while the video played");
                mark_renderer_failed(&self.args.shared.renderer_failed);
                unsafe { (self.args.api.wakeup)(self.args.mpv.0) };
            }
        }
    }

    fn run(args: GlThreadArgs, result_tx: mpsc::SyncSender<Result<GlInfo, String>>) {
        let (mut session, info) = match setup(&args) {
            Ok(ready) => ready,
            Err(e) => {
                let _ = result_tx.send(Err(format!("{e:#}")));
                return;
            }
        };
        if result_tx.send(Ok(info)).is_err() {
            return;
        }
        drop(result_tx);
        let _exit = RenderExit { args: &args };
        render_loop(&mut session, &args);
    }

    fn setup(args: &GlThreadArgs) -> Result<(GlSession, GlInfo)> {
        let (target, render_fd) = match &args.target {
            TargetSpec::Node(path, fd) => (GlTarget::Node(path), *fd),
            #[cfg(test)]
            TargetSpec::Software => (GlTarget::SoftwareForTests, -1),
        };
        // The window and the desktop share the GPU, and must not wait for a whole video frame.
        let low_priority = !gl_policy::env_says_off(env("CRUSTYFIN_GL_PRIORITY").as_deref());
        let gl = GlOffscreen::create(&target, args.fence_stub, low_priority)?;
        let renderer = gl.renderer().to_string();
        let robust = gl.robust();
        let priority = gl.priority();
        let mut session = GlSession {
            api: args.api.clone(),
            gl: ManuallyDrop::new(gl),
            render_ctx: ptr::null_mut(),
            callback: ptr::null_mut(),
            abandoned: args.abandoned.clone(),
            draw_error_logged: false,
        };

        let api_type = CString::new("opengl")?;
        let renderer_name = CString::new("gpu")?;
        let (get_proc_address, get_proc_address_ctx) = session.gl.mpv_get_proc_address();
        let mut init = MpvOpenglInitParams {
            get_proc_address: Some(get_proc_address),
            get_proc_address_ctx,
        };
        let mut drm = MpvOpenglDrmParamsV2 {
            fd: -1,
            crtc_id: -1,
            connector_id: -1,
            atomic_request_ptr: ptr::null_mut(),
            render_fd,
        };
        let mut params = vec![
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_API_TYPE,
                data: api_type.as_ptr() as *mut c_void,
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                data: (&mut init as *mut MpvOpenglInitParams) as *mut c_void,
            },
        ];
        // VAAPI opens its display on the render node.
        if render_fd >= 0 {
            params.push(MpvRenderParam {
                param_type: MPV_RENDER_PARAM_DRM_DISPLAY_V2,
                data: (&mut drm as *mut MpvOpenglDrmParamsV2) as *mut c_void,
            });
        }
        // From mpv 0.43, gpu-next is the default; on the reporter's GPU it dropped frames.
        if args.renderer_param {
            params.push(MpvRenderParam {
                param_type: MPV_RENDER_PARAM_RENDERER,
                data: renderer_name.as_ptr() as *mut c_void,
            });
        }
        // Never MPV_RENDER_PARAM_ADVANCED_CONTROL: without it mpv does no direct rendering, whose
        // buffers would need the fences stubbed out on 0.40/0.41, and only flip_page waits on
        // this thread (200 ms at most), which lets it park after a failure.
        params.push(MpvRenderParam {
            param_type: MPV_RENDER_PARAM_INVALID,
            data: ptr::null_mut(),
        });
        let mut ctx: *mut MpvRenderContext = ptr::null_mut();
        let rc = unsafe {
            (args.api.render_context_create)(&mut ctx, args.mpv.0, params.as_mut_ptr())
        };
        if rc < 0 || ctx.is_null() {
            bail!("mpv's OpenGL render context: {}", args.api.err_msg(rc));
        }
        session.render_ctx = ctx;
        // VAAPI's format probing can leave GL errors behind.
        if session.gl.take_errors() == GlErrors::ContextLost {
            bail!("the GL context was lost");
        }
        let callback = Arc::into_raw(args.shared.render_signal.clone()) as *mut c_void;
        unsafe {
            (args.api.render_context_set_update_callback)(ctx, Some(on_mpv_render_update), callback)
        };
        session.callback = callback;
        test_render(&mut session)?;
        Ok((session, GlInfo { renderer, robust, priority }))
    }

    /// One frame into a 64 × 64 target cleared to magenta. With no file loaded mpv draws its
    /// black background: every pixel must come back opaque black, with no GL error.
    fn test_render(session: &mut GlSession) -> Result<()> {
        #[cfg(test)]
        if gl_test_hooks::FAIL_TEST_RENDER.load(Ordering::SeqCst) {
            gl_test_hooks::TEST_RENDER_FAILED.store(true, Ordering::SeqCst);
            bail!("the test render failed on purpose");
        }
        if !session.gl.ensure_target(64, 64) {
            bail!("the test framebuffer isn't complete");
        }
        session.gl.clear_target([1.0, 0.0, 1.0, 1.0]);
        session.gl.take_errors();
        let rc = render_into_target(session, 64, 64);
        if rc < 0 {
            bail!("the test render failed: {}", session.api.err_msg(rc));
        }
        if session.gl.take_errors() != GlErrors::None {
            bail!("the test render left GL errors");
        }
        let pixels = session
            .gl
            .read_back()
            .map_err(|_| anyhow!("the test frame couldn't be read back"))?;
        if let Some(px) = pixels.chunks_exact(4).find(|px| *px != [0, 0, 0, 255]) {
            bail!("the test frame isn't black (BGRA {px:?})");
        }
        Ok(())
    }

    fn render_into_target(session: &GlSession, w: u32, h: u32) -> c_int {
        let mut fbo = MpvOpenglFbo {
            fbo: session.gl.fbo() as c_int,
            w: w as c_int,
            h: h as c_int,
            internal_format: TARGET_INTERNAL_FORMAT,
        };
        let mut flip_y: c_int = 0;
        // Never block inside libmpv: the update callback and GPUI's frames pace presentation.
        let mut block: c_int = 0;
        let mut params = [
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_OPENGL_FBO,
                data: (&mut fbo as *mut MpvOpenglFbo) as *mut c_void,
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_FLIP_Y,
                data: (&mut flip_y as *mut c_int) as *mut c_void,
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                data: (&mut block as *mut c_int) as *mut c_void,
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        unsafe { (session.api.render_context_render)(session.render_ctx, params.as_mut_ptr()) }
    }

    /// A rendered frame, and with `split` the GPU's and the read-back's times.
    type RenderedFrame = (RawVideoFrame, Option<(Duration, Duration)>);

    /// One frame at `w` × `h`, read back. With `split`, the GPU's work and the read-back are
    /// timed apart (a `glFinish` between them), while the stats overlay is open. A failure at any
    /// step counts as a lost context when the GPU was reset.
    fn render_frame(
        session: &mut GlSession,
        w: u32,
        h: u32,
        split: bool,
    ) -> Result<RenderedFrame, FrameResult> {
        let result = draw_and_read(session, w, h, split);
        match result {
            Err(FrameResult::Failed) if session.gl.reset_happened() => Err(FrameResult::Lost),
            Ok(_) if session.gl.reset_happened() => Err(FrameResult::Lost),
            other => other,
        }
    }

    fn draw_and_read(
        session: &mut GlSession,
        w: u32,
        h: u32,
        split: bool,
    ) -> Result<RenderedFrame, FrameResult> {
        if !session.gl.ensure_target(w, h) {
            return Err(FrameResult::Failed);
        }
        // Left from before this frame (the target's setup, a driver's probe): only a lost context
        // or a full GPU counts.
        match session.gl.take_errors() {
            GlErrors::ContextLost => return Err(FrameResult::Lost),
            GlErrors::OutOfMemory => return Err(FrameResult::Failed),
            GlErrors::Other | GlErrors::None => {}
        }
        let started = Instant::now();
        if render_into_target(session, w, h) < 0 {
            return Err(FrameResult::Failed);
        }
        // mpv reports success once it has sent the draw, so an error it left means the frame may
        // be wrong (a texture import that failed, say). One such frame passes; three in a row end
        // the renderer.
        let (drawn, code) = session.gl.take_errors_and_first();
        if drawn != GlErrors::None {
            if !session.draw_error_logged {
                session.draw_error_logged = true;
                log::warn!("GL error 0x{code:x} after mpv drew a frame");
            }
            return Err(match drawn.frame_result() {
                FrameResult::Shown => FrameResult::Failed,
                result => result,
            });
        }
        let render_time = split.then(|| {
            session.gl.finish();
            started.elapsed()
        });
        let read_started = Instant::now();
        let bgra = session.gl.read_back()?;
        Ok((
            RawVideoFrame {
                width: w,
                height: h,
                bgra,
            },
            render_time.map(|r| (r, read_started.elapsed())),
        ))
    }

    /// Stops rendering after a failure and waits for the session to end. The render context
    /// stays alive until then, so the video chain isn't killed; the session holds paused.
    fn park(args: &GlThreadArgs) {
        log::warn!("The GPU render thread stopped rendering");
        let sig = &args.shared.render_signal;
        while !args.shared.stop_flag.load(Ordering::Acquire) {
            let Ok(dirty) = sig.lock.lock() else {
                thread::sleep(Duration::from_millis(80));
                continue;
            };
            let _ = sig.cv.wait_timeout(dirty, Duration::from_millis(80));
        }
    }

    /// When mpv's next frame should go to the window. None for a redraw, which has no time of its own.
    fn next_frame_due(session: &GlSession, mpv: *mut MpvHandle) -> Option<Instant> {
        let mut info = MpvRenderFrameInfo { flags: 0, target_time: 0 };
        let param = MpvRenderParam {
            param_type: MPV_RENDER_PARAM_NEXT_FRAME_INFO,
            data: (&mut info as *mut MpvRenderFrameInfo) as *mut c_void,
        };
        if unsafe { (session.api.render_context_get_info)(session.render_ctx, param) } < 0 {
            return None;
        }
        let now = Instant::now();
        // Only reads the clock: safe on the render thread, where calls that wait for the core
        // aren't.
        let now_us = unsafe { (session.api.get_time_us)(mpv) };
        let us = frame_pacer::until_target_us(info.target_time, now_us)?;
        let by = Duration::from_micros(us.unsigned_abs());
        let target = if us >= 0 { now.checked_add(by) } else { now.checked_sub(by) };
        target?.checked_sub(frame_pacer::SHOW_LEAD)
    }

    /// Shows frames at their time. `CRUSTYFIN_GL_PACING=0` shows them as soon as they are drawn,
    /// to compare the two.
    fn start_pacer(shared: &SessionShared) -> Option<FramePacer<RawVideoFrame>> {
        if gl_policy::env_says_off(env("CRUSTYFIN_GL_PACING").as_deref()) {
            log::info!("CRUSTYFIN_GL_PACING turns frame pacing off");
            return None;
        }
        let to = shared.clone();
        FramePacer::new(move |frame| {
            publish_frame(frame, &to.latest_frame, &to.frame_seq, &to.counters)
        })
        .inspect_err(|e| log::warn!("Couldn't start frame pacing: {e}"))
        .ok()
    }

    fn render_loop(session: &mut GlSession, args: &GlThreadArgs) {
        let shared = &args.shared;
        let mut failures = RenderFailures::default();
        let mut times = FrameTimes::new();
        let mut last_size: (u32, u32) = (0, 0);
        let mut rendered_any = false;
        let mut catch_up = false;
        let pacer = start_pacer(shared);
        #[cfg(test)]
        let mut shown: u64 = 0;
        loop {
            if shared.stop_flag.load(Ordering::Acquire) {
                return;
            }
            if shared.renderer_failed.load(Ordering::Acquire) {
                park(args);
                return;
            }
            if !wait_for_render_signal(&shared.render_signal, &shared.stop_flag) {
                return;
            }
            if shared.stop_flag.load(Ordering::Acquire)
                || shared.renderer_failed.load(Ordering::Acquire)
            {
                continue;
            }
            let woke = Instant::now();

            let flags = unsafe { (args.api.render_context_update)(session.render_ctx) };
            let needs_frame = (flags & MPV_RENDER_UPDATE_FRAME) != 0;
            let (w, h) = clamp_render_dimensions(
                shared.target_w.load(Ordering::Acquire).max(320),
                shared.target_h.load(Ordering::Acquire).max(180),
                SW_RENDER_MAX,
            );
            let size_changed = rendered_any && (w, h) != last_size;
            let redraw = std::mem::take(&mut catch_up) && rendered_any;
            if !needs_frame && !size_changed && !redraw {
                continue;
            }

            let overlay_open = shared.stats_enabled.load(Ordering::Relaxed);
            // Before the render, which takes the frame.
            let due = if needs_frame { next_frame_due(session, args.mpv.0) } else { None };
            let started = Instant::now();
            #[allow(unused_mut)]
            let mut result = render_frame(session, w, h, overlay_open);
            #[cfg(test)]
            {
                let after = gl_test_hooks::FAIL_AFTER_FRAMES.load(Ordering::SeqCst);
                if after > 0 && shown >= after {
                    result = Err(FrameResult::Failed);
                }
            }
            match result {
                Ok((frame, split)) => {
                    #[cfg(test)]
                    {
                        shown += 1;
                    }
                    failures.record(FrameResult::Shown);
                    last_size = (w, h);
                    rendered_any = true;
                    shared.counters.rendered.fetch_add(1, Ordering::Relaxed);
                    times.record(started.elapsed(), split, overlay_open, &shared.counters);
                    if let Some(log) = &shared.counters.log
                        && let Ok(mut gaps) = log.drawn.lock()
                    {
                        gaps.frame(Instant::now());
                    }
                    if let Some(pacer) = &pacer {
                        if let Some(due) = due {
                            let early = due > Instant::now();
                            let count = if early { &shared.counters.held } else { &shared.counters.late };
                            count.fetch_add(1, Ordering::Relaxed);
                        }
                        pacer.push(frame, due);
                    } else {
                        publish_frame(frame, &shared.latest_frame, &shared.frame_seq, &shared.counters);
                    }
                    catch_up = woke.elapsed() >= MPV_MAY_GIVE_UP_AFTER;
                }
                Err(result) => {
                    if failures.record(result) {
                        log::error!(
                            "The GPU renderer failed ({})",
                            if result == FrameResult::Lost {
                                "the GPU was reset or its context lost"
                            } else {
                                "three frames in a row"
                            }
                        );
                        mark_renderer_failed(&shared.renderer_failed);
                        unsafe { (args.api.wakeup)(args.mpv.0) };
                        park(args);
                        return;
                    }
                }
            }
        }
    }
}

/// Asks the server whether it streams the sound file `req` is to play. When it doesn't, the best
/// tracks inside the stream play instead, and the viewer is told why.
fn settle_audio_file(
    req: &mut InbuiltPlaybackRequest,
    snapshot: &Mutex<PlayerSnapshot>,
    closed: &mut oneshot::Receiver<()>,
) -> Option<AddedAudio> {
    let AudioFile { url, title, lang, ask, otherwise, .. } = req.audio_file.take()?;
    if unless_closed(closed, ask)?.unwrap_or(false) {
        return Some(AddedAudio { url, title, lang, otherwise: otherwise.audio_id });
    }
    log::info!("The server doesn't stream the sound file {title:?} to this account");
    play_instead(req, &otherwise);
    if let Ok(mut s) = snapshot.lock() {
        s.aid = req.audio_id.clone().unwrap_or_else(|| "auto".into());
        s.sid = req.subtitle_id.clone().unwrap_or_else(|| "no".into());
        s.sub_visible = !req.subtitle_hidden;
        // Why the file plays, if it wasn't to, is just as new to the viewer.
        s.notice = Some(match s.notice.take() {
            Some(first) => format!("{first}. {}", audio_file_refused()),
            None => audio_file_refused(),
        });
    }
    None
}

/// Shows the subtitle file at `url` if mpv has it.
fn show_loaded_subtitle(
    api: &LibMpvApi,
    mpv: *mut MpvHandle,
    url: &str,
    snapshot: &Arc<Mutex<PlayerSnapshot>>,
    ass_font: &mut Option<Option<String>>,
) -> bool {
    let is_it = |t: &&PlayerTrack| t.track_type == "sub" && t.external_file.as_deref() == Some(url);
    let loaded = snapshot.lock().ok().and_then(|s| s.tracks.iter().find(is_it).map(|t| t.id));
    let Some(id) = loaded else {
        return false;
    };
    give_ass_font_to(api, mpv, &id.to_string(), ass_font);
    for (name, value) in [("sid", id.to_string()), ("sub-visibility", "yes".into())] {
        if let (Ok(name), Ok(value)) = (CString::new(name), CString::new(value)) {
            unsafe { (api.set_property_string)(mpv, name.as_ptr(), value.as_ptr()) };
        }
    }
    if let Ok(mut s) = snapshot.lock() {
        s.sub_wanted = None;
    }
    refresh_tracks(api, mpv, snapshot);
    true
}

/// Shows a subtitle file, loading it first if mpv doesn't have it. mpv says when it is in, and
/// `loading` keeps which one its answer is about.
fn show_subtitle_file(
    api: &LibMpvApi,
    mpv: *mut MpvHandle,
    sub: ExternalSubtitle,
    snapshot: &Arc<Mutex<PlayerSnapshot>>,
    loading: &mut Vec<Option<ExternalSubtitle>>,
    ass_font: &mut Option<Option<String>>,
) {
    if show_loaded_subtitle(api, mpv, &sub.url, snapshot, ass_font)
        || loading.iter().flatten().any(|l| l.url == sub.url)
    {
        return;
    }
    let lang = sub.lang.as_deref().unwrap_or("");
    // Not selected yet: something else may be wanted by the time it is here.
    let parts = ["sub-add", sub.url.as_str(), "auto", sub.title.as_str(), lang];
    let cstrs = parts.iter().map(|p| CString::new(*p)).collect::<Result<Vec<_>, _>>();
    let asked = cstrs.is_ok_and(|cstrs| {
        let mut args: Vec<*const c_char> = cstrs.iter().map(|c| c.as_ptr()).collect();
        args.push(ptr::null());
        unsafe { (api.command_async)(mpv, loading.len() as u64, args.as_ptr()) >= 0 }
    });
    if asked {
        loading.push(Some(sub));
    } else if let Ok(mut s) = snapshot.lock() {
        s.sub_wanted = None;
        s.notice = Some(tr("The subtitles didn't load").to_string());
    }
}

/// Adds the sound file the server streams as a track of its own, and plays it. It comes like the
/// video, with the same `http-header-fields` authentication, so the token never goes in a URL.
fn add_audio_file(
    api: &LibMpvApi,
    mpv: *mut MpvHandle,
    audio: &AddedAudio,
    snapshot: &Mutex<PlayerSnapshot>,
) {
    let lang = audio.lang.as_deref().unwrap_or("");
    let parts = ["audio-add", audio.url.as_str(), "select", audio.title.as_str(), lang];
    let rc = match parts.iter().map(|p| CString::new(*p)).collect::<Result<Vec<_>, _>>() {
        Ok(cstrs) => {
            let mut args: Vec<*const c_char> = cstrs.iter().map(|c| c.as_ptr()).collect();
            args.push(ptr::null());
            unsafe { (api.command)(mpv, args.as_ptr()) }
        }
        Err(_) => -1,
    };
    if rc >= 0 {
        return;
    }
    log::warn!("Could not load the sound file '{}': {}", audio.title, api.err_msg(rc));
    let aid = audio.otherwise.as_deref().unwrap_or("auto");
    if let (Ok(cp), Ok(cv)) = (CString::new("aid"), CString::new(aid)) {
        unsafe { (api.set_property_string)(mpv, cp.as_ptr(), cv.as_ptr()) };
    }
    if let Ok(mut s) = snapshot.lock() {
        s.notice = Some(tr("The chosen sound track didn't load, so another one plays").to_string());
    }
}

/// Loads the server's separate subtitle files as extra tracks. They are fetched like the video,
/// with the same `http-header-fields` authentication, so the token never goes in a URL.
fn add_external_subtitles(api: &LibMpvApi, mpv: *mut MpvHandle, subs: &[ExternalSubtitle]) {
    for sub in subs {
        let flag = if sub.select { "select" } else { "auto" };
        let lang = sub.lang.as_deref().unwrap_or("");
        let parts = ["sub-add", sub.url.as_str(), flag, sub.title.as_str(), lang];
        let Ok(cstrs) = parts.iter().map(|p| CString::new(*p)).collect::<Result<Vec<_>, _>>() else {
            continue;
        };
        let mut args: Vec<*const c_char> = cstrs.iter().map(|c| c.as_ptr()).collect();
        args.push(ptr::null());
        let rc = unsafe { (api.command)(mpv, args.as_ptr()) };
        if rc < 0 {
            log::warn!("Could not load external subtitle '{}': {}", sub.title, api.err_msg(rc));
        }
    }
}

/// Value for mpv's `http-header-fields` option that authenticates stream requests.
///
/// Uses the modern `Authorization: MediaBrowser Token="…"` scheme: Jellyfin 10.11+/12 rejects the
/// legacy `X-Emby-Token` header (401) when legacy authorization is disabled. The token-only form
/// is required because mpv splits this option on commas, so the full
/// `Client=…, Device=…` string can't be passed.
pub fn build_mpv_http_header_fields(token: &str) -> Option<String> {
    let trimmed = token.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c == '\r' || c == '\n' || c == '\0' || c == ',' || c == '"' || c == '\\' || c.is_control())
    {
        return None;
    }
    Some(format!("Authorization: MediaBrowser Token=\"{}\"", trimmed))
}

pub fn is_spdif_pcm_fallback_log(line: &str) -> bool {
    line.contains("Falling back to PCM output")
}

/// Clears `audio-spdif` and re-selects the active audio track so `libmpv` re-opens
/// the PCM audio output device immediately instead of stalling at `0.00s` on fallback.
fn recover_pcm_audio_after_spdif_fallback(api: &LibMpvApi, mpv: *mut MpvHandle) {
    if let (Ok(cp), Ok(cv)) = (CString::new("audio-spdif"), CString::new("")) {
        unsafe { (api.set_property_string)(mpv, cp.as_ptr(), cv.as_ptr()) };
    }
    let cur_aid = unsafe { api.get_prop_str(mpv, "aid") }
        .filter(|s| !s.is_empty() && s != "no")
        .unwrap_or_else(|| "auto".to_string());
    if let (Ok(cp), Ok(no_s), Ok(aid_s)) = (
        CString::new("aid"),
        CString::new("no"),
        CString::new(cur_aid),
    ) {
        unsafe {
            (api.set_property_string)(mpv, cp.as_ptr(), no_s.as_ptr());
            (api.set_property_string)(mpv, cp.as_ptr(), aid_s.as_ptr());
        }
    }
}

fn refresh_tracks(api: &LibMpvApi, mpv: *mut MpvHandle, snapshot: &Arc<Mutex<PlayerSnapshot>>) {
    let count = unsafe { api.get_prop_i64(mpv, "track-list/count") }.unwrap_or(0);
    let mut tracks = Vec::with_capacity(count.max(0) as usize);
    for i in 0..count.clamp(0, 64) {
        let Some(track_type) =
            (unsafe { api.get_prop_str(mpv, &format!("track-list/{}/type", i)) })
        else {
            continue;
        };
        let Some(id) = (unsafe { api.get_prop_i64(mpv, &format!("track-list/{}/id", i)) })
        else {
            continue;
        };
        let title = unsafe { api.get_prop_str(mpv, &format!("track-list/{}/title", i)) }
            .filter(|s| !s.is_empty());
        let lang = unsafe { api.get_prop_str(mpv, &format!("track-list/{}/lang", i)) }
            .filter(|s| !s.is_empty());
        let selected = unsafe { api.get_prop_flag(mpv, &format!("track-list/{}/selected", i)) }
            .unwrap_or(false);
        let external_file =
            unsafe { api.get_prop_str(mpv, &format!("track-list/{}/external-filename", i)) }
                .filter(|s| !s.is_empty());
        tracks.push(PlayerTrack {
            id,
            track_type,
            title,
            lang,
            selected,
            external_file,
        });
    }
    if let Ok(mut s) = snapshot.lock() {
        s.tracks = tracks;
    }
}

fn refresh_stream_stats(
    api: &LibMpvApi,
    mpv: *mut MpvHandle,
    snapshot: &Arc<Mutex<PlayerSnapshot>>,
) {
    let cache_dur = unsafe { api.get_prop_f64(mpv, "demuxer-cache-duration") };
    let cache_time = unsafe { api.get_prop_f64(mpv, "demuxer-cache-time") };
    let stats = unsafe {
        PlayerStreamStats {
            file_format: api.get_prop_str(mpv, "file-format").filter(|s| !s.is_empty()),
            file_size_bytes: api.get_prop_i64(mpv, "file-size"),
            video_codec: api.get_prop_str(mpv, "video-codec").filter(|s| !s.is_empty()),
            video_format: api.get_prop_str(mpv, "video-format").filter(|s| !s.is_empty()),
            video_width: api.get_prop_i64(mpv, "video-params/w"),
            video_height: api.get_prop_i64(mpv, "video-params/h"),
            video_fps: api
                .get_prop_f64(mpv, "container-fps")
                .or_else(|| api.get_prop_f64(mpv, "estimated-vf-fps")),
            video_bitrate: api.get_prop_i64(mpv, "video-bitrate"),
            video_primaries: api
                .get_prop_str(mpv, "video-params/primaries")
                .filter(|s| !s.is_empty()),
            video_gamma: api
                .get_prop_str(mpv, "video-params/gamma")
                .filter(|s| !s.is_empty()),
            video_pixel_fmt: api
                .get_prop_str(mpv, "video-params/pixelformat")
                .filter(|s| !s.is_empty()),
            hwdec_current: api
                .get_prop_str(mpv, "hwdec-current")
                .filter(|s| !s.is_empty()),
            audio_codec: api
                .get_prop_str(mpv, "audio-codec-name")
                .or_else(|| api.get_prop_str(mpv, "audio-codec"))
                .filter(|s| !s.is_empty()),
            audio_channels: api.get_prop_i64(mpv, "audio-params/channel-count"),
            audio_samplerate: api.get_prop_i64(mpv, "audio-params/samplerate"),
            audio_bitrate: api.get_prop_i64(mpv, "audio-bitrate"),
            cache_fw_bytes: api.get_prop_i64(mpv, "demuxer-cache-state/fw-bytes"),
            dropped_frames: api.get_prop_i64(mpv, "frame-drop-count"),
            decoder_dropped_frames: api.get_prop_i64(mpv, "decoder-frame-drop-count"),
        }
    };
    if let Ok(mut s) = snapshot.lock() {
        s.stats = stats;
        if let Some(cd) = cache_dur {
            s.cache_duration_secs = cd.max(0.0);
        }
        if let Some(ct) = cache_time {
            s.cache_end_secs = ct.max(s.position_secs);
        } else if s.cache_duration_secs > 0.0 {
            s.cache_end_secs = s.position_secs + s.cache_duration_secs;
        }
    }
}

/// Put text subtitles in `font`, or back in their own, with `set` giving mpv an option and saying
/// whether it took it. Plain text takes `sub-font`. ASS brings its own styles, so theirs are
/// overridden, and only their font: sizes, colors and places stay. A font that a line switches to
/// halfway (`\fn`) stays too, as mpv has no way to override it.
fn set_subtitle_font(font: Option<&str>, mut set: impl FnMut(&str, &str) -> bool) {
    set_plain_font(font, &mut set);
    set_ass_font(font, set);
}

fn set_plain_font(font: Option<&str>, mut set: impl FnMut(&str, &str) -> bool) {
    set("sub-font", font.unwrap_or(MPV_SUB_FONT));
}

fn set_ass_font(font: Option<&str>, mut set: impl FnMut(&str, &str) -> bool) {
    let style = font.map(ass_font_override).unwrap_or_default();
    // Older mpv knows it by its old name.
    if !set("sub-ass-style-overrides", &style) {
        set("sub-ass-force-style", &style);
    }
}

/// Give ASS subtitles the font that `waits` for them, if one does.
fn give_ass_font(api: &LibMpvApi, mpv: *mut MpvHandle, waits: &mut Option<Option<String>>) {
    if let Some(font) = waits.take() {
        set_ass_font(font.as_deref(), |name, value| set_text(api, mpv, name, value));
    }
}

/// The same before track `sid` is chosen. If it is on already the font waits on: it would take away
/// lines that are on screen.
fn give_ass_font_to(
    api: &LibMpvApi,
    mpv: *mut MpvHandle,
    sid: &str,
    waits: &mut Option<Option<String>>,
) {
    if shown_subtitle(api, mpv).is_none_or(|(id, _)| id.to_string() != sid) {
        give_ass_font(api, mpv, waits);
    }
}

fn set_text(api: &LibMpvApi, mpv: *mut MpvHandle, name: &str, value: &str) -> bool {
    match (CString::new(name), CString::new(value)) {
        (Ok(cp), Ok(cv)) => unsafe {
            (api.set_property_string)(mpv, cp.as_ptr(), cv.as_ptr()) >= 0
        },
        _ => false,
    }
}

/// The subtitle track that is selected, and whether it is ASS.
fn shown_subtitle(api: &LibMpvApi, mpv: *mut MpvHandle) -> Option<(i64, bool)> {
    let text = |name: &str| unsafe { api.get_prop_str(mpv, name) };
    let sid = text("sid")?.parse::<i64>().ok()?;
    let count = unsafe { api.get_prop_i64(mpv, "track-list/count") }.unwrap_or(0);
    let track = (0..count).find(|i| {
        text(&format!("track-list/{i}/type")).as_deref() == Some("sub")
            && unsafe { api.get_prop_i64(mpv, &format!("track-list/{i}/id")) } == Some(sid)
            && unsafe { api.get_prop_flag(mpv, &format!("track-list/{i}/selected")) } == Some(true)
    })?;
    let codec = text(&format!("track-list/{track}/codec"));
    Some((sid, matches!(codec.as_deref(), Some("ass" | "ssa"))))
}

/// How long a server may take to send the subtitles on screen again.
const SUBTITLE_REDRAWS: Duration = Duration::from_secs(3);

/// Have mpv draw a paused picture again. It doesn't by itself when subtitles arrive late, but it
/// does for a new size of its own messages, which this player never shows.
fn redraw_paused(api: &LibMpvApi, mpv: *mut MpvHandle) {
    let now = unsafe { api.get_prop_f64(mpv, "osd-scale") }.unwrap_or(1.0);
    let next = if now > 1.0 { c"1.0" } else { c"1.01" };
    unsafe { (api.set_property_string)(mpv, c"osd-scale".as_ptr(), next.as_ptr()) };
}

/// mpv's own `sub-font`.
const MPV_SUB_FONT: &str = "sans-serif";

/// `FontName` for every ASS style. mpv splits the list at commas and the name starts after the last
/// `=`, so a font with either in its name isn't offered.
fn ass_font_override(font: &str) -> String {
    format!("FontName={font}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_line_counts_frame_gaps_and_starts_afresh() {
        let log = StatsLog::default();
        let start = Instant::now();
        for ms in [0, 33, 83, 116, 166, 233] {
            log.taken.lock().unwrap().frame(start + Duration::from_millis(ms));
        }
        log.frame_us_max.store(12_340, Ordering::Relaxed);
        let mut snap = PlayerSnapshot { title: "Secret title".into(), ..Default::default() };
        snap.renderer.kind = Some(RendererKind::OpenGl);
        let line = log.line(&snap, 7, 2);
        assert!(line.contains("OpenGl | -") && line.contains("max 12.3"), "{line}");
        assert!(line.contains("held 7 late 2 | gaps drawn [] | gaps shown []"), "{line}");
        assert!(line.contains("gaps at window [35ms x2, 50ms x2, 65ms x1]"), "{line}");
        assert!(!line.contains("Secret"), "{line}");
        let next = log.line(&snap, 7, 2);
        assert!(next.contains("max 0.0") && next.contains("gaps at window []"), "{next}");
    }

    #[test]
    fn window_stats_count_refreshes_that_took_a_frame() {
        let stats = WindowStats::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let player = stats.watch(7).unwrap();
        assert_eq!(stats.watch(7), None);

        // A refresh with a new frame, one without, and one drawn late.
        assert!(stats.refreshed(player, at(0)));
        stats.took_frame(Some(Duration::from_millis(10)));
        stats.painted(at(5));
        stats.presented(at(25));
        assert!(stats.refreshed(player, at(35)));
        stats.painted(at(36));
        stats.presented(at(37));
        assert!(stats.refreshed(player, at(50)));
        stats.took_frame(None);
        stats.painted(at(60));
        stats.presented(at(60));
        // A draw between refreshes, for a key press, isn't counted.
        stats.took_frame(None);
        stats.painted(at(62));
        stats.presented(at(64));
        assert_eq!(
            stats.take(),
            "window refreshes [15ms x1, 35ms x1] | waits for window [10ms x1] | \
             window draws [5ms x1, 10ms x1] | window presents [0ms x1, 20ms x1]"
        );

        // Another window takes over, then the first one again.
        let pip = stats.watch(8).unwrap();
        assert!(!stats.refreshed(player, at(70)) && stats.refreshed(pip, at(70)));
        let again = stats.watch(7).unwrap();
        assert!(!stats.refreshed(player, at(80)) && !stats.refreshed(pip, at(80)));
        assert!(stats.refreshed(again, at(80)));
    }

    fn video_request(url: &str) -> InbuiltPlaybackRequest {
        InbuiltPlaybackRequest {
            item_id: "test".into(),
            stream_url: url.into(),
            local: None,
            title: "Test".into(),
            start_seconds: None,
            hwdec: "no".into(),
            cache_size: "16".into(),
            audio_passthrough: false,
            token: Some("test-token".into()),
            audio_id: None,
            subtitle_id: None,
            subtitle_hidden: false,
            audio_lang: None,
            subtitle_lang: None,
            subtitle_style: Default::default(),
            subtitle_font: None,
            external_subtitles: vec![],
            audio_file: None,
            play_session_id: None,
            track_map: TrackMap::default(),
            starts_with: (None, None),
            limited: None,
            audio_only: false,
            initial_volume: None,
            initial_muted: true,
            initial_paused: false,
            initial_speed: None,
            initial_duration: 0.0,
            // These tests are about the software renderer; the GL tests ask for the GPU.
            gpu_renderer: false,
        }
    }

    #[test]
    fn the_volume_shows_before_the_engine_has_started() {
        for (volume, muted, shown) in [(None, false, 100.0), (Some(35.0), true, 35.0)] {
            let mut req = video_request("https://example.invalid/video");
            (req.initial_volume, req.initial_muted) = (volume, muted);
            let player =
                InbuiltMpvPlayer::start_with_loader(req, || bail!("test engine failed")).unwrap();
            let snap = player.snapshot();
            assert_eq!((snap.volume, snap.muted), (shown, muted));
            player.shutdown();
        }
    }

    #[test]
    fn slow_engine_start_returns_a_buffering_player_and_surfaces_failure() {
        let (release, waiting) = mpsc::channel();
        let player = InbuiltMpvPlayer::start_with_loader(
            video_request("https://example.invalid/video"),
            move || {
                waiting.recv_timeout(Duration::from_secs(3)).unwrap();
                bail!("test engine failed")
            },
        ).unwrap();
        let snap = player.snapshot();
        assert!(snap.buffering && !snap.file_loaded && snap.error.is_none());
        player.set_paused(true);
        release.send(()).unwrap();
        player.shutdown();
        let snap = player.snapshot();
        assert_eq!(snap.error.as_deref(), Some("test engine failed"));
        assert!(!snap.buffering && !snap.file_loaded);
    }

    #[test]
    fn after_a_renderer_failure_the_end_of_the_file_keeps_the_reason_and_the_place() {
        let reason = gpu_renderer_failed_message();
        let mut s = PlayerSnapshot {
            buffering: true,
            error: Some(reason.clone()),
            ..Default::default()
        };
        // The video chain going ends the file with an error.
        apply_end_file(&mut s, MPV_END_FILE_REASON_ERROR, || "video output gone".into(), true);
        apply_end_file(&mut s, MPV_END_FILE_REASON_EOF, || panic!("not an error"), true);
        assert_eq!(s.error.as_deref(), Some(reason.as_str()));
        assert!(!s.buffering && !s.eof_reached);

        let mut s = PlayerSnapshot::default();
        apply_end_file(&mut s, MPV_END_FILE_REASON_EOF, || panic!("not an error"), false);
        assert!(s.eof_reached && s.error.is_none());
        apply_end_file(&mut s, MPV_END_FILE_REASON_ERROR, || "gone".into(), false);
        assert_eq!(s.error.as_deref(), Some("Playback error: gone"));
    }

    #[test]
    fn after_a_renderer_failure_the_position_is_the_last_one_mpv_reported() {
        let (release, waiting) = mpsc::channel();
        let mut req = video_request("https://example.invalid/video");
        req.start_seconds = Some(42);
        let player = InbuiltMpvPlayer::start_with_loader(req, move || {
            waiting.recv_timeout(Duration::from_secs(3)).unwrap();
            bail!("test engine failed")
        })
        .unwrap();
        player.seek_absolute(100.0);
        assert_eq!(player.snapshot().position_secs, 100.0, "a seek shows at once");
        player.renderer_failed.store(true, Ordering::SeqCst);
        assert_eq!(player.snapshot().position_secs, 42.0, "the seek never landed");
        player.seek_absolute(200.0);
        assert_eq!(player.snapshot().position_secs, 42.0, "held");

        // Whatever mpv said last, the hold shows a paused video with the reason, not a finished one.
        {
            let mut s = player.snapshot.lock().unwrap();
            s.paused = false;
            s.buffering = true;
            s.eof_reached = true;
            s.error = None;
        }
        let snap = player.snapshot();
        assert!(snap.paused && !snap.buffering && !snap.eof_reached, "{snap:?}");
        assert_eq!(snap.error, Some(gpu_renderer_failed_message()));
        player.snapshot.lock().unwrap().error = Some("Playback error: gone".into());
        assert_eq!(player.snapshot().error.as_deref(), Some("Playback error: gone"), "an earlier reason stays");
        release.send(()).unwrap();
        player.shutdown();
    }

    #[test]
    fn invalid_stream_never_loads_the_engine() {
        for url in ["file:///tmp/film", "https://example.invalid/\0bad", ""] {
            assert!(InbuiltMpvPlayer::start_with_loader(video_request(url), || {
                panic!("must reject before dispatch")
            }).is_err());
        }
        // A file plays only as the download it belongs to, and without a sign-in.
        let file = std::env::temp_dir().join("film.mkv");
        let local = |video: &std::path::Path, token: Option<&str>| {
            let mut req = video_request(file.to_str().unwrap());
            let mut files = LocalFiles::default();
            files.video = video.into();
            req.local = Some(Arc::new(files));
            req.token = token.map(Into::into);
            req
        };
        for req in [
            video_request(file.to_str().unwrap()),
            local(&std::env::temp_dir().join("other.mkv"), None),
            local(&file, Some("tok")),
        ] {
            assert!(InbuiltMpvPlayer::start_with_loader(req, || panic!("must reject")).is_err());
        }
        let (tell, asked) = std::sync::mpsc::channel();
        let player = InbuiltMpvPlayer::start_with_loader(local(&file, None), move || {
            tell.send(()).unwrap();
            bail!("no engine here")
        });
        asked.recv_timeout(Duration::from_secs(5)).expect("it gets to load");
        player.unwrap().shutdown();
    }

    #[test]
    fn loader_errors_keep_only_the_reason_on_one_line() {
        let mac = "dlopen(/Applications/IINA.app/Contents/Frameworks/libmpv.2.dylib, 0x0005): Library not loaded: @rpath/libass.9.dylib\n  Referenced from: <5A1B> /Applications/IINA.app/Contents/Frameworks/libmpv.2.dylib\n  Reason: tried: '/usr/lib/swift/libass.9.dylib' (no such file)";
        assert_eq!(
            loader_reason(mac),
            "Library not loaded: @rpath/libass.9.dylib"
        );
        let linux = "libmpv.so.2: cannot open shared object file: No such file or directory";
        assert_eq!(loader_reason(linux), linux);
        let long = format!(
            "dlopen(/x/libmpv.2.dylib, 0x0005): tried: {}",
            "'/a/libmpv.2.dylib' (no such file), ".repeat(10)
        );
        let reason = loader_reason(&long);
        assert!(reason.starts_with("tried: '/a/libmpv.2.dylib'"), "{reason}");
        assert!(
            reason.ends_with('…') && reason.chars().count() == 121,
            "{reason}"
        );
    }

    #[test]
    fn a_file_that_is_not_a_library_fails_naming_itself_and_why() {
        let dir =
            std::env::temp_dir().join(format!("crustyfin-libmpv-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join(if cfg!(windows) {
            "libmpv-2.dll"
        } else {
            "libmpv.2.dylib"
        });
        std::fs::write(&fake, b"not a library").unwrap();
        let err = LibMpvApi::load(&fake)
            .err()
            .expect("a text file isn't a library")
            .to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let start = format!("Couldn't load libmpv from {} (", fake.display());
        assert!(err.starts_with(&start), "{err}");
        assert!(!err.contains("()") && !err.contains('\n'), "{err}");
        assert!(
            err.ends_with("). Reinstall it from Settings -> MPV Engine & Hardware."),
            "{err}"
        );
    }

    /// A 0.3 s mono 16-bit tone.
    fn write_test_wav(path: &Path) {
        const RATE: u32 = 22_050;
        let samples: Vec<i16> = (0..RATE * 3 / 10)
            .map(|i| {
                ((i as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin() * 8000.0) as i16
            })
            .collect();
        let data_len = (samples.len() * 2) as u32;
        let mut wav = Vec::with_capacity(44 + data_len as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_len).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&RATE.to_le_bytes());
        wav.extend_from_slice(&(RATE * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        for s in samples {
            wav.extend_from_slice(&s.to_le_bytes());
        }
        std::fs::write(path, wav).unwrap();
    }

    /// Ten 64x36 frames of uncompressed video.
    fn test_y4m() -> Vec<u8> {
        let (w, h) = (64usize, 36usize);
        let mut y4m = b"YUV4MPEG2 W64 H36 F25:1 Ip A1:1 C420jpeg\n".to_vec();
        for frame in 0..10u8 {
            y4m.extend_from_slice(b"FRAME\n");
            y4m.extend(std::iter::repeat_n(40 + frame * 16, w * h));
            y4m.extend(std::iter::repeat_n(128u8, w * h / 2));
        }
        y4m
    }

    /// Exercise the real player thread, authenticated stream and first frame.
    /// The local server uses generated frames and no Jellyfin account.
    #[tokio::test]
    async fn video_starts_from_an_authenticated_http_stream() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let Some(lib) = std::env::var_os("CRUSTYFIN_TEST_LIBMPV") else { return };
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/video.y4m", server.local_addr().unwrap());
        let start = std::time::Instant::now();
        let player = InbuiltMpvPlayer::start_with_loader(video_request(&url), move || {
            LibMpvApi::load(Path::new(&lib))
        }).unwrap();
        let returned = start.elapsed();
        let timeout = Duration::from_secs(12);
        tokio::time::timeout(timeout, async {
            let (mut stream, _) = server.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                assert!(request.len() < 8192 && stream.read_buf(&mut request).await.unwrap() > 0);
            }
            let request = String::from_utf8(request).unwrap();
            assert!(request.starts_with("GET /video.y4m HTTP/"));
            assert!(request.contains("Token=\"test-token\""));
            let data = test_y4m();
            let header = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", data.len());
            stream.write_all(header.as_bytes()).await.unwrap();
            stream.write_all(&data).await.unwrap();
            drop(stream);
            loop {
                let snap = player.snapshot();
                assert!(snap.error.is_none(), "{:?}", snap.error);
                if snap.file_loaded && player.frame_seq() > 0 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }).await.unwrap_or_else(|_| panic!("No first frame: {:?}", player.snapshot().error));
        eprintln!("Returned in {returned:?}, first local frame in {:?}", start.elapsed());
        player.shutdown();
    }

    fn sound_file(url: &str, streamed: bool, otherwise: StartTracks) -> AudioFile {
        use futures::FutureExt as _;
        AudioFile {
            url: url.into(),
            title: "Ukrainian".into(),
            lang: Some("ukr".into()),
            ask: async move { streamed }.boxed(),
            otherwise,
            command_line_id: 1,
        }
    }

    #[test]
    fn a_sound_file_the_server_wont_stream_gives_way_to_the_tracks_inside() {
        let otherwise = StartTracks {
            audio_id: Some("2".into()),
            subtitle_id: Some("1".into()),
            subtitle_hidden: true,
            ..Default::default()
        };
        let mut req = video_request("http://s/video");
        req.audio_id = Some("no".into());
        req.subtitle_id = Some("no".into());
        req.external_subtitles = vec![ExternalSubtitle {
            url: "http://s/sub.srt".into(),
            title: "Ukrainian".into(),
            lang: Some("ukr".into()),
            mpv_track_id: 2,
            select: true,
        }];
        let url = "http://s/Audio/film/master.m3u8";

        req.audio_file = Some(sound_file(url, true, otherwise.clone()));
        let snapshot = Mutex::new(PlayerSnapshot::default());
        let (_open, mut closed) = oneshot::channel();
        let added = settle_audio_file(&mut req, &snapshot, &mut closed).expect("the server streams it");
        assert_eq!((added.url.as_str(), added.otherwise.as_deref()), (url, Some("2")));
        assert_eq!(req.audio_id.as_deref(), Some("no"), "until it is added");
        assert!(req.external_subtitles[0].select);
        assert!(snapshot.lock().unwrap().notice.is_none());

        req.audio_file = Some(sound_file(url, false, otherwise));
        assert!(settle_audio_file(&mut req, &snapshot, &mut closed).is_none());
        assert_eq!(
            (req.audio_id.as_deref(), req.subtitle_id.as_deref(), req.subtitle_hidden),
            (Some("2"), Some("1"), true)
        );
        assert!(!req.external_subtitles[0].select);
        let s = snapshot.lock().unwrap();
        assert_eq!((s.aid.as_str(), s.sid.as_str(), s.sub_visible), ("2", "1", false));
        assert_eq!(s.notice.as_deref(), Some(audio_file_refused().as_str()));
    }

    /// Plays `frames` with the sound file at `path` of the same local server, which answers 404 for
    /// any other path. Returns once the player has settled what it plays, with the requests sent.
    async fn play_with_sound_file(lib: std::ffi::OsString, path: &str) -> (InbuiltMpvPlayer, Vec<String>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let dir = std::env::temp_dir().join(format!("crustyfin-libmpv-dub-{}-{}", std::process::id(), path.len()));
        std::fs::create_dir_all(&dir).unwrap();
        write_test_wav(&dir.join("dub.wav"));
        let dub = std::fs::read(dir.join("dub.wav")).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        // Long enough for the sound file to be added before it ends.
        let mut video = b"YUV4MPEG2 W64 H36 F25:1 Ip A1:1 C420jpeg\n".to_vec();
        for frame in 0..250u32 {
            video.extend_from_slice(b"FRAME\n");
            video.extend(std::iter::repeat_n((frame % 200) as u8 + 20, 64 * 36));
            video.extend(std::iter::repeat_n(128u8, 64 * 36 / 2));
        }
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = server.accept().await {
                let (video, dub, log) = (video.clone(), dub.clone(), log.clone());
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                        if stream.read_buf(&mut request).await.unwrap_or(0) == 0 {
                            return;
                        }
                    }
                    let request = String::from_utf8_lossy(&request).to_string();
                    let (status, body) = match request.split_whitespace().nth(1) {
                        Some("/video.y4m") => ("200 OK", video),
                        Some("/dub.wav") => ("200 OK", dub),
                        _ => ("404 Not Found", Vec::new()),
                    };
                    log.lock().unwrap().push(request);
                    let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(&body).await;
                });
            }
        });
        let mut req = video_request(&format!("{base}/video.y4m"));
        req.audio_id = Some("no".into());
        let otherwise = StartTracks { audio_id: Some("auto".into()), ..Default::default() };
        req.audio_file = Some(sound_file(&format!("{base}{path}"), true, otherwise));
        let player = InbuiltMpvPlayer::start_with_loader(req, move || LibMpvApi::load(Path::new(&lib))).unwrap();
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                let snap = player.snapshot();
                assert!(snap.error.is_none(), "{:?}", snap.error);
                let added = snap.tracks.iter().any(|t| t.track_type == "audio" && t.selected);
                if snap.file_loaded && (added || snap.notice.is_some()) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("Nothing settled: {:?}", player.snapshot()));
        let seen = seen.lock().unwrap().clone();
        (player, seen)
    }

    /// A dub stored beside the video is fetched on its own, with the same sign-in, and plays.
    #[tokio::test]
    async fn a_sound_file_is_added_to_the_stream_and_plays() {
        let Some(lib) = std::env::var_os("CRUSTYFIN_TEST_LIBMPV") else { return };
        let (player, seen) = play_with_sound_file(lib, "/dub.wav").await;
        let snap = player.snapshot();
        let audio: Vec<_> = snap.tracks.iter().filter(|t| t.track_type == "audio").collect();
        assert_eq!(audio.len(), 1, "{audio:?}");
        assert!(audio[0].selected && audio[0].external_file.as_deref().is_some_and(|f| f.ends_with("/dub.wav")));
        assert_eq!((audio[0].title.as_deref(), audio[0].lang.as_deref()), (Some("Ukrainian"), Some("ukr")));
        assert!(player.take_notice().is_none());
        let dub = seen.iter().find(|r| r.starts_with("GET /dub.wav ")).expect("the dub was fetched");
        assert!(dub.contains("Token=\"test-token\""), "{dub}");
        player.shutdown();
    }

    /// One that doesn't load leaves the viewer told, with the sound the stream has.
    #[tokio::test]
    async fn a_sound_file_that_doesnt_load_is_told_of() {
        let Some(lib) = std::env::var_os("CRUSTYFIN_TEST_LIBMPV") else { return };
        let (player, _) = play_with_sound_file(lib, "/gone.wav").await;
        let notice = player.take_notice().expect("the viewer is told");
        assert!(notice.contains("didn't load"), "{notice}");
        assert!(player.take_notice().is_none(), "once");
        player.shutdown();
    }

    fn load_file(api: &LibMpvApi, mpv: *mut MpvHandle, file: &Path) {
        let cmd = CString::new("loadfile").unwrap();
        let url = CString::new(file.to_str().unwrap()).unwrap();
        let args = [cmd.as_ptr(), url.as_ptr(), ptr::null()];
        let rc = unsafe { (api.command)(mpv, args.as_ptr()) };
        assert!(rc >= 0, "loadfile failed: {}", api.err_msg(rc));
    }

    fn wait_for_event(api: &LibMpvApi, mpv: *mut MpvHandle, wanted: c_int) -> *mut MpvEvent {
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while std::time::Instant::now() < deadline {
            let event = unsafe { (api.wait_event)(mpv, 0.5) };
            let id = unsafe { (*event).event_id };
            if id == wanted {
                return event;
            }
            assert_ne!(
                id, MPV_EVENT_SHUTDOWN,
                "mpv shut down waiting for event {wanted}"
            );
        }
        panic!("mpv sent no event {wanted} within 20 s");
    }

    /// Plays a tone and renders a video frame with the libmpv at `CRUSTYFIN_TEST_LIBMPV`, the way
    /// the music player and the software renderer do. The macOS release job points it at the
    /// libmpv shipped in the app; without it the test does nothing.
    #[test]
    fn a_named_libmpv_plays_audio_and_renders_video() {
        let Some(lib) = std::env::var_os("CRUSTYFIN_TEST_LIBMPV") else {
            return;
        };
        let api = LibMpvApi::load(Path::new(&lib)).unwrap_or_else(|e| panic!("{e:#}"));
        let dir =
            std::env::temp_dir().join(format!("crustyfin-libmpv-play-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (wav, y4m) = (dir.join("tone.wav"), dir.join("frames.y4m"));
        write_test_wav(&wav);
        std::fs::write(&y4m, test_y4m()).unwrap();

        unsafe {
            let mpv = (api.create)();
            assert!(!mpv.is_null());
            api.set_opt(mpv, "vo", "null").unwrap();
            api.set_opt(mpv, "ao", "null").unwrap();
            assert!((api.initialize)(mpv) >= 0, "mpv_initialize failed");
            load_file(&api, mpv, &wav);
            let event = wait_for_event(&api, mpv, MPV_EVENT_END_FILE);
            let end = &*((*event).data as *const MpvEventEndFile);
            assert_eq!(
                (end.reason, end.error),
                (0, 0),
                "the tone didn't play to the end: {}",
                api.err_msg(end.error)
            );
            (api.terminate_destroy)(mpv);

            let mpv = (api.create)();
            assert!(!mpv.is_null());
            api.set_opt(mpv, "vo", "libmpv").unwrap();
            api.set_opt(mpv, "ao", "null").unwrap();
            assert!((api.initialize)(mpv) >= 0, "mpv_initialize failed");
            let api_sw = CString::new("sw").unwrap();
            let mut create = [
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_API_TYPE,
                    data: api_sw.as_ptr() as *mut c_void,
                },
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_INVALID,
                    data: ptr::null_mut(),
                },
            ];
            let mut ctx: *mut MpvRenderContext = ptr::null_mut();
            let rc = (api.render_context_create)(&mut ctx, mpv, create.as_mut_ptr());
            assert!(
                rc >= 0 && !ctx.is_null(),
                "software renderer: {}",
                api.err_msg(rc)
            );
            load_file(&api, mpv, &y4m);
            wait_for_event(&api, mpv, MPV_EVENT_FILE_LOADED);
            let (w, h) = (64u32, 36u32);
            let mut stride = sw_stride_for_width(w);
            let mut pixels = vec![0u8; stride * h as usize];
            let mut size = [w as c_int, h as c_int];
            let format = CString::new("bgra").unwrap();
            let mut render = [
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_SW_SIZE,
                    data: size.as_mut_ptr() as *mut c_void,
                },
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_SW_FORMAT,
                    data: format.as_ptr() as *mut c_void,
                },
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_SW_STRIDE,
                    data: (&mut stride as *mut usize) as *mut c_void,
                },
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_SW_POINTER,
                    data: pixels.as_mut_ptr() as *mut c_void,
                },
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_INVALID,
                    data: ptr::null_mut(),
                },
            ];
            let rc = (api.render_context_render)(ctx, render.as_mut_ptr());
            assert!(rc >= 0, "software render failed: {}", api.err_msg(rc));
            (api.render_context_free)(ctx);
            (api.terminate_destroy)(mpv);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_first_copy_that_loads_wins_and_otherwise_the_preferred_copys_error_shows() {
        let load = |p: &Path| -> Result<String> {
            if p.ends_with("good") {
                Ok(p.display().to_string())
            } else {
                bail!("{} is broken", p.display())
            }
        };
        let some_broken = [Path::new("first"), Path::new("good"), Path::new("last")];
        assert_eq!(first_that_loads(some_broken, load).unwrap(), "good");
        let all_broken = [Path::new("first"), Path::new("last")];
        assert_eq!(
            first_that_loads(all_broken, load).unwrap_err().to_string(),
            "first is broken"
        );
        assert_eq!(
            first_that_loads([], load).unwrap_err().to_string(),
            LIBMPV_NOT_INSTALLED
        );
    }

    #[test]
    fn maps_hwdec_modes_to_copyback_for_sw_render() {
        assert_eq!(inbuilt_hwdec_option("nvdec"), "nvdec-copy");
        assert_eq!(inbuilt_hwdec_option("d3d11va"), "d3d11va-copy");
        assert_eq!(inbuilt_hwdec_option("videotoolbox"), "videotoolbox-copy");
        assert_eq!(inbuilt_hwdec_option("auto-safe"), "auto-copy");
        assert_eq!(inbuilt_hwdec_option("no"), "no");
    }

    #[test]
    fn maps_hwdec_modes_for_d3d11_render_backend() {
        assert_eq!(inbuilt_hwdec_option_for_d3d11("d3d11va"), "d3d11va");
        assert_eq!(inbuilt_hwdec_option_for_d3d11("auto-safe"), "auto-safe");
        assert_eq!(inbuilt_hwdec_option_for_d3d11("nvdec"), "nvdec-copy");
        assert_eq!(inbuilt_hwdec_option_for_d3d11("vulkan"), "vulkan-copy");
        assert_eq!(inbuilt_hwdec_option_for_d3d11("no"), "no");
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn d3d11_render_backend_renders_accurate_bgra_pixels_with_installed_libmpv() {
        let Some((lib_path, _)) = crate::backend::mpv_runner::find_libmpv_library() else {
            return;
        };
        let api = LibMpvApi::load(&lib_path).expect("libmpv should load");
        let mut d3d11 =
            d3d11_backend::D3d11Renderer::create().expect("D3D11 device should initialize");
        let mpv = unsafe { (api.create)() };
        assert!(!mpv.is_null());

        unsafe {
            api.set_opt(mpv, "vo", "libmpv").unwrap();
            let _ = api.set_opt(mpv, "tone-mapping", "auto");
            let _ = api.set_opt(mpv, "gamut-mapping-mode", "auto");
            let _ = api.set_opt(mpv, "hdr-compute-peak", "yes");
            let _ = api.set_opt(mpv, "target-prim", "bt.709");
            let _ = api.set_opt(mpv, "target-trc", "srgb");
            let _ = api.set_opt(mpv, "target-colorspace-hint", "no");
            let _ = api.set_opt(mpv, "background", "color");
            let _ = api.set_opt(mpv, "background-color", "#FF2266CC");
            assert!(
                (api.initialize)(mpv) >= 0,
                "mpv_initialize should succeed for d3d11 test"
            );

            let api_d3d11 = CString::new("d3d11").unwrap();
            let mut d3d11_init = MpvD3d11InitParams {
                device: d3d11.device_raw(),
            };
            let mut params = [
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_API_TYPE,
                    data: api_d3d11.as_ptr() as *mut c_void,
                },
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_D3D11_INIT_PARAMS,
                    data: (&mut d3d11_init as *mut MpvD3d11InitParams) as *mut c_void,
                },
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_INVALID,
                    data: ptr::null_mut(),
                },
            ];
            let mut render_ctx: *mut MpvRenderContext = ptr::null_mut();
            let rc_r = (api.render_context_create)(&mut render_ctx, mpv, params.as_mut_ptr());
            assert!(
                rc_r >= 0 && !render_ctx.is_null(),
                "mpv_render_context_create(d3d11) failed: {}",
                api.err_msg(rc_r)
            );

            let frame = d3d11
                .render_frame(&api, render_ctx, 320, 180)
                .expect("d3d11 render_frame should produce BGRA pixels");
            assert_eq!(frame.bgra.len(), 320 * 180 * 4);
            let center = ((90 * 320) + 160) * 4;
            let (b, g, r, a) = (
                frame.bgra[center],
                frame.bgra[center + 1],
                frame.bgra[center + 2],
                frame.bgra[center + 3],
            );
            // #FF2266CC in BGRA: B ≈ 0xCC (204), G ≈ 0x66 (102), R ≈ 0x22 (34), A = 0xFF (255)
            assert_eq!(a, 255, "alpha must be opaque");
            assert!(b > 170 && r < 60 && g > 70 && g < 130, "unexpected BGRA: {:?}", (b, g, r, a));

            (api.render_context_free)(render_ctx);
            (api.terminate_destroy)(mpv);
        }
    }

    #[test]
    fn aligns_render_dimensions_to_64_byte_stride() {
        let (w, h) = clamp_render_dimensions(3840, 2160, GPU_RENDER_MAX);
        assert_eq!((w, h), (3840, 2160));
        assert_eq!(sw_stride_for_width(w) % 64, 0);

        let (cw, ch) = clamp_render_dimensions(7680, 4320, GPU_RENDER_MAX);
        assert_eq!((cw, ch), (3840, 2160));
        assert_eq!(sw_stride_for_width(cw) % 64, 0);

        // The software path re-clamps the GPU-sized target down to 1080p.
        assert_eq!(clamp_render_dimensions(w, h, SW_RENDER_MAX), (1920, 1080));
        assert_eq!(clamp_render_dimensions(2880, 1800, SW_RENDER_MAX), (1728, 1080));

        let (lw, lh) = clamp_render_dimensions(1366, 768, SW_RENDER_MAX);
        assert_eq!((lw, lh), (1366, 768));
        assert_eq!(sw_stride_for_width(lw) % 64, 0);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn high_quality_scaler_options_apply_in_installed_libmpv() {
        let Some((lib_path, _)) = crate::backend::mpv_runner::find_libmpv_library() else {
            return;
        };
        let api = LibMpvApi::load(&lib_path).expect("libmpv should load");
        let mpv = unsafe { (api.create)() };
        assert!(!mpv.is_null());

        unsafe {
            api.set_opt(mpv, "vo", "null").unwrap();
            api.set_opt(mpv, "ao", "null").unwrap();
            // Production ignores failures here, so check every option is accepted.
            let all_opts = SCALER_OPTIONS
                .iter()
                .chain(SW_SCALER_OPTIONS)
                .chain(&[("fbo-format", "rgba16f")]);
            for (name, val) in all_opts {
                if let Err(e) = api.set_opt(mpv, name, val) {
                    panic!("libmpv rejected {name}={val}: {e:#}");
                }
            }
            assert!(
                (api.initialize)(mpv) >= 0,
                "mpv_initialize failed with high-quality scaler options"
            );
            (api.terminate_destroy)(mpv);
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn subtitle_style_and_cache_properties_apply_cleanly_in_installed_libmpv() {
        use crate::backend::models::{SubtitleBgStyle, SubtitleColorPreset, SubtitleSizePreset};

        let Some((lib_path, _)) = crate::backend::mpv_runner::find_libmpv_library() else {
            return;
        };
        let api = LibMpvApi::load(&lib_path).expect("libmpv should load");
        let mpv = unsafe { (api.create)() };
        assert!(!mpv.is_null());

        unsafe {
            api.set_opt(mpv, "vo", "null").unwrap();
            api.set_opt(mpv, "ao", "null").unwrap();
            assert!((api.initialize)(mpv) >= 0);

            api.observe(mpv, 11, "demuxer-cache-duration", MPV_FORMAT_DOUBLE);
            api.observe(mpv, 12, "demuxer-cache-time", MPV_FORMAT_DOUBLE);

            for size in SubtitleSizePreset::all() {
                let mut val = size.scale();
                let cp = CString::new("sub-scale").unwrap();
                let rc = (api.set_property)(
                    mpv,
                    cp.as_ptr(),
                    MPV_FORMAT_DOUBLE,
                    (&mut val as *mut f64) as *mut c_void,
                );
                assert!(rc >= 0, "sub-scale failed for {:?}: {}", size, api.err_msg(rc));
                let got = api.get_prop_f64(mpv, "sub-scale").expect("sub-scale readable");
                assert!((got - val).abs() < 0.01);
            }

            for bg in SubtitleBgStyle::all() {
                let (border_style, back_color, border_size, shadow_off) = bg.mpv_params();
                for (prop, v) in [
                    ("sub-border-style", border_style),
                    ("sub-back-color", back_color),
                    ("sub-border-size", border_size),
                    ("sub-shadow-offset", shadow_off),
                ] {
                    let cp = CString::new(prop).unwrap();
                    let cv = CString::new(v).unwrap();
                    let rc = (api.set_property_string)(mpv, cp.as_ptr(), cv.as_ptr());
                    assert!(
                        rc >= 0,
                        "{}={:?} failed for {:?}: {}",
                        prop,
                        v,
                        bg,
                        api.err_msg(rc)
                    );
                }
                let got_style = api.get_prop_str(mpv, "sub-border-style");
                assert_eq!(got_style.as_deref(), Some(border_style));
            }

            for font in [Some("Comic Sans MS"), Some("游ゴシック"), None] {
                let mut taken = Vec::new();
                set_subtitle_font(font, |name, value| {
                    let (cp, cv) = (CString::new(name).unwrap(), CString::new(value).unwrap());
                    let ok = (api.set_property_string)(mpv, cp.as_ptr(), cv.as_ptr()) >= 0;
                    taken.push(ok);
                    ok
                });
                assert_eq!(taken.last(), Some(&true), "{font:?}: {taken:?}");
                let got = api.get_prop_str(mpv, "sub-font");
                assert_eq!(got.as_deref(), Some(font.unwrap_or(MPV_SUB_FONT)));
            }

            for col in SubtitleColorPreset::all() {
                let cp = CString::new("sub-color").unwrap();
                let cv = CString::new(col.mpv_hex()).unwrap();
                let rc = (api.set_property_string)(mpv, cp.as_ptr(), cv.as_ptr());
                assert!(
                    rc >= 0,
                    "sub-color={} failed for {:?}: {}",
                    col.mpv_hex(),
                    col,
                    api.err_msg(rc)
                );
            }

            (api.terminate_destroy)(mpv);
        }
    }

    #[test]
    fn a_subtitle_font_goes_to_plain_and_to_ass_subtitles() {
        let given = |font: Option<&str>, old_mpv: bool| {
            let mut given = Vec::new();
            set_subtitle_font(font, |name, value| {
                let known = !(old_mpv && name == "sub-ass-style-overrides");
                if known {
                    given.push(format!("{name}={value}"));
                }
                known
            });
            given
        };
        assert_eq!(
            given(Some("Segoe UI"), false),
            ["sub-font=Segoe UI", "sub-ass-style-overrides=FontName=Segoe UI"]
        );
        assert_eq!(
            given(Some("Segoe UI"), true),
            ["sub-font=Segoe UI", "sub-ass-force-style=FontName=Segoe UI"]
        );
        // Their own fonts again.
        assert_eq!(given(None, false), ["sub-font=sans-serif", "sub-ass-style-overrides="]);
    }

    #[test]
    fn builds_http_headers_without_comma_splitting() {
        assert_eq!(
            build_mpv_http_header_fields("secret123"),
            Some("Authorization: MediaBrowser Token=\"secret123\"".to_string())
        );
        assert_eq!(build_mpv_http_header_fields("   "), None);
        assert_eq!(build_mpv_http_header_fields("tok\r\nEvil: 1"), None);
        assert_eq!(build_mpv_http_header_fields("tok,Host: evil.com"), None);
        assert_eq!(build_mpv_http_header_fields("tok\"evil"), None);
    }

    #[test]
    fn detects_spdif_pcm_fallback_log_message() {
        assert!(is_spdif_pcm_fallback_log("Falling back to PCM output.\n"));
        assert!(!is_spdif_pcm_fallback_log("AO: [wasapi] 48000Hz"));
    }

    /// The OpenGL renderer with the libmpv at `CRUSTYFIN_TEST_LIBMPV`, on Mesa's software EGL
    /// device, which needs no graphics card. The renderer's failure switches are global, so these
    /// tests take turns. Without the variable they do nothing.
    #[cfg(target_os = "linux")]
    mod gl_renderer {
        use super::super::gl_test_hooks as hooks;
        use super::*;

        /// One test at a time, even without `--test-threads=1`.
        static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

        /// This test's turn. Clears the failure switches when the test ends, passed or not,
        /// before the next one starts.
        struct Hooks {
            _turn: std::sync::MutexGuard<'static, ()>,
        }

        impl Drop for Hooks {
            fn drop(&mut self) {
                hooks::reset();
            }
        }

        fn software_device() -> Hooks {
            let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
            let _ = env_logger::builder()
                .is_test(true)
                .filter_level(log::LevelFilter::Info)
                .try_init();
            hooks::reset();
            hooks::SOFTWARE_DEVICE.store(true, Ordering::SeqCst);
            Hooks { _turn: turn }
        }

        /// Red, green, blue and white quarters (top left, top right, bottom left, bottom right)
        /// in 4:4:4, so no colour bleeds across the middle. BT.601 limited range, which mpv
        /// assumes for video this small.
        fn quarters_video(frames: u32) -> Vec<u8> {
            let (w, h) = (128usize, 72usize);
            const RED: [u8; 3] = [81, 90, 240];
            const GREEN: [u8; 3] = [145, 54, 34];
            const BLUE: [u8; 3] = [41, 240, 110];
            const WHITE: [u8; 3] = [235, 128, 128];
            let mut planes = [vec![0u8; w * h], vec![0u8; w * h], vec![0u8; w * h]];
            for y in 0..h {
                for x in 0..w {
                    let yuv = match (x < w / 2, y < h / 2) {
                        (true, true) => RED,
                        (false, true) => GREEN,
                        (true, false) => BLUE,
                        (false, false) => WHITE,
                    };
                    for (plane, value) in planes.iter_mut().zip(yuv) {
                        plane[y * w + x] = value;
                    }
                }
            }
            let mut y4m = format!("YUV4MPEG2 W{w} H{h} F25:1 Ip A1:1 C444\n").into_bytes();
            for _ in 0..frames {
                y4m.extend_from_slice(b"FRAME\n");
                for plane in &planes {
                    y4m.extend_from_slice(plane);
                }
            }
            y4m
        }

        /// Serves `data` to every request, on a local port. No Jellyfin is involved.
        async fn serve(data: Vec<u8>) -> String {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/quarters.y4m", server.local_addr().unwrap());
            tokio::spawn(async move {
                while let Ok((mut stream, _)) = server.accept().await {
                    let data = data.clone();
                    tokio::spawn(async move {
                        let mut request = Vec::new();
                        while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                            if stream.read_buf(&mut request).await.unwrap_or(0) == 0 {
                                return;
                            }
                        }
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            data.len()
                        );
                        let _ = stream.write_all(head.as_bytes()).await;
                        let _ = stream.write_all(&data).await;
                    });
                }
            });
            url
        }

        fn start(url: &str, lib: &std::ffi::OsStr) -> InbuiltMpvPlayer {
            let mut req = video_request(url);
            req.gpu_renderer = true;
            let lib = lib.to_owned();
            let player =
                InbuiltMpvPlayer::start_with_loader(req, move || LibMpvApi::load(Path::new(&lib)))
                    .unwrap();
            // The renderer's counters reach the snapshot, and the GPU and read-back are timed apart.
            player.set_stats_enabled(true);
            player
        }

        /// The colour at the middle of each quarter, as RGBA.
        fn quarters(frame: &RawVideoFrame) -> [[u8; 4]; 4] {
            let (w, h) = (frame.width as usize, frame.height as usize);
            [(w / 4, h / 4), (w * 3 / 4, h / 4), (w / 4, h * 3 / 4), (w * 3 / 4, h * 3 / 4)].map(
                |(x, y)| {
                    let i = (y * w + x) * 4;
                    let px = &frame.bgra[i..i + 4];
                    [px[2], px[1], px[0], px[3]]
                },
            )
        }

        fn is_pattern(rgba: [[u8; 4]; 4]) -> bool {
            let only = |c: [u8; 4], channel: usize| {
                (0..3).all(|i| if i == channel { c[i] > 160 } else { c[i] < 90 })
            };
            rgba.iter().all(|c| c[3] == 255)
                && only(rgba[0], 0)
                && only(rgba[1], 1)
                && only(rgba[2], 2)
                && rgba[3][..3].iter().all(|&v| v > 200)
        }

        /// The frame as 32 × 18 letters, one for the colour at the middle of each cell: R, G, B
        /// and W for the quarters' colours, K for black, `.` for anything else. Shows a frame that
        /// is drawn in part, or at another size.
        fn picture_map(frame: &RawVideoFrame) -> String {
            let (w, h) = (frame.width as usize, frame.height as usize);
            let (cols, rows) = (32, 18);
            let mut map = String::new();
            for row in 0..rows {
                for col in 0..cols {
                    let (x, y) = ((col * 2 + 1) * w / (cols * 2), (row * 2 + 1) * h / (rows * 2));
                    let i = (y * w + x) * 4;
                    let (b, g, r) = (frame.bgra[i], frame.bgra[i + 1], frame.bgra[i + 2]);
                    let hi = |v: u8| v > 160;
                    let lo = |v: u8| v < 90;
                    map.push(match (r, g, b) {
                        _ if hi(r) && lo(g) && lo(b) => 'R',
                        _ if lo(r) && hi(g) && lo(b) => 'G',
                        _ if lo(r) && lo(g) && hi(b) => 'B',
                        _ if r > 200 && g > 200 && b > 200 => 'W',
                        _ if r < 8 && g < 8 && b < 8 => 'K',
                        _ => '.',
                    });
                }
                map.push('\n');
            }
            map
        }

        /// Each channel's largest and mean value (R, G, B, A), and how many pixels aren't black.
        fn channel_stats(frame: &RawVideoFrame) -> String {
            let mut max = [0u8; 4];
            let mut sum = [0u64; 4];
            let mut lit = 0usize;
            for px in frame.bgra.chunks_exact(4) {
                let rgba = [px[2], px[1], px[0], px[3]];
                for c in 0..4 {
                    max[c] = max[c].max(rgba[c]);
                    sum[c] += rgba[c] as u64;
                }
                if rgba[..3] != [0, 0, 0] {
                    lit += 1;
                }
            }
            let n = (frame.bgra.len() / 4).max(1) as f64;
            let mean = sum.map(|s| (s as f64 / n * 100.0).round() / 100.0);
            format!("RGBA largest {max:?}, mean {mean:?}; {lit} of {n} pixels not black\n")
        }

        /// Waits for a frame of `w` × `h` showing the quarters the right way up.
        async fn wait_for_pattern(player: &InbuiltMpvPlayer, w: u32, h: u32) {
            let mut last = None;
            // Frames taken, by size, and how many of this size were all black.
            let mut sizes: std::collections::BTreeMap<(u32, u32), u32> = Default::default();
            let mut black = 0;
            let found = tokio::time::timeout(Duration::from_secs(30), async {
                loop {
                    let snap = player.snapshot();
                    assert!(snap.error.is_none(), "{:?}", snap.error);
                    if let Some(frame) = player.take_latest_frame() {
                        assert_eq!(frame.bgra.len(), frame.width as usize * frame.height as usize * 4);
                        *sizes.entry((frame.width, frame.height)).or_default() += 1;
                        if (frame.width, frame.height) == (w, h) {
                            let rgb = quarters(&frame);
                            if is_pattern(rgb) {
                                return;
                            }
                            if frame.bgra.chunks_exact(4).all(|px| px[..3] == [0, 0, 0]) {
                                black += 1;
                            }
                            last = Some((rgb, picture_map(&frame) + &channel_stats(&frame)));
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await;
            if found.is_err() {
                let (rgba, map) = last.unzip();
                panic!(
                    "no {w}x{h} frame with the quarters (RGBA); the last had {rgba:?}. Frames taken \
                     by size: {sizes:?}, {black} of this size all black. The last:\n{}{:#?}",
                    map.unwrap_or_default(),
                    player.snapshot()
                );
            }
        }

        async fn wait_until(player: &InbuiltMpvPlayer, what: &str, done: impl Fn(&PlayerSnapshot) -> bool) {
            let waited = tokio::time::timeout(Duration::from_secs(30), async {
                while !done(&player.snapshot()) {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await;
            assert!(waited.is_ok(), "{what}: {:?}", player.snapshot());
        }

        #[tokio::test]
        async fn shows_the_picture_the_right_way_up_at_any_size() {
            let Some(lib) = std::env::var_os("CRUSTYFIN_TEST_LIBMPV") else { return };
            let _hooks = software_device();
            let url = serve(quarters_video(50)).await;
            let player = start(&url, &lib);
            player.set_target_size(640, 360);
            wait_for_pattern(&player, 640, 360).await;
            // A paused video draws again at the new size, with no new frame from the decoder.
            player.set_paused(true);
            wait_until(&player, "the pause", |s| s.paused).await;
            for (w, h) in [(320, 180), (1920, 1080)] {
                player.set_target_size(w, h);
                wait_for_pattern(&player, w, h).await;
            }
            let snap = player.snapshot();
            assert_eq!(snap.renderer.kind, Some(RendererKind::OpenGl));
            eprintln!("GL renderer: {}", snap.renderer.gl_renderer.unwrap_or_default());
            player.shutdown();
        }

        /// The time each frame is due comes from mpv in a unit its header gets wrong, so this
        /// checks it with a real one: this small, nearly every frame is drawn before its time.
        #[tokio::test]
        async fn frames_wait_for_the_time_mpv_gives_them() {
            let Some(lib) = std::env::var_os("CRUSTYFIN_TEST_LIBMPV") else { return };
            let _hooks = software_device();
            let url = serve(quarters_video(75)).await;
            let player = start(&url, &lib);
            player.set_target_size(320, 180);
            let counters = player.counters.clone();
            let count = |c: &AtomicU64| c.load(Ordering::Relaxed);
            let began = Instant::now();
            while count(&counters.held) + count(&counters.late) < 50 {
                assert!(began.elapsed() < Duration::from_secs(30), "{:?}", player.snapshot());
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            let (held, late) = (count(&counters.held), count(&counters.late));
            eprintln!("GL pacing: {held} frames held, {late} late");
            assert!(held > late * 2, "{held} frames held, {late} late");
            player.shutdown();
        }

        #[tokio::test]
        async fn a_failure_once_the_render_context_exists_falls_back_to_software() {
            let Some(lib) = std::env::var_os("CRUSTYFIN_TEST_LIBMPV") else { return };
            let _hooks = software_device();
            hooks::FAIL_TEST_RENDER.store(true, Ordering::SeqCst);
            let url = serve(quarters_video(50)).await;
            let player = start(&url, &lib);
            player.set_target_size(640, 360);
            wait_for_pattern(&player, 640, 360).await;
            assert!(hooks::TEST_RENDER_FAILED.load(Ordering::SeqCst), "the GL renderer was tried");
            assert_eq!(player.snapshot().renderer.kind, Some(RendererKind::Software));
            assert!(
                !GL_RENDERER_FAILED.load(Ordering::SeqCst),
                "only a failure during playback gives up the GPU renderer for later videos"
            );
            player.shutdown();
        }

        #[tokio::test]
        async fn a_failure_while_the_video_plays_holds_it_paused_with_the_reason() {
            let Some(lib) = std::env::var_os("CRUSTYFIN_TEST_LIBMPV") else { return };
            let _hooks = software_device();
            hooks::FAIL_AFTER_FRAMES.store(5, Ordering::SeqCst);
            // Ten seconds, so it still plays when the frames start failing.
            let url = serve(quarters_video(250)).await;
            let player = start(&url, &lib);
            player.set_target_size(640, 360);
            let reason = gpu_renderer_failed_message();
            wait_until(&player, "the hold", |s| s.paused && s.error.as_deref() == Some(reason.as_str())).await;
            assert!(GL_RENDERER_FAILED.load(Ordering::SeqCst));
            let held = player.snapshot().position_secs;
            player.set_paused(false);
            player.toggle_pause();
            player.frame_step(true);
            player.seek_absolute(5.0);
            player.seek_relative(3.0);
            tokio::time::sleep(Duration::from_secs(1)).await;
            let snap = player.snapshot();
            assert!(snap.paused && !snap.buffering && !snap.eof_reached, "{snap:?}");
            assert_eq!(snap.error.as_deref(), Some(reason.as_str()));
            // Within a frame (0.04 s) and rounding.
            assert!((snap.position_secs - held).abs() < 0.1, "moved from {held} to {}", snap.position_secs);
            player.shutdown();

            // The next video doesn't try the GPU renderer again.
            let player = start(&url, &lib);
            player.set_target_size(640, 360);
            wait_for_pattern(&player, 640, 360).await;
            assert_eq!(player.snapshot().renderer.kind, Some(RendererKind::Software));
            player.shutdown();
        }

        #[tokio::test]
        async fn two_videos_can_use_the_gpu_renderer_at_once() {
            let Some(lib) = std::env::var_os("CRUSTYFIN_TEST_LIBMPV") else { return };
            let _hooks = software_device();
            let url = serve(quarters_video(50)).await;
            let first = start(&url, &lib);
            let second = start(&url, &lib);
            first.set_target_size(640, 360);
            second.set_target_size(320, 180);
            wait_for_pattern(&first, 640, 360).await;
            wait_for_pattern(&second, 320, 180).await;
            for player in [&first, &second] {
                assert_eq!(player.snapshot().renderer.kind, Some(RendererKind::OpenGl));
            }
            first.shutdown();
            // The second still draws once the first has gone.
            second.set_target_size(480, 270);
            wait_for_pattern(&second, 480, 270).await;
            second.shutdown();
        }

        /// The next episode: the next video starts while the last one is still closing.
        #[tokio::test]
        async fn the_next_video_starts_while_the_last_one_closes() {
            let Some(lib) = std::env::var_os("CRUSTYFIN_TEST_LIBMPV") else { return };
            let _hooks = software_device();
            let url = serve(quarters_video(250)).await;
            let last = start(&url, &lib);
            last.set_target_size(640, 360);
            wait_for_pattern(&last, 640, 360).await;
            let next = start(&url, &lib);
            next.set_target_size(640, 360);
            last.shutdown();
            wait_for_pattern(&next, 640, 360).await;
            assert_eq!(next.snapshot().renderer.kind, Some(RendererKind::OpenGl));
            next.shutdown();
        }
    }
}

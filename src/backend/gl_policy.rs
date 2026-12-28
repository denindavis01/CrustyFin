//! What the built-in player's OpenGL renderer on Linux decides (#19): when it runs, the options it
//! gives mpv, and what a failure means. Kept apart from the libmpv and EGL code, so the rules can
//! be tested on every platform. The plan is `docs/linux-gl-renderer-plan.md`.

// Only Linux has the renderer; elsewhere only the tests and the control loop use this.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::time::{Duration, Instant};

use super::inbuilt_player::inbuilt_hwdec_option;

/// A libmpv client API version as `mpv_client_api_version()` reports it: major in the high
/// 16 bits, minor in the low 16.
pub const fn mpv_api(major: u64, minor: u64) -> u64 {
    (major << 16) | minor
}

/// The GL path gives `hwdec` a priority list, which needs client API 2.1 (mpv 0.36).
pub fn gl_supported_by(api: u64) -> bool {
    api >= mpv_api(2, 1)
}

/// mpv 0.40 and 0.41, the only releases at client API 2.5, leak one GL fence per frame with the
/// OpenGL render API (mpv #17217, fixed in 0.42).
pub fn leaks_gl_fences(api: u64) -> bool {
    api == mpv_api(2, 5)
}

/// `MPV_RENDER_PARAM_RENDERER` came with client API 2.7 (mpv 0.43).
pub fn takes_renderer_param(api: u64) -> bool {
    api >= mpv_api(2, 7)
}

/// An environment variable set to `0`, `off`, `no` or `false`.
pub fn env_says_off(value: Option<&str>) -> bool {
    value.is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "off" | "no" | "false"
        )
    })
}

/// Which scalers the GL path uses: `CRUSTYFIN_GL_SCALERS`, for the reporter's comparison runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlScalers {
    /// The light set below, the default.
    Light,
    /// mpv's own defaults for the same options.
    Mpv,
}

impl GlScalers {
    pub fn from_env(value: Option<&str>) -> Self {
        match value.map(|v| v.trim().to_ascii_lowercase()) {
            Some(v) if v == "mpv" => Self::Mpv,
            _ => Self::Light,
        }
    }
}

/// Scalers for the GL path. On the reporter's UHD 630 these dropped no frames of a 4K HDR film at
/// 1080p output, where the full set below dropped some.
pub const GL_LIGHT_SCALERS: &[(&str, &str)] = &[
    ("scale", "spline36"),
    ("cscale", "bilinear"),
    ("dscale", "bilinear"),
    ("correct-downscaling", "no"),
    ("linear-downscaling", "no"),
    ("sigmoid-upscaling", "yes"),
];

/// How mpv decodes for the GL renderer, from the decoder chosen in Settings (already resolved for
/// this computer), and which interop it loads to show hardware frames without a copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlDecoding {
    /// mpv's `hwdec`.
    pub hwdec: String,
    /// mpv's `gpu-hwdec-interop`, set before the render context exists.
    pub interop: &'static str,
}

impl GlDecoding {
    /// Whether mpv may show decoded frames straight from VAAPI surfaces.
    pub fn zero_copy(&self) -> bool {
        self.interop == "vaapi"
    }
}

pub fn gl_decoding(resolved_hwdec: &str) -> GlDecoding {
    let l = resolved_hwdec.trim().to_ascii_lowercase();
    let (hwdec, interop) = match l.as_str() {
        // A missing interop device moves mpv on to the next entry: copy-back.
        "vaapi" => ("vaapi,vaapi-copy".to_string(), "vaapi"),
        "" | "auto" | "auto-safe" => ("auto-safe".to_string(), "vaapi"),
        "no" | "off" => ("no".to_string(), "no"),
        // An NVIDIA card decodes and the frame is copied to the GPU that renders.
        "nvdec" | "nvdec-copy" => ("nvdec-copy".to_string(), "no"),
        "vulkan" | "vulkan-copy" => ("vulkan-copy".to_string(), "no"),
        _ => (inbuilt_hwdec_option(resolved_hwdec), "no"),
    };
    GlDecoding { hwdec, interop }
}

/// Whether the video is decoded on the processor by choice. Each decoded picture would have to be
/// uploaded to the GPU, which at 4K takes a weak one longer than the software renderer needs for
/// the whole frame (#19).
pub fn decodes_on_cpu(resolved_hwdec: &str) -> bool {
    gl_decoding(resolved_hwdec).hwdec == "no"
}

/// Renderer names of OpenGL drivers that draw on the CPU: mpv's own list
/// (`video/out/opengl/common.c`) plus swrast and zink. Mesa 24 can hand one out for a GPU's
/// render node (on `virtio_gpu` and `vgem`), so the name is always checked.
pub fn is_software_gl(renderer: Option<&str>) -> bool {
    let Some(name) = renderer else {
        return true;
    };
    let lower = name.to_ascii_lowercase();
    name == "Software Rasterizer"
        || name == "Mesa X11"
        || ["llvmpipe", "softpipe", "swrast", "zink"]
            .iter()
            .any(|s| lower.contains(s))
}

/// mpv's `MPV_LOG_LEVEL_ERROR`. Lower numbers are more severe.
pub const MPV_LOG_LEVEL_ERROR: i32 = 20;

/// What a libmpv log message means for the GL renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlLog {
    Other,
    /// mpv dropped log messages: the oldest ones, so a failure's last line survives.
    Overflow,
    /// A hardware frame couldn't be shown without a copy. Logged on every frame it happens.
    MapFailure,
    /// A shader didn't compile or link: frames come out blue while rendering reports success.
    ShaderFailure,
}

/// The texts mpv logs when a VAAPI frame can't be mapped for rendering (0.37 to 0.42).
const MAP_FAILURES: [&str; 4] = [
    "Mapping hardware decoded surface failed.",
    "mapping VAAPI EGL image failed",
    "unsupported VA image format",
    "Initializing texture for hardware decoding failed.",
];

/// Sorts a libmpv log message. Its text is never shown or passed on: it can hold stream URLs.
pub fn classify_gl_log(prefix: &str, log_level: i32, text: &str) -> GlLog {
    // Logged before any filter: it comes with its own prefix.
    if prefix == "overflow" {
        return GlLog::Overflow;
    }
    if log_level > MPV_LOG_LEVEL_ERROR {
        return GlLog::Other;
    }
    if prefix != "libmpv_render" && !prefix.starts_with("libmpv_render/") {
        return GlLog::Other;
    }
    let text = text.trim();
    if MAP_FAILURES.iter().any(|m| text.starts_with(m)) {
        GlLog::MapFailure
    } else if text.contains("shader compile log (status=0)")
        || text.contains("shader link log (status=0)")
    {
        GlLog::ShaderFailure
    } else {
        GlLog::Other
    }
}

/// What the control thread does about the GL renderer's log messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchAction {
    Nothing,
    /// Set `hwdec` to `vaapi-copy`: frames are copied back and uploaded instead of mapped.
    UseCopyBack,
    /// The renderer can't show this video: pause and tell the viewer.
    Fatal,
}

/// How long the switch waits for mpv to name the decoder it restarted with.
pub const SWITCH_WAIT_LIMIT: Duration = Duration::from_secs(5);
/// How long after that map failures still count as late news from before the switch.
pub const SWITCH_SETTLE: Duration = Duration::from_secs(2);
/// Map failures after the switch (past the settling time) that end the session.
pub const MAP_FAILURES_AFTER_SWITCH: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SwitchState {
    /// Frames are mapped without a copy.
    ZeroCopy,
    /// `hwdec` was switched; mpv hasn't yet named the decoder it restarted with.
    Waiting { since: Instant },
    /// mpv named it. Map failures until `until` were logged before the switch.
    Settling { until: Instant },
    /// Copying back. Any more map failures count.
    Counting { hits: u8 },
    /// Switched and failed, or fatal: nothing more to decide.
    Done,
}

/// Switches a session to copy-back once when frames fail to map, then checks the switch worked.
#[derive(Debug, Clone)]
pub struct CopyBackSwitch {
    state: SwitchState,
}

impl CopyBackSwitch {
    /// `zero_copy`: the session maps VAAPI frames. Otherwise map failures can only count.
    pub fn new(zero_copy: bool) -> Self {
        Self {
            state: if zero_copy {
                SwitchState::ZeroCopy
            } else {
                SwitchState::Counting { hits: 0 }
            },
        }
    }

    /// Whether the control thread should read `hwdec-current` and pass it to `on_decoder`.
    pub fn waiting_for_decoder(&self) -> bool {
        matches!(self.state, SwitchState::Waiting { .. })
    }

    pub fn on_log(&mut self, log: GlLog, now: Instant) -> SwitchAction {
        if self.state == SwitchState::Done {
            return SwitchAction::Nothing;
        }
        match log {
            // A failed shader is cached and logs once, so it never waits.
            GlLog::ShaderFailure => self.fatal(),
            GlLog::MapFailure => match self.state {
                SwitchState::ZeroCopy => {
                    self.state = SwitchState::Waiting { since: now };
                    SwitchAction::UseCopyBack
                }
                SwitchState::Waiting { .. } => SwitchAction::Nothing,
                SwitchState::Settling { until } if now < until => SwitchAction::Nothing,
                SwitchState::Settling { .. } => self.count(0),
                SwitchState::Counting { hits } => self.count(hits),
                SwitchState::Done => SwitchAction::Nothing,
            },
            GlLog::Other | GlLog::Overflow => SwitchAction::Nothing,
        }
    }

    /// `hwdec-current` as mpv reports it now, while `waiting_for_decoder`. `stalled`: playback is
    /// paused or waiting for data, so the decoder may have nothing to decode; the wait starts again.
    pub fn on_decoder(
        &mut self,
        hwdec_current: Option<&str>,
        stalled: bool,
        now: Instant,
    ) -> SwitchAction {
        let SwitchState::Waiting { since } = self.state else {
            return SwitchAction::Nothing;
        };
        // mpv reports nothing until the restarted decoder's first frame (from 0.40 on), and the
        // old value can linger before that.
        if hwdec_current.is_some_and(|v| !v.is_empty() && v != "vaapi") {
            self.state = SwitchState::Settling {
                until: now + SWITCH_SETTLE,
            };
            SwitchAction::Nothing
        } else if stalled {
            self.state = SwitchState::Waiting { since: now };
            SwitchAction::Nothing
        } else if now.saturating_duration_since(since) >= SWITCH_WAIT_LIMIT {
            self.fatal()
        } else {
            SwitchAction::Nothing
        }
    }

    /// The switch couldn't be made, or the session failed some other way.
    pub fn give_up(&mut self) {
        self.state = SwitchState::Done;
    }

    fn count(&mut self, hits: u8) -> SwitchAction {
        let hits = hits.saturating_add(1);
        if hits >= MAP_FAILURES_AFTER_SWITCH {
            self.fatal()
        } else {
            self.state = SwitchState::Counting { hits };
            SwitchAction::Nothing
        }
    }

    fn fatal(&mut self) -> SwitchAction {
        self.state = SwitchState::Done;
        SwitchAction::Fatal
    }
}

/// How one frame went on the GL render thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameResult {
    Shown,
    /// Rendering failed, the target wasn't complete, the read-back failed, or GL ran out of
    /// memory. Can pass.
    Failed,
    /// The GPU was reset or the context lost. Can't pass.
    Lost,
}

/// Frames in a row that may fail before the renderer is given up.
pub const FAILED_FRAMES_IN_A_ROW: u8 = 3;

/// Counts failed frames on the GL render thread.
#[derive(Debug, Clone, Default)]
pub struct RenderFailures {
    in_a_row: u8,
}

impl RenderFailures {
    /// Whether the renderer has failed for good.
    pub fn record(&mut self, result: FrameResult) -> bool {
        match result {
            FrameResult::Shown => {
                self.in_a_row = 0;
                false
            }
            FrameResult::Failed => {
                self.in_a_row = self.in_a_row.saturating_add(1);
                self.in_a_row >= FAILED_FRAMES_IN_A_ROW
            }
            FrameResult::Lost => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_gates() {
        assert!(!gl_supported_by(mpv_api(2, 0)));
        assert!(gl_supported_by(mpv_api(2, 1)));
        assert!(gl_supported_by(mpv_api(3, 0)));

        for (minor, leaks) in [(4, false), (5, true), (6, false)] {
            assert_eq!(leaks_gl_fences(mpv_api(2, minor)), leaks, "2.{minor}");
        }
        assert!(!leaks_gl_fences(mpv_api(3, 5)));

        assert!(!takes_renderer_param(mpv_api(2, 6)));
        assert!(takes_renderer_param(mpv_api(2, 7)));
        assert!(takes_renderer_param(mpv_api(3, 0)));
    }

    #[test]
    fn environment_switches() {
        for off in ["0", "off", "NO", " false "] {
            assert!(env_says_off(Some(off)), "{off}");
        }
        for not_off in [None, Some(""), Some("1"), Some("on"), Some("maybe")] {
            assert!(!env_says_off(not_off), "{not_off:?}");
        }
        assert_eq!(GlScalers::from_env(None), GlScalers::Light);
        assert_eq!(GlScalers::from_env(Some("light")), GlScalers::Light);
        assert_eq!(GlScalers::from_env(Some(" MPV ")), GlScalers::Mpv);
        assert_eq!(GlScalers::from_env(Some("lanczos")), GlScalers::Light);
    }

    #[test]
    fn decoding_for_the_gl_renderer() {
        let cases = [
            ("vaapi", "vaapi,vaapi-copy", "vaapi"),
            ("", "auto-safe", "vaapi"),
            ("auto-safe", "auto-safe", "vaapi"),
            ("no", "no", "no"),
            ("nvdec", "nvdec-copy", "no"),
            ("vulkan", "vulkan-copy", "no"),
            ("vaapi-copy", "vaapi-copy", "no"),
        ];
        for (setting, hwdec, interop) in cases {
            let d = gl_decoding(setting);
            assert_eq!((d.hwdec.as_str(), d.interop), (hwdec, interop), "{setting}");
            assert_eq!(d.zero_copy(), interop == "vaapi");
            assert_eq!(decodes_on_cpu(setting), setting == "no", "{setting}");
        }
    }

    #[test]
    fn software_drivers_are_recognised() {
        for soft in [
            None,
            Some("llvmpipe (LLVM 19.1.7, 256 bits)"),
            Some("softpipe"),
            Some("Software Rasterizer"),
            Some("Mesa X11"),
            Some("Mesa swrast"),
            Some("zink Vulkan 1.3(llvmpipe (LLVM 19.1.7, 256 bits) (MESA_LLVMPIPE))"),
        ] {
            assert!(is_software_gl(soft), "{soft:?}");
        }
        for hard in [
            "Mesa Intel(R) UHD Graphics 630 (CFL GT2)",
            "AMD Radeon Graphics (radeonsi, renoir, LLVM 19.1.7, DRM 3.61, 6.12.0)",
        ] {
            assert!(!is_software_gl(Some(hard)), "{hard}");
        }
    }

    #[test]
    fn log_messages_are_sorted() {
        let fatal = 10;
        let error = 20;
        let warn = 30;
        let cases = [
            ("libmpv_render", fatal, "Mapping hardware decoded surface failed.\n", GlLog::MapFailure),
            ("libmpv_render/vaapi", fatal, "mapping VAAPI EGL image failed\n", GlLog::MapFailure),
            ("libmpv_render/vaapi", fatal, "unsupported VA image format nv12\n", GlLog::MapFailure),
            ("libmpv_render", error, "Initializing texture for hardware decoding failed.\n", GlLog::MapFailure),
            ("libmpv_render", error, "vertex shader compile log (status=0):\n", GlLog::ShaderFailure),
            ("libmpv_render", error, "shader link log (status=0): oops\n", GlLog::ShaderFailure),
            // A successful compile logs at debug level, with status 1.
            ("libmpv_render", 60, "fragment shader compile log (status=1):\n", GlLog::Other),
            // Too mild.
            ("libmpv_render", warn, "Mapping hardware decoded surface failed.\n", GlLog::Other),
            // Not the renderer.
            ("vd", fatal, "Mapping hardware decoded surface failed.\n", GlLog::Other),
            ("libmpv_renderer", fatal, "Mapping hardware decoded surface failed.\n", GlLog::Other),
            ("cplayer", error, "Error opening file.\n", GlLog::Other),
            ("overflow", fatal, "log message buffer overflow: 12 messages skipped\n", GlLog::Overflow),
        ];
        for (prefix, level, text, expected) in cases {
            assert_eq!(classify_gl_log(prefix, level, text), expected, "{prefix} {level} {text:?}");
        }
    }

    #[test]
    fn a_map_failure_switches_to_copy_back_once_the_decoder_restarts() {
        let t0 = Instant::now();
        let mut switch = CopyBackSwitch::new(true);
        assert!(!switch.waiting_for_decoder());
        assert_eq!(switch.on_log(GlLog::Other, t0), SwitchAction::Nothing);
        assert_eq!(switch.on_log(GlLog::MapFailure, t0), SwitchAction::UseCopyBack);
        assert!(switch.waiting_for_decoder());

        // Failures logged before the switch arrive late; mpv hasn't named a decoder yet.
        let t1 = t0 + Duration::from_millis(250);
        assert_eq!(switch.on_log(GlLog::MapFailure, t1), SwitchAction::Nothing);
        for not_yet in [None, Some(""), Some("vaapi")] {
            assert_eq!(switch.on_decoder(not_yet, false, t1), SwitchAction::Nothing);
            assert!(switch.waiting_for_decoder(), "{not_yet:?}");
        }

        let named = t0 + Duration::from_secs(1);
        assert_eq!(switch.on_decoder(Some("vaapi-copy"), false, named), SwitchAction::Nothing);
        assert!(!switch.waiting_for_decoder());

        // Inside the settling time any number of late failures pass.
        for ms in [0, 500, 1999] {
            let at = named + Duration::from_millis(ms);
            assert_eq!(switch.on_log(GlLog::MapFailure, at), SwitchAction::Nothing);
        }
        // After it, the third one ends the session.
        let after = named + SWITCH_SETTLE;
        assert_eq!(switch.on_log(GlLog::MapFailure, after), SwitchAction::Nothing);
        assert_eq!(switch.on_log(GlLog::MapFailure, after), SwitchAction::Nothing);
        assert_eq!(switch.on_log(GlLog::MapFailure, after), SwitchAction::Fatal);
        // Once.
        assert_eq!(switch.on_log(GlLog::MapFailure, after), SwitchAction::Nothing);
        assert_eq!(switch.on_log(GlLog::ShaderFailure, after), SwitchAction::Nothing);
    }

    #[test]
    fn software_decoding_counts_as_a_restarted_decoder() {
        let t0 = Instant::now();
        let mut switch = CopyBackSwitch::new(true);
        assert_eq!(switch.on_log(GlLog::MapFailure, t0), SwitchAction::UseCopyBack);
        assert_eq!(switch.on_decoder(Some("no"), false, t0), SwitchAction::Nothing);
        assert!(!switch.waiting_for_decoder());
    }

    #[test]
    fn no_decoder_within_five_seconds_is_fatal() {
        let t0 = Instant::now();
        let mut switch = CopyBackSwitch::new(true);
        assert_eq!(switch.on_log(GlLog::MapFailure, t0), SwitchAction::UseCopyBack);
        let almost = t0 + SWITCH_WAIT_LIMIT - Duration::from_millis(1);
        assert_eq!(switch.on_decoder(None, false, almost), SwitchAction::Nothing);
        assert_eq!(
            switch.on_decoder(Some("vaapi"), false, t0 + SWITCH_WAIT_LIMIT),
            SwitchAction::Fatal
        );
        assert!(!switch.waiting_for_decoder());
    }

    #[test]
    fn the_wait_for_a_decoder_starts_again_while_playback_is_stalled() {
        let t0 = Instant::now();
        let mut switch = CopyBackSwitch::new(true);
        assert_eq!(switch.on_log(GlLog::MapFailure, t0), SwitchAction::UseCopyBack);
        // Paused or buffering for a minute: still waiting.
        let resumed = t0 + Duration::from_secs(60);
        assert_eq!(switch.on_decoder(None, true, resumed), SwitchAction::Nothing);
        assert!(switch.waiting_for_decoder());
        // The five seconds count from when it played again.
        let almost = resumed + SWITCH_WAIT_LIMIT - Duration::from_millis(1);
        assert_eq!(switch.on_decoder(None, false, almost), SwitchAction::Nothing);
        assert_eq!(
            switch.on_decoder(None, false, resumed + SWITCH_WAIT_LIMIT),
            SwitchAction::Fatal
        );
    }

    #[test]
    fn a_shader_failure_is_fatal_at_once_even_while_settling() {
        let t0 = Instant::now();
        let mut fresh = CopyBackSwitch::new(true);
        assert_eq!(fresh.on_log(GlLog::ShaderFailure, t0), SwitchAction::Fatal);

        for stage in 0..2 {
            let mut switch = CopyBackSwitch::new(true);
            switch.on_log(GlLog::MapFailure, t0);
            if stage == 1 {
                switch.on_decoder(Some("vaapi-copy"), false, t0);
            }
            assert_eq!(switch.on_log(GlLog::ShaderFailure, t0), SwitchAction::Fatal, "{stage}");
        }
    }

    #[test]
    fn without_zero_copy_map_failures_only_count() {
        let t0 = Instant::now();
        let mut switch = CopyBackSwitch::new(false);
        assert_eq!(switch.on_log(GlLog::MapFailure, t0), SwitchAction::Nothing);
        assert_eq!(switch.on_log(GlLog::MapFailure, t0), SwitchAction::Nothing);
        assert_eq!(switch.on_log(GlLog::MapFailure, t0), SwitchAction::Fatal);
    }

    #[test]
    fn a_switch_given_up_decides_nothing_more() {
        let t0 = Instant::now();
        let mut switch = CopyBackSwitch::new(true);
        switch.on_log(GlLog::MapFailure, t0);
        switch.give_up();
        assert!(!switch.waiting_for_decoder());
        assert_eq!(switch.on_log(GlLog::ShaderFailure, t0), SwitchAction::Nothing);
        assert_eq!(switch.on_decoder(None, false, t0 + Duration::from_secs(9)), SwitchAction::Nothing);
    }

    #[test]
    fn three_failed_frames_in_a_row_or_one_lost_context_end_the_renderer() {
        let mut failures = RenderFailures::default();
        assert!(!failures.record(FrameResult::Failed));
        assert!(!failures.record(FrameResult::Failed));
        assert!(!failures.record(FrameResult::Shown));
        assert!(!failures.record(FrameResult::Failed));
        assert!(!failures.record(FrameResult::Failed));
        assert!(failures.record(FrameResult::Failed));

        let mut lost = RenderFailures::default();
        assert!(lost.record(FrameResult::Lost));
    }
}

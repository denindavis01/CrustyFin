//! A windowless OpenGL context on a graphics card's DRM render node, for libmpv's OpenGL render
//! API in the built-in player on Linux (#19). GPUI draws only pictures in memory on Linux, so each
//! frame is read back at up to 1080p, as the software renderer's frames are.
//!
//! A `GlOffscreen` belongs to the thread that made it: its context is made current there once and
//! stays current until it is dropped there. `libEGL.so.1` and each display stay loaded and
//! initialised for the life of the process; Mesa keeps one file descriptor open per display.

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::Path;
use std::ptr;
use std::sync::{Mutex, OnceLock};

use anyhow::{Context, Result, anyhow, bail};
use libloading::Library;

use super::gl_policy::{FrameResult, is_software_gl};

// ── EGL ───────────────────────────────────────────────────────────────────────

type EglDisplay = *mut c_void;
type EglContext = *mut c_void;
type EglConfig = *mut c_void;
type EglSurface = *mut c_void;
type EglDevice = *mut c_void;
type EglInt = i32;
type EglEnum = u32;
type EglBoolean = u32;

const EGL_FALSE: EglBoolean = 0;
const EGL_TRUE: EglInt = 1;
const EGL_NONE: EglInt = 0x3038;
const EGL_EXTENSIONS: EglInt = 0x3055;
const EGL_OPENGL_API: EglEnum = 0x30A2;
const EGL_OPENGL_BIT: EglInt = 0x0008;
const EGL_RENDERABLE_TYPE: EglInt = 0x3040;
const EGL_SURFACE_TYPE: EglInt = 0x3033;
const EGL_PLATFORM_DEVICE_EXT: EglEnum = 0x313F;
const EGL_DRM_RENDER_NODE_FILE_EXT: EglInt = 0x3377;
const EGL_CONTEXT_MAJOR_VERSION: EglInt = 0x3098;
const EGL_CONTEXT_MINOR_VERSION: EglInt = 0x30FB;
const EGL_CONTEXT_FLAGS_KHR: EglInt = 0x30FC;
const EGL_CONTEXT_OPENGL_PROFILE_MASK: EglInt = 0x30FD;
const EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT: EglInt = 0x1;
const EGL_CONTEXT_OPENGL_ROBUST_ACCESS_BIT_KHR: EglInt = 0x4;
/// EGL 1.5. The same value as `EGL_KHR_create_context`'s `_KHR` name.
const EGL_CONTEXT_OPENGL_RESET_NOTIFICATION_STRATEGY: EglInt = 0x31BD;
/// EGL 1.5.
const EGL_CONTEXT_OPENGL_ROBUST_ACCESS: EglInt = 0x31B2;
const EGL_LOSE_CONTEXT_ON_RESET: EglInt = 0x31BF;
/// `EGL_IMG_context_priority`.
const EGL_CONTEXT_PRIORITY_LEVEL_IMG: EglInt = 0x3100;
const EGL_CONTEXT_PRIORITY_HIGH_IMG: EglInt = 0x3101;
const EGL_CONTEXT_PRIORITY_MEDIUM_IMG: EglInt = 0x3102;
const EGL_CONTEXT_PRIORITY_LOW_IMG: EglInt = 0x3103;

const EGL_NO_DISPLAY: EglDisplay = ptr::null_mut();
const EGL_NO_CONTEXT: EglContext = ptr::null_mut();
const EGL_NO_SURFACE: EglSurface = ptr::null_mut();
const EGL_NO_CONFIG_KHR: EglConfig = ptr::null_mut();

type FnGetProcAddress = unsafe extern "C" fn(*const c_char) -> *mut c_void;
type FnQueryString = unsafe extern "C" fn(EglDisplay, EglInt) -> *const c_char;
/// `eglGetPlatformDisplayEXT`. Only ever called without attributes, so EGL 1.5's
/// `eglGetPlatformDisplay`, whose attributes are wider, fits it too.
type FnGetPlatformDisplay = unsafe extern "C" fn(EglEnum, *mut c_void, *const c_void) -> EglDisplay;
type FnQueryDevices = unsafe extern "C" fn(EglInt, *mut EglDevice, *mut EglInt) -> EglBoolean;
type FnQueryDeviceString = unsafe extern "C" fn(EglDevice, EglInt) -> *const c_char;
type FnInitialize = unsafe extern "C" fn(EglDisplay, *mut EglInt, *mut EglInt) -> EglBoolean;
type FnBindApi = unsafe extern "C" fn(EglEnum) -> EglBoolean;
type FnChooseConfig =
    unsafe extern "C" fn(EglDisplay, *const EglInt, *mut EglConfig, EglInt, *mut EglInt) -> EglBoolean;
type FnCreateContext =
    unsafe extern "C" fn(EglDisplay, EglConfig, EglContext, *const EglInt) -> EglContext;
type FnQueryContext = unsafe extern "C" fn(EglDisplay, EglContext, EglInt, *mut EglInt) -> EglBoolean;
type FnMakeCurrent =
    unsafe extern "C" fn(EglDisplay, EglSurface, EglSurface, EglContext) -> EglBoolean;
type FnGetCurrentContext = unsafe extern "C" fn() -> EglContext;
type FnDestroyContext = unsafe extern "C" fn(EglDisplay, EglContext) -> EglBoolean;
type FnGetError = unsafe extern "C" fn() -> EglInt;
type FnReleaseThread = unsafe extern "C" fn() -> EglBoolean;

struct Egl {
    _lib: Library,
    get_proc_address: FnGetProcAddress,
    query_string: FnQueryString,
    get_platform_display: FnGetPlatformDisplay,
    query_devices: FnQueryDevices,
    query_device_string: FnQueryDeviceString,
    initialize: FnInitialize,
    bind_api: FnBindApi,
    choose_config: FnChooseConfig,
    create_context: FnCreateContext,
    query_context: FnQueryContext,
    make_current: FnMakeCurrent,
    get_current_context: FnGetCurrentContext,
    destroy_context: FnDestroyContext,
    get_error: FnGetError,
    release_thread: FnReleaseThread,
}

// Function pointers into a library that is never unloaded.
unsafe impl Send for Egl {}
unsafe impl Sync for Egl {}

/// A function `lib` exports, copied out of its `Symbol`.
unsafe fn exported<T: Copy>(lib: &Library, name: &str) -> Result<T> {
    let symbol = unsafe { lib.get::<T>(name.as_bytes()) }
        .with_context(|| format!("libEGL has no {name}"))?;
    Ok(*symbol)
}

impl Egl {
    fn load() -> Result<Self> {
        unsafe {
            let lib = Library::new("libEGL.so.1").context("Couldn't load libEGL.so.1")?;
            macro_rules! sym {
                ($name:literal) => {
                    exported(&lib, $name)?
                };
            }
            let get_proc_address: FnGetProcAddress = sym!("eglGetProcAddress");
            let ext = |name: &str| -> Result<*mut c_void> {
                let cname = CString::new(name)?;
                let p = get_proc_address(cname.as_ptr());
                if p.is_null() {
                    bail!("EGL has no {name}");
                }
                Ok(p)
            };
            let get_platform_display: FnGetPlatformDisplay = match ext("eglGetPlatformDisplayEXT") {
                Ok(p) => std::mem::transmute::<*mut c_void, FnGetPlatformDisplay>(p),
                Err(_) => sym!("eglGetPlatformDisplay"),
            };
            Ok(Self {
                get_proc_address,
                query_string: sym!("eglQueryString"),
                get_platform_display,
                query_devices: std::mem::transmute::<*mut c_void, FnQueryDevices>(ext(
                    "eglQueryDevicesEXT",
                )?),
                query_device_string: std::mem::transmute::<*mut c_void, FnQueryDeviceString>(ext(
                    "eglQueryDeviceStringEXT",
                )?),
                initialize: sym!("eglInitialize"),
                bind_api: sym!("eglBindAPI"),
                choose_config: sym!("eglChooseConfig"),
                create_context: sym!("eglCreateContext"),
                query_context: sym!("eglQueryContext"),
                make_current: sym!("eglMakeCurrent"),
                get_current_context: sym!("eglGetCurrentContext"),
                destroy_context: sym!("eglDestroyContext"),
                get_error: sym!("eglGetError"),
                release_thread: sym!("eglReleaseThread"),
                _lib: lib,
            })
        }
    }
}

/// libEGL, loaded once and kept for the life of the process.
fn egl() -> Result<&'static Egl> {
    static EGL: OnceLock<Result<Egl, String>> = OnceLock::new();
    EGL.get_or_init(|| Egl::load().map_err(|e| format!("{e:#}")))
        .as_ref()
        .map_err(|e| anyhow!("{e}"))
}

fn c_string(p: *const c_char) -> Option<String> {
    (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
}

fn has_word(list: &str, word: &str) -> bool {
    list.split_ascii_whitespace().any(|w| w == word)
}

/// Where the context is made.
pub enum GlTarget<'a> {
    /// A graphics card's render node, as `gl_render_node()` chose it.
    Node(&'a Path),
    /// Mesa's software device. Only tests use it: it is the one device a machine without a
    /// graphics card has, and it skips the check that refuses software rendering.
    #[cfg(test)]
    SoftwareForTests,
}

impl GlTarget<'_> {
    fn cache_key(&self) -> String {
        match self {
            GlTarget::Node(path) => path.display().to_string(),
            #[cfg(test)]
            GlTarget::SoftwareForTests => "<software>".into(),
        }
    }
}

/// An initialised EGL display and its version.
#[derive(Clone, Copy)]
struct DisplayInfo {
    handle: usize,
    version: (EglInt, EglInt),
}

/// Initialised displays, by target. Never terminated: terminating one would pull it from under
/// any other session using it.
fn display_for(egl: &Egl, target: &GlTarget) -> Result<DisplayInfo> {
    static DISPLAYS: OnceLock<Mutex<HashMap<String, DisplayInfo>>> = OnceLock::new();
    let mut cache = DISPLAYS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let key = target.cache_key();
    if let Some(display) = cache.get(&key) {
        return Ok(*display);
    }
    unsafe {
        let device = find_device(egl, target)?;
        let dpy = (egl.get_platform_display)(EGL_PLATFORM_DEVICE_EXT, device, ptr::null());
        if dpy == EGL_NO_DISPLAY {
            bail!("eglGetPlatformDisplay failed (0x{:x})", (egl.get_error)());
        }
        let (mut major, mut minor) = (0, 0);
        if (egl.initialize)(dpy, &mut major, &mut minor) == EGL_FALSE {
            bail!("eglInitialize failed (0x{:x})", (egl.get_error)());
        }
        let display = DisplayInfo {
            handle: dpy as usize,
            version: (major, minor),
        };
        cache.insert(key, display);
        Ok(display)
    }
}

/// The EGL device for `target`, matched by its render node. There is no surfaceless fallback: it
/// could land on software rendering or on another card.
unsafe fn find_device(egl: &Egl, target: &GlTarget) -> Result<EglDevice> {
    unsafe {
        let client = c_string((egl.query_string)(EGL_NO_DISPLAY, EGL_EXTENSIONS)).unwrap_or_default();
        let base = has_word(&client, "EGL_EXT_device_base");
        for needed in ["EGL_EXT_device_enumeration", "EGL_EXT_device_query"] {
            if !base && !has_word(&client, needed) {
                bail!("EGL has no {needed}");
            }
        }
        if !has_word(&client, "EGL_EXT_platform_device") {
            bail!("EGL has no EGL_EXT_platform_device");
        }
        let mut count: EglInt = 0;
        if (egl.query_devices)(0, ptr::null_mut(), &mut count) == EGL_FALSE || count <= 0 {
            bail!("EGL lists no devices");
        }
        let mut devices = vec![ptr::null_mut(); count as usize];
        if (egl.query_devices)(count, devices.as_mut_ptr(), &mut count) == EGL_FALSE {
            bail!("EGL lists no devices");
        }
        devices.truncate(count.max(0) as usize);
        for device in devices {
            let exts = c_string((egl.query_device_string)(device, EGL_EXTENSIONS)).unwrap_or_default();
            match target {
                GlTarget::Node(path) => {
                    if !has_word(&exts, "EGL_EXT_device_drm_render_node") {
                        continue;
                    }
                    // Mesa's software device has none.
                    let Some(node) =
                        c_string((egl.query_device_string)(device, EGL_DRM_RENDER_NODE_FILE_EXT))
                    else {
                        continue;
                    };
                    if Path::new(&node) == *path {
                        return Ok(device);
                    }
                }
                #[cfg(test)]
                GlTarget::SoftwareForTests => {
                    if has_word(&exts, "EGL_MESA_device_software") {
                        return Ok(device);
                    }
                }
            }
        }
        match target {
            GlTarget::Node(path) => bail!("No EGL device has the render node {}", path.display()),
            #[cfg(test)]
            GlTarget::SoftwareForTests => bail!("EGL has no software device"),
        }
    }
}

// ── OpenGL ────────────────────────────────────────────────────────────────────

type GlEnum = u32;
type GlUint = u32;
type GlInt = i32;
type GlSizei = i32;

const GL_NO_ERROR: GlEnum = 0;
const GL_OUT_OF_MEMORY: GlEnum = 0x0505;
const GL_CONTEXT_LOST: GlEnum = 0x0507;
const GL_EXTENSIONS: GlEnum = 0x1F03;
const GL_RENDERER: GlEnum = 0x1F01;
const GL_VERSION: GlEnum = 0x1F02;
const GL_NUM_EXTENSIONS: GlEnum = 0x821D;
const GL_MAJOR_VERSION: GlEnum = 0x821B;
const GL_MINOR_VERSION: GlEnum = 0x821C;
const GL_TEXTURE_2D: GlEnum = 0x0DE1;
const GL_TEXTURE_MIN_FILTER: GlEnum = 0x2801;
const GL_TEXTURE_MAG_FILTER: GlEnum = 0x2800;
const GL_NEAREST: GlInt = 0x2600;
const GL_RGBA8: GlEnum = 0x8058;
const GL_RGBA: GlEnum = 0x1908;
const GL_BGRA: GlEnum = 0x80E1;
const GL_UNSIGNED_BYTE: GlEnum = 0x1401;
const GL_FRAMEBUFFER: GlEnum = 0x8D40;
const GL_READ_FRAMEBUFFER: GlEnum = 0x8CA8;
const GL_COLOR_ATTACHMENT0: GlEnum = 0x8CE0;
const GL_FRAMEBUFFER_COMPLETE: GlEnum = 0x8CD5;
const GL_COLOR_BUFFER_BIT: u32 = 0x4000;
const GL_PACK_ROW_LENGTH: GlEnum = 0x0D02;
const GL_PACK_SKIP_ROWS: GlEnum = 0x0D03;
const GL_PACK_SKIP_PIXELS: GlEnum = 0x0D04;
const GL_PACK_ALIGNMENT: GlEnum = 0x0D05;
const GL_PIXEL_PACK_BUFFER: GlEnum = 0x88EB;

/// The internal format of the texture mpv renders into, for `mpv_opengl_fbo`.
pub const TARGET_INTERNAL_FORMAT: i32 = GL_RGBA8 as i32;

struct Gl {
    get_string: unsafe extern "C" fn(GlEnum) -> *const u8,
    get_stringi: unsafe extern "C" fn(GlEnum, GlUint) -> *const u8,
    get_integerv: unsafe extern "C" fn(GlEnum, *mut GlInt),
    get_error: unsafe extern "C" fn() -> GlEnum,
    gen_textures: unsafe extern "C" fn(GlSizei, *mut GlUint),
    delete_textures: unsafe extern "C" fn(GlSizei, *const GlUint),
    bind_texture: unsafe extern "C" fn(GlEnum, GlUint),
    tex_parameteri: unsafe extern "C" fn(GlEnum, GlEnum, GlInt),
    #[allow(clippy::type_complexity)]
    tex_image_2d: unsafe extern "C" fn(
        GlEnum,
        GlInt,
        GlInt,
        GlSizei,
        GlSizei,
        GlInt,
        GlEnum,
        GlEnum,
        *const c_void,
    ),
    gen_framebuffers: unsafe extern "C" fn(GlSizei, *mut GlUint),
    delete_framebuffers: unsafe extern "C" fn(GlSizei, *const GlUint),
    bind_framebuffer: unsafe extern "C" fn(GlEnum, GlUint),
    framebuffer_texture_2d: unsafe extern "C" fn(GlEnum, GlEnum, GlEnum, GlUint, GlInt),
    check_framebuffer_status: unsafe extern "C" fn(GlEnum) -> GlEnum,
    clear_color: unsafe extern "C" fn(f32, f32, f32, f32),
    clear: unsafe extern "C" fn(u32),
    read_pixels:
        unsafe extern "C" fn(GlInt, GlInt, GlSizei, GlSizei, GlEnum, GlEnum, *mut c_void),
    pixel_storei: unsafe extern "C" fn(GlEnum, GlInt),
    bind_buffer: unsafe extern "C" fn(GlEnum, GlUint),
    finish: unsafe extern "C" fn(),
    /// Only with a robust context whose GL can report resets.
    get_graphics_reset_status: Option<unsafe extern "C" fn() -> GlEnum>,
}

impl Gl {
    /// Every function from `eglGetProcAddress`; a missing one fails setup.
    #[allow(clippy::missing_transmute_annotations)]
    unsafe fn load(egl: &Egl) -> Result<Self> {
        unsafe {
            let get = |name: &str| -> Result<*mut c_void> {
                let cname = CString::new(name)?;
                let p = (egl.get_proc_address)(cname.as_ptr());
                if p.is_null() {
                    bail!("OpenGL has no {name}");
                }
                Ok(p)
            };
            macro_rules! f {
                ($name:literal) => {
                    std::mem::transmute(get($name)?)
                };
            }
            Ok(Self {
                get_string: f!("glGetString"),
                get_stringi: f!("glGetStringi"),
                get_integerv: f!("glGetIntegerv"),
                get_error: f!("glGetError"),
                gen_textures: f!("glGenTextures"),
                delete_textures: f!("glDeleteTextures"),
                bind_texture: f!("glBindTexture"),
                tex_parameteri: f!("glTexParameteri"),
                tex_image_2d: f!("glTexImage2D"),
                gen_framebuffers: f!("glGenFramebuffers"),
                delete_framebuffers: f!("glDeleteFramebuffers"),
                bind_framebuffer: f!("glBindFramebuffer"),
                framebuffer_texture_2d: f!("glFramebufferTexture2D"),
                check_framebuffer_status: f!("glCheckFramebufferStatus"),
                clear_color: f!("glClearColor"),
                clear: f!("glClear"),
                read_pixels: f!("glReadPixels"),
                pixel_storei: f!("glPixelStorei"),
                bind_buffer: f!("glBindBuffer"),
                finish: f!("glFinish"),
                get_graphics_reset_status: None,
            })
        }
    }

    unsafe fn string(&self, name: GlEnum) -> Option<String> {
        let p = unsafe { (self.get_string)(name) };
        c_string(p as *const c_char)
    }
}

/// What `glGetError` reported, worst first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GlErrors {
    ContextLost,
    OutOfMemory,
    Other,
    None,
}

impl GlErrors {
    /// What these errors make of a frame that otherwise went well.
    pub fn frame_result(self) -> FrameResult {
        match self {
            GlErrors::ContextLost => FrameResult::Lost,
            GlErrors::OutOfMemory | GlErrors::Other => FrameResult::Failed,
            GlErrors::None => FrameResult::Shown,
        }
    }
}

/// What mpv's `get_proc_address` callback looks things up with.
struct ProcLookup {
    get_proc_address: FnGetProcAddress,
    /// Hand mpv a `glFenceSync` that makes no fence (mpv 0.40 and 0.41 leak one per frame).
    fence_stub: bool,
}

/// mpv skips a null fence. mpv's GL setup needs the function to exist on a 3.2+ context, so it
/// can't simply be hidden.
unsafe extern "C" fn no_fence(_condition: GlEnum, _flags: u32) -> *mut c_void {
    ptr::null_mut()
}

/// mpv's `get_proc_address`: `eglGetProcAddress`, except for a stubbed `glFenceSync`.
unsafe extern "C" fn mpv_get_proc_address(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    if ctx.is_null() || name.is_null() {
        return ptr::null_mut();
    }
    let lookup = unsafe { &*(ctx as *const ProcLookup) };
    if lookup.fence_stub && unsafe { CStr::from_ptr(name) }.to_bytes() == b"glFenceSync" {
        return no_fence as *mut c_void;
    }
    unsafe { (lookup.get_proc_address)(name) }
}

/// mpv's `get_proc_address` callback type in `mpv_opengl_init_params`.
pub type MpvGetProcAddress = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void;

/// A current OpenGL context on one thread, with a texture and framebuffer for mpv to render into.
pub struct GlOffscreen {
    egl: &'static Egl,
    display: EglDisplay,
    context: EglContext,
    gl: Gl,
    renderer: String,
    robust: bool,
    priority: &'static str,
    lookup: Box<ProcLookup>,
    fbo: GlUint,
    tex: GlUint,
    size: (u32, u32),
}

impl GlOffscreen {
    /// Makes a context on `target` and makes it current on this thread, where it stays until
    /// drop. Refuses software rendering. `low_priority`: let the GPU draw other work first, such
    /// as the window, where the driver can.
    pub fn create(target: &GlTarget, fence_stub: bool, low_priority: bool) -> Result<Self> {
        let egl = egl()?;
        let display = display_for(egl, target)?;
        let dpy = display.handle as EglDisplay;
        unsafe {
            let (context, robust, priority) =
                create_context(egl, dpy, display.version, low_priority)?;
            if (egl.make_current)(dpy, EGL_NO_SURFACE, EGL_NO_SURFACE, context) == EGL_FALSE {
                let err = (egl.get_error)();
                (egl.destroy_context)(dpy, context);
                (egl.release_thread)();
                bail!("eglMakeCurrent failed (0x{err:x})");
            }
            let mut this = Self {
                egl,
                display: dpy,
                context,
                // Filled in below; dropping before then only releases the context.
                gl: match Gl::load(egl) {
                    Ok(gl) => gl,
                    Err(e) => {
                        (egl.make_current)(dpy, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
                        (egl.destroy_context)(dpy, context);
                        (egl.release_thread)();
                        return Err(e);
                    }
                },
                renderer: String::new(),
                robust,
                priority,
                lookup: Box::new(ProcLookup {
                    get_proc_address: egl.get_proc_address,
                    fence_stub,
                }),
                fbo: 0,
                tex: 0,
                size: (0, 0),
            };
            let renderer = this.gl.string(GL_RENDERER);
            let refuse_software = match target {
                GlTarget::Node(_) => true,
                #[cfg(test)]
                GlTarget::SoftwareForTests => false,
            };
            if refuse_software && is_software_gl(renderer.as_deref()) {
                bail!(
                    "OpenGL on this device draws on the CPU ({})",
                    renderer.as_deref().unwrap_or("no renderer name")
                );
            }
            this.renderer = renderer.unwrap_or_default();
            if robust {
                this.gl.get_graphics_reset_status = this.reset_status_function();
            }
            this.take_errors();
            Ok(this)
        }
    }

    /// The driver's name for the GPU, such as "Mesa Intel(R) UHD Graphics 630 (CFL GT2)".
    pub fn renderer(&self) -> &str {
        &self.renderer
    }

    /// The priority the driver gave the context, for the log: it may ignore the one asked for.
    pub fn priority(&self) -> &'static str {
        self.priority
    }

    /// Whether a GPU reset is reported as a lost context.
    pub fn robust(&self) -> bool {
        self.robust && self.gl.get_graphics_reset_status.is_some()
    }

    /// For `mpv_opengl_init_params`. The context pointer stays valid as long as `self`.
    pub fn mpv_get_proc_address(&self) -> (MpvGetProcAddress, *mut c_void) {
        (
            mpv_get_proc_address,
            &*self.lookup as *const ProcLookup as *mut c_void,
        )
    }

    pub fn is_current(&self) -> bool {
        unsafe { (self.egl.get_current_context)() == self.context }
    }

    /// Makes the context current again. Nothing calls this after setup on purpose.
    pub fn make_current(&self) -> bool {
        unsafe {
            (self.egl.make_current)(self.display, EGL_NO_SURFACE, EGL_NO_SURFACE, self.context)
                != EGL_FALSE
        }
    }

    /// Reads `glGetError` until it is clear, at most 16 times. A lost context ends it at once.
    pub fn take_errors(&self) -> GlErrors {
        self.take_errors_and_first().0
    }

    /// `take_errors`, and the first error's code for the log (0 when there was none).
    pub fn take_errors_and_first(&self) -> (GlErrors, u32) {
        let mut worst = GlErrors::None;
        let mut first = GL_NO_ERROR;
        for _ in 0..16 {
            let error = unsafe { (self.gl.get_error)() };
            if error == GL_NO_ERROR {
                break;
            }
            if first == GL_NO_ERROR {
                first = error;
            }
            match error {
                GL_CONTEXT_LOST => return (GlErrors::ContextLost, first),
                GL_OUT_OF_MEMORY => worst = worst.min(GlErrors::OutOfMemory),
                _ => worst = worst.min(GlErrors::Other),
            }
        }
        (worst, first)
    }

    /// Whether the GPU was reset under this context. Only a robust context can tell.
    pub fn reset_happened(&self) -> bool {
        self.gl
            .get_graphics_reset_status
            .is_some_and(|f| unsafe { f() } != GL_NO_ERROR)
    }

    /// The framebuffer mpv renders into: an RGBA8 texture of `w` × `h`, made again only when the
    /// size changes. False when it isn't complete.
    pub fn ensure_target(&mut self, w: u32, h: u32) -> bool {
        if self.fbo != 0 && self.size == (w, h) {
            return true;
        }
        self.delete_target();
        let gl = &self.gl;
        unsafe {
            (gl.gen_textures)(1, &mut self.tex);
            (gl.bind_texture)(GL_TEXTURE_2D, self.tex);
            (gl.tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
            (gl.tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
            (gl.tex_image_2d)(
                GL_TEXTURE_2D,
                0,
                GL_RGBA8 as GlInt,
                w as GlSizei,
                h as GlSizei,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                ptr::null(),
            );
            (gl.bind_texture)(GL_TEXTURE_2D, 0);
            (gl.gen_framebuffers)(1, &mut self.fbo);
            (gl.bind_framebuffer)(GL_FRAMEBUFFER, self.fbo);
            (gl.framebuffer_texture_2d)(
                GL_FRAMEBUFFER,
                GL_COLOR_ATTACHMENT0,
                GL_TEXTURE_2D,
                self.tex,
                0,
            );
            let status = (gl.check_framebuffer_status)(GL_FRAMEBUFFER);
            (gl.bind_framebuffer)(GL_FRAMEBUFFER, 0);
            if status != GL_FRAMEBUFFER_COMPLETE || self.fbo == 0 || self.tex == 0 {
                self.delete_target();
                return false;
            }
        }
        self.size = (w, h);
        true
    }

    pub fn fbo(&self) -> u32 {
        self.fbo
    }

    /// Fills the target with one colour. Leaves the default framebuffer bound, as mpv expects.
    pub fn clear_target(&self, rgba: [f32; 4]) {
        unsafe {
            (self.gl.bind_framebuffer)(GL_FRAMEBUFFER, self.fbo);
            (self.gl.clear_color)(rgba[0], rgba[1], rgba[2], rgba[3]);
            (self.gl.clear)(GL_COLOR_BUFFER_BIT);
            (self.gl.bind_framebuffer)(GL_FRAMEBUFFER, 0);
        }
    }

    /// Waits for the GPU to finish everything sent so far.
    pub fn finish(&self) {
        unsafe { (self.gl.finish)() };
    }

    /// Reads the target back as BGRA, top row first, into a new buffer for the UI. mpv leaves the
    /// default framebuffer bound after clearing, so ours is bound again first, and the default is
    /// bound again after, as mpv expects.
    pub fn read_back(&self) -> Result<Vec<u8>, FrameResult> {
        let result = self.read_target();
        unsafe { (self.gl.bind_framebuffer)(GL_READ_FRAMEBUFFER, 0) };
        result
    }

    fn read_target(&self) -> Result<Vec<u8>, FrameResult> {
        let (w, h) = self.size;
        if self.fbo == 0 {
            return Err(FrameResult::Failed);
        }
        let gl = &self.gl;
        unsafe {
            (gl.bind_framebuffer)(GL_READ_FRAMEBUFFER, self.fbo);
            if (gl.check_framebuffer_status)(GL_READ_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE {
                return Err(FrameResult::Failed);
            }
            (gl.bind_buffer)(GL_PIXEL_PACK_BUFFER, 0);
            (gl.pixel_storei)(GL_PACK_ALIGNMENT, 4);
            (gl.pixel_storei)(GL_PACK_ROW_LENGTH, 0);
            (gl.pixel_storei)(GL_PACK_SKIP_ROWS, 0);
            (gl.pixel_storei)(GL_PACK_SKIP_PIXELS, 0);
            // The caller took mpv's errors: these are from the binds and pack state just set.
            match self.take_errors() {
                GlErrors::None => {}
                GlErrors::ContextLost => return Err(FrameResult::Lost),
                GlErrors::OutOfMemory | GlErrors::Other => return Err(FrameResult::Failed),
            }
            let len = w as usize * h as usize * 4;
            let mut bgra = Vec::<u8>::with_capacity(len);
            (gl.read_pixels)(
                0,
                0,
                w as GlSizei,
                h as GlSizei,
                GL_BGRA,
                GL_UNSIGNED_BYTE,
                bgra.as_mut_ptr() as *mut c_void,
            );
            match self.take_errors() {
                GlErrors::None => {
                    // glReadPixels wrote every byte.
                    bgra.set_len(len);
                    Ok(bgra)
                }
                other => Err(match other.frame_result() {
                    FrameResult::Shown => FrameResult::Failed,
                    r => r,
                }),
            }
        }
    }

    fn delete_target(&mut self) {
        unsafe {
            if self.fbo != 0 {
                (self.gl.delete_framebuffers)(1, &self.fbo);
            }
            if self.tex != 0 {
                (self.gl.delete_textures)(1, &self.tex);
            }
        }
        self.fbo = 0;
        self.tex = 0;
        self.size = (0, 0);
    }

    /// `glGetGraphicsResetStatus` in core GL 4.5 and `KHR_robustness`, or the `ARB` form.
    unsafe fn reset_status_function(&self) -> Option<unsafe extern "C" fn() -> GlEnum> {
        unsafe {
            let (mut major, mut minor) = (0, 0);
            (self.gl.get_integerv)(GL_MAJOR_VERSION, &mut major);
            (self.gl.get_integerv)(GL_MINOR_VERSION, &mut minor);
            if major == 0 {
                // Before GL 3.0, from the version string.
                if let Some(version) = self.gl.string(GL_VERSION) {
                    let mut parts = version.split(|c: char| !c.is_ascii_digit());
                    major = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
                    minor = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
                }
            }
            let has_ext = |name: &str| -> bool {
                if major >= 3 {
                    let mut n = 0;
                    (self.gl.get_integerv)(GL_NUM_EXTENSIONS, &mut n);
                    (0..n.max(0) as GlUint).any(|i| {
                        c_string((self.gl.get_stringi)(GL_EXTENSIONS, i) as *const c_char)
                            .is_some_and(|e| e == name)
                    })
                } else {
                    self.gl
                        .string(GL_EXTENSIONS)
                        .is_some_and(|list| has_word(&list, name))
                }
            };
            let name = if (major, minor) >= (4, 5) || has_ext("GL_KHR_robustness") {
                "glGetGraphicsResetStatus"
            } else if has_ext("GL_ARB_robustness") {
                "glGetGraphicsResetStatusARB"
            } else {
                return None;
            };
            let cname = CString::new(name).ok()?;
            let p = (self.egl.get_proc_address)(cname.as_ptr());
            (!p.is_null()).then(|| std::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> GlEnum>(p))
        }
    }
}

impl Drop for GlOffscreen {
    fn drop(&mut self) {
        unsafe {
            if self.is_current() {
                self.delete_target();
                (self.egl.make_current)(self.display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
            }
            // Legal whether or not it is current.
            (self.egl.destroy_context)(self.display, self.context);
            (self.egl.release_thread)();
        }
    }
}

/// The priority a context really has, on a display with `EGL_IMG_context_priority`.
unsafe fn context_priority(egl: &Egl, dpy: EglDisplay, ctx: EglContext) -> &'static str {
    let mut level = 0;
    let ok = unsafe { (egl.query_context)(dpy, ctx, EGL_CONTEXT_PRIORITY_LEVEL_IMG, &mut level) };
    match level {
        _ if ok == EGL_FALSE => "unknown",
        EGL_CONTEXT_PRIORITY_LOW_IMG => "low",
        EGL_CONTEXT_PRIORITY_MEDIUM_IMG => "medium",
        EGL_CONTEXT_PRIORITY_HIGH_IMG => "high",
        _ => "unknown",
    }
}

/// A desktop OpenGL context: core 3.3 first, then any version, each robust first. A robust
/// context reports a GPU reset as a lost context instead of carrying on with broken frames; Mesa
/// might have recovered from some of those hangs, which this gives up for a clear failure.
/// Returns whether it is robust, and the priority it got.
unsafe fn create_context(
    egl: &Egl,
    dpy: EglDisplay,
    version: (EglInt, EglInt),
    low_priority: bool,
) -> Result<(EglContext, bool, &'static str)> {
    unsafe {
        if (egl.bind_api)(EGL_OPENGL_API) == EGL_FALSE {
            bail!("eglBindAPI(OpenGL) failed (0x{:x})", (egl.get_error)());
        }
        let exts = c_string((egl.query_string)(dpy, EGL_EXTENSIONS)).unwrap_or_default();
        if !has_word(&exts, "EGL_KHR_surfaceless_context") {
            bail!("EGL has no EGL_KHR_surfaceless_context");
        }
        let egl15 = version >= (1, 5);
        let khr_create_context = has_word(&exts, "EGL_KHR_create_context");

        let config = if has_word(&exts, "EGL_KHR_no_config_context") {
            EGL_NO_CONFIG_KHR
        } else {
            let attrs = [
                EGL_RENDERABLE_TYPE,
                EGL_OPENGL_BIT,
                EGL_SURFACE_TYPE,
                0,
                EGL_NONE,
            ];
            let mut config = ptr::null_mut();
            let mut found = 0;
            if (egl.choose_config)(dpy, attrs.as_ptr(), &mut config, 1, &mut found) == EGL_FALSE
                || found < 1
            {
                bail!("No EGL config for OpenGL (0x{:x})", (egl.get_error)());
            }
            config
        };

        let robust_attrs: Option<[EglInt; 4]> = if egl15 {
            Some([
                EGL_CONTEXT_OPENGL_ROBUST_ACCESS,
                EGL_TRUE,
                EGL_CONTEXT_OPENGL_RESET_NOTIFICATION_STRATEGY,
                EGL_LOSE_CONTEXT_ON_RESET,
            ])
        } else if khr_create_context {
            Some([
                EGL_CONTEXT_FLAGS_KHR,
                EGL_CONTEXT_OPENGL_ROBUST_ACCESS_BIT_KHR,
                EGL_CONTEXT_OPENGL_RESET_NOTIFICATION_STRATEGY,
                EGL_LOSE_CONTEXT_ON_RESET,
            ])
        } else {
            None
        };
        let versioned = egl15 || khr_create_context;
        let has_priority = has_word(&exts, "EGL_IMG_context_priority");
        for core in [true, false] {
            if core && !versioned {
                continue;
            }
            for robust in [true, false] {
                if robust && robust_attrs.is_none() {
                    continue;
                }
                let mut attrs = Vec::with_capacity(13);
                if core {
                    attrs.extend([
                        EGL_CONTEXT_MAJOR_VERSION,
                        3,
                        EGL_CONTEXT_MINOR_VERSION,
                        3,
                        EGL_CONTEXT_OPENGL_PROFILE_MASK,
                        EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT,
                    ]);
                }
                if robust && let Some(robust_attrs) = robust_attrs {
                    attrs.extend(robust_attrs);
                }
                for low in [true, false] {
                    if low && !(low_priority && has_priority) {
                        continue;
                    }
                    let mut attrs = attrs.clone();
                    if low {
                        attrs.extend([EGL_CONTEXT_PRIORITY_LEVEL_IMG, EGL_CONTEXT_PRIORITY_LOW_IMG]);
                    }
                    attrs.push(EGL_NONE);
                    let ctx = (egl.create_context)(dpy, config, EGL_NO_CONTEXT, attrs.as_ptr());
                    if !ctx.is_null() {
                        let priority = if has_priority {
                            context_priority(egl, dpy, ctx)
                        } else {
                            "fixed by the driver"
                        };
                        return Ok((ctx, robust, priority));
                    }
                }
            }
        }
        bail!("eglCreateContext failed (0x{:x})", (egl.get_error)())
    }
}

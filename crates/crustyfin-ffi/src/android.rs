//! What only exists on the device: the certificate checker's Java half, and the system log.

use std::ffi::{CString, c_char, c_int};

use log::{Level, LevelFilter, Log, Metadata, Record};

/// `NativeInit.initVerifier(Context)`: lets rustls ask Android whether a certificate is good. The
/// app calls it before opening the core.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_denindavis01_crustyfin_NativeInit_initVerifier<'local>(
    mut env: jni::EnvUnowned<'local>,
    _class: jni::objects::JClass<'local>,
    context: jni::objects::JObject<'local>,
) {
    env.with_env(|env| rustls_platform_verifier::android::init_with_env(env, context))
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
}

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

struct Logcat;

impl Log for Logcat {
    fn enabled(&self, metadata: &Metadata) -> bool {
        // Other crates log every request at the lower levels.
        metadata.level() <= Level::Warn || metadata.target().starts_with("crustyfin")
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let priority = match record.level() {
            Level::Error => 6,
            Level::Warn => 5,
            Level::Info => 4,
            Level::Debug | Level::Trace => 3,
        };
        let text = record.args().to_string().replace('\0', " ");
        if let Ok(text) = CString::new(text) {
            // SAFETY: both strings end in NUL and outlive the call, which copies them.
            unsafe { __android_log_write(priority, c"crustyfin".as_ptr(), text.as_ptr()) };
        }
    }

    fn flush(&self) {}
}

pub fn log_to_logcat(verbose: bool) {
    if log::set_logger(&Logcat).is_ok() {
        log::set_max_level(if verbose {
            LevelFilter::Debug
        } else {
            LevelFilter::Warn
        });
    }
}

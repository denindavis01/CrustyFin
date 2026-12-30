//! What the core needs from this computer.

pub mod hwdec;
pub mod secrets;

use crate::backend::{cache::CacheManager, models::MpvEngineSettings};

/// Tell the core which app and version this is. Runs before anything else uses it.
pub fn init_core() {
    crustyfin_core::init(crustyfin_core::CorePlatform::desktop(env!(
        "CARGO_PKG_VERSION"
    )));
}

/// The bytes the app can write at `path`. `None` when the system doesn't say.
pub fn free_space(path: &std::path::Path) -> Option<u64> {
    #[cfg(unix)]
    {
        let found = rustix::fs::statvfs(path).ok()?;
        found.f_bavail.checked_mul(found.f_frsize)
    }
    #[cfg(windows)]
    {
        let mut free = 0;
        let path = windows::core::HSTRING::from(path);
        unsafe {
            windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                &path,
                Some(&mut free),
                None,
                None,
            )
        }
        .ok()?;
        Some(free)
    }
}

/// The saved engine settings, with a hardware decoder this computer has.
pub fn mpv_settings(cache: &CacheManager) -> MpvEngineSettings {
    let mut settings = cache.get_mpv_settings();
    settings.hwdec = hwdec::detect().resolve_hwdec(&settings.hwdec).to_string();
    settings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_database_gives_this_computers_default_decoder() {
        let cache = CacheManager::new_in_memory_with_secrets("", secrets::store()).unwrap();
        let caps = hwdec::detect();
        assert_eq!(mpv_settings(&cache).hwdec, caps.default_hwdec());

        // A saved choice stays if this computer has it, and otherwise becomes the default.
        let mut saved = cache.get_mpv_settings();
        for (choice, expected) in [
            ("auto-safe", "auto-safe"),
            ("no-such-decoder", caps.default_hwdec()),
        ] {
            saved.hwdec = choice.into();
            cache.set_mpv_settings(&saved).unwrap();
            assert_eq!(mpv_settings(&cache).hwdec, expected);
        }
    }
}

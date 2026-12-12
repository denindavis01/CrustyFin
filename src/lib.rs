pub mod backend;
pub mod http;
pub mod tokio_rt;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod assets;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod desktop_window;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod ui;

pub mod mobile;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
gpui::actions!(
    crusty_global,
    [
        QuickSearch,
        EscapePressed,
        ToggleFullscreen,
        OpenSettings,
        RefreshView,
        GoBack,
    ]
);

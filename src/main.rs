#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod assets;
mod backend;
mod http;
mod tokio_rt;
mod ui;

use gpui::{
    App, AppContext, Application, Bounds, TitlebarOptions, Window, WindowBounds, WindowOptions,
    actions, px, size,
};

use assets::{EmbeddedAssets, load_bundled_fonts};
use http::ReqwestHttpClient;

actions!(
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

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    backend::app_updater::cleanup_old_updater_files();

    Application::new()
        .with_assets(EmbeddedAssets)
        .run(|cx: &mut App| {
            load_bundled_fonts(cx);
            cx.set_http_client(ReqwestHttpClient::new());
            ui::widgets::text_input::register_key_bindings(cx);

            cx.bind_keys([
                gpui::KeyBinding::new("secondary-k", QuickSearch, None),
                gpui::KeyBinding::new("escape", EscapePressed, None),
                gpui::KeyBinding::new("f11", ToggleFullscreen, None),
                gpui::KeyBinding::new("secondary-,", OpenSettings, None),
                gpui::KeyBinding::new("secondary-r", RefreshView, None),
                gpui::KeyBinding::new("f5", RefreshView, None),
                gpui::KeyBinding::new("alt-left", GoBack, None),
            ]);

            let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(960.), px(640.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("CrustyFin".into()),
                    appears_transparent: false,
                    traffic_light_position: None,
                }),
                app_id: Some("com.crustyfin.desktop".into()),
                ..Default::default()
            };

            cx.open_window(options, |window, cx| {
                configure_native_window_chrome(window);
                cx.new(ui::app_view::CrustyFinApp::new)
            })
            .expect("Failed to open CrustyFin main window");

            cx.activate(true);
        });
}

#[cfg(target_os = "windows")]
fn configure_native_window_chrome(window: &mut Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        SetWindowLongPtrW, SetWindowPos, WS_CAPTION,
    };

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(win32.hwnd.get() as *mut core::ffi::c_void);
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let wanted = WS_CAPTION.0 as isize;
        if (style & wanted) != wanted {
            SetWindowLongPtrW(hwnd, GWL_STYLE, style | wanted);
        }
        let dark_mode: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_mode as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<i32>() as u32,
        );
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
        );
    }
}

#[cfg(not(target_os = "windows"))]
fn configure_native_window_chrome(_window: &mut Window) {}

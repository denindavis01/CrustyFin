#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

#[cfg(not(any(target_os = "android", target_os = "ios")))]
use crustyfin::{
    EscapePressed, GoBack, OpenSettings, QuickSearch, RefreshView, ToggleFullscreen,
    assets::{EmbeddedAssets, load_bundled_fonts},
    backend, desktop_window,
    http::ReqwestHttpClient,
    ui,
};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use gpui::{
    App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};

/// Release builds have no console (`windows_subsystem = "windows"`), so without this a panic would
/// vanish without a trace. Append a token-redacted report to `<cache dir>/crash.log`, then defer
/// to the default hook.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let report = format!(
            "[{}] CrustyFin {} panic on thread '{}': {}\n",
            chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            env!("CARGO_PKG_VERSION"),
            thread.name().unwrap_or("<unnamed>"),
            info
        );
        let report = backend::normalizer::redact_secrets_in_text(&report);
        let dir = backend::cache::default_cache_dir();
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("crash.log");
        // Keep the log bounded: start over once it grows past 1 MB.
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > 1024 * 1024) {
            let _ = std::fs::remove_file(&path);
        }
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            use std::io::Write as _;
            let _ = f.write_all(report.as_bytes());
        }
        default_hook(info);
    }));
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    install_panic_hook();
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
                let sys_is_light = matches!(
                    window.appearance(),
                    gpui::WindowAppearance::Light | gpui::WindowAppearance::VibrantLight
                );
                let app = cx.new(|cx| ui::app_view::CrustyFinApp::new(sys_is_light, cx));
                let state = app.read(cx).state_entity();
                desktop_window::configure_native_window_chrome(window, !ui::theme::is_light_mode());
                window.on_window_should_close(cx, move |_win, cx| {
                    let player_view = state.read(cx).active_inbuilt_player.clone();
                    let stopped_inbuilt =
                        player_view.and_then(|pv| pv.update(cx, |v, cx| v.close_from_state(cx)));
                    state.update(cx, |s, _| {
                        s.flush_active_playback_on_app_close(stopped_inbuilt);
                    });
                    true
                });
                app
            })
            .expect("Failed to open CrustyFin main window");

            cx.activate(true);
        });
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn main() {}

use gpui::{
    Animation, AnimationExt, App, AppContext, Context, CursorStyle, Entity, IntoElement,
    MouseButton, SharedString, Subscription, Window, div, prelude::*, px,
};
use std::collections::HashMap;
use std::time::Duration;

use crate::backend::{
    app_updater::{self, AppUpdateApplyResult, AppUpdateInfo, GITHUB_RELEASES_URL},
    models::{HomeSectionKind, JellyfinServer, JellyfinSession, PlaybackEngineMode, UiScaleMode},
    mpv_runner::{
        self, DetectedSystemPlayer, InbuiltLibMpvStatus, MpvInstallSource, MpvLocalStatus,
        MpvReleaseInfo,
    },
    normalizer::{is_probable_local_url, normalize_server_url, server_urls_equal},
};
use crate::ui::app_state::{CrustyFinState, SettingsTab};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{self, DisplayMetrics, colors, hover_pill_layer, lerp_hsla, radii};
use crate::ui::transitions;
use crate::ui::widgets::text_input::{TextInput, TextInputEvent};

const AUDIO_LANGS: &[(&str, &str)] = &[
    ("original", "Original (Native)"),
    ("eng", "English"),
    ("jpn", "Japanese"),
    ("fre", "French"),
    ("spa", "Spanish"),
    ("ger", "German"),
    ("kor", "Korean"),
    ("chi", "Chinese"),
    ("hin", "Hindi"),
    ("mal", "Malayalam"),
    ("tam", "Tamil"),
    ("rus", "Russian"),
];

const SUB_LANGS: &[(&str, &str)] = &[
    ("eng", "English"),
    ("jpn", "Japanese"),
    ("fre", "French"),
    ("spa", "Spanish"),
    ("ger", "German"),
    ("kor", "Korean"),
    ("chi", "Chinese"),
    ("ara", "Arabic"),
    ("rus", "Russian"),
];

#[derive(Debug, Clone)]
enum SettingsPingState {
    Checking,
    Online { ms: u64, is_local: bool },
    Offline,
}

pub struct SettingsModal {
    app_state: Entity<CrustyFinState>,
    tab: SettingsTab,
    saved_flash: bool,
    conn_local_url: Entity<TextInput>,
    conn_remote_url: Entity<TextInput>,
    conn_user: Entity<TextInput>,
    conn_pass: Entity<TextInput>,
    is_connecting: bool,
    connect_error: Option<String>,
    ping_states: HashMap<String, SettingsPingState>,
    mpv_status: MpvLocalStatus,
    mpv_latest: Option<MpvReleaseInfo>,
    mpv_checking: bool,
    mpv_installing: bool,
    mpv_msg: Option<(String, bool)>,
    libmpv_status: InbuiltLibMpvStatus,
    libmpv_latest: Option<MpvReleaseInfo>,
    libmpv_checking: bool,
    libmpv_installing: bool,
    libmpv_msg: Option<(String, bool)>,
    system_players: Vec<DetectedSystemPlayer>,
    custom_player_input: Entity<TextInput>,
    app_update: Option<AppUpdateInfo>,
    app_checking: bool,
    app_installing: bool,
    app_msg: Option<(String, bool)>,
    gh_token_input: Entity<TextInput>,
    show_token_input: bool,
    _subs: Vec<Subscription>,
}

impl SettingsModal {
    pub fn new(app_state: Entity<CrustyFinState>, tab: SettingsTab, cx: &mut Context<Self>) -> Self {
        let conn_local_url = cx.new(|cx| {
            TextInput::new(cx)
                .with_placeholder("http://192.168.1.100:8096 (Local LAN — tried first)")
                .monospace(true)
        });
        let conn_remote_url = cx.new(|cx| {
            TextInput::new(cx)
                .with_placeholder("https://jellyfin.example.com (Remote HTTPS — fallback)")
                .monospace(true)
        });
        let conn_user = cx.new(|cx| TextInput::new(cx).with_placeholder("Username"));
        let conn_pass = cx.new(|cx| TextInput::new(cx).with_placeholder("Password").password(true));
        let saved_tok = app_state
            .read(cx)
            .cache
            .get_setting("github_update_token")
            .ok()
            .flatten()
            .unwrap_or_default();
        let gh_token_input = cx.new(|cx| {
            let mut inp = TextInput::new(cx)
                .with_placeholder("github_pat_... (optional token for private repo)")
                .monospace(true)
                .password(true);
            if !saved_tok.is_empty() {
                inp = inp.with_initial_value(saved_tok);
            }
            inp
        });

        let sub_local = cx.subscribe(&conn_local_url, |this, _, ev: &TextInputEvent, cx| {
            if matches!(ev, TextInputEvent::Submit(_)) {
                this.connect_server(cx);
            }
        });
        let sub_remote = cx.subscribe(&conn_remote_url, |this, _, ev: &TextInputEvent, cx| {
            if matches!(ev, TextInputEvent::Submit(_)) {
                this.connect_server(cx);
            }
        });
        let sub_user = cx.subscribe(&conn_user, |this, _, ev: &TextInputEvent, cx| {
            if matches!(ev, TextInputEvent::Submit(_)) {
                this.connect_server(cx);
            }
        });
        let sub_pass = cx.subscribe(&conn_pass, |this, _, ev: &TextInputEvent, cx| {
            if matches!(ev, TextInputEvent::Submit(_)) {
                this.connect_server(cx);
            }
        });
        let sub_tok = cx.subscribe(&gh_token_input, |this, _, ev: &TextInputEvent, cx| {
            if matches!(ev, TextInputEvent::Submit(_)) {
                this.save_github_token(cx);
            }
        });

        let custom_saved = app_state
            .read(cx)
            .mpv_settings
            .custom_player_path
            .clone();
        let custom_player_input = cx.new(|cx| {
            let mut inp = TextInput::new(cx)
                .with_placeholder("Path to custom player binary (e.g. C:\\Program Files\\VideoLAN\\VLC\\vlc.exe)")
                .monospace(true);
            if !custom_saved.is_empty() {
                inp = inp.with_initial_value(custom_saved);
            }
            inp
        });
        let sub_custom_player = cx.subscribe(&custom_player_input, |this, _, ev: &TextInputEvent, cx| {
            if matches!(ev, TextInputEvent::Submit(_)) {
                this.save_custom_player_path(cx);
            }
        });

        let mpv_status = mpv_runner::detect_mpv_status();
        let libmpv_status = mpv_runner::detect_libmpv_status();
        let system_players = mpv_runner::detect_system_players();
        let mut this = Self {
            app_state,
            tab,
            saved_flash: false,
            conn_local_url,
            conn_remote_url,
            conn_user,
            conn_pass,
            is_connecting: false,
            connect_error: None,
            ping_states: HashMap::new(),
            mpv_status,
            mpv_latest: None,
            mpv_checking: false,
            mpv_installing: false,
            mpv_msg: None,
            libmpv_status,
            libmpv_latest: None,
            libmpv_checking: false,
            libmpv_installing: false,
            libmpv_msg: None,
            system_players,
            custom_player_input,
            app_update: None,
            app_checking: false,
            app_installing: false,
            app_msg: None,
            gh_token_input,
            show_token_input: false,
            _subs: vec![sub_local, sub_remote, sub_user, sub_pass, sub_tok, sub_custom_player],
        };
        if tab == SettingsTab::Servers {
            this.ping_all_servers(cx);
        } else if tab == SettingsTab::Engine {
            this.refresh_engine_and_app_checks(cx);
        }
        this
    }

    fn ping_all_servers(&mut self, cx: &mut Context<Self>) {
        let servers = self.app_state.read(cx).saved_servers.clone();
        let jf = self.app_state.read(cx).jellyfin.clone();
        for srv in servers {
            let sid = srv.id.clone();
            let (local_ep, remote_ep) = srv.normalized_endpoints();
            self.ping_states.insert(sid.clone(), SettingsPingState::Checking);
            let jf_c = jf.clone();
            cx.spawn(async move |this, cx| {
                let res = crate::tokio_rt::run_tokio(async move {
                    jf_c.resolve_best_endpoint(local_ep.as_deref(), remote_ep.as_deref())
                        .await
                })
                .await;
                let _ = this.update(cx, |this, cx| {
                    match res {
                        Ok(ep) => {
                            this.ping_states.insert(
                                sid,
                                SettingsPingState::Online {
                                    ms: ep.ping_ms,
                                    is_local: ep.is_local,
                                },
                            );
                            this.app_state.update(cx, |st, _| {
                                let _ = st.cache.update_server_ping(&ep.url, ep.ping_ms, &ep.info.version);
                                st.persist_from_cache();
                            });
                        }
                        Err(_) => {
                            this.ping_states.insert(sid, SettingsPingState::Offline);
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    fn switch_to_server(&mut self, srv: JellyfinServer, cx: &mut Context<Self>) {
        let saved_profile = self.app_state.read(cx).preferred_profile_for_server(&srv);
        if let Some(mut sess) = saved_profile {
            let jf = self.app_state.read(cx).jellyfin.clone();
            let (local_ep, remote_ep) = srv.normalized_endpoints();
            self.is_connecting = true;
            self.connect_error = None;
            cx.notify();
            cx.spawn(async move |this, cx| {
                let l = local_ep.clone();
                let r = remote_ep.clone();
                let res = crate::tokio_rt::run_tokio(async move {
                    jf.resolve_best_endpoint(l.as_deref(), r.as_deref()).await
                })
                .await;
                let _ = this.update(cx, |this, cx| {
                    this.is_connecting = false;
                    match res {
                        Ok(ep) => {
                            sess.server_url = ep.url;
                            sess.local_url = local_ep;
                            sess.remote_url = remote_ep;
                            this.app_state.update(cx, |s, cx| s.activate_session(sess, cx));
                        }
                        Err(e) => {
                            this.connect_error = Some(format!("{:#}", e));
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        } else {
            self.app_state.update(cx, |s, cx| {
                s.open_profile_switcher(false, Some(srv.url.clone()), cx);
            });
        }
    }

    fn flash_saved(&mut self, cx: &mut Context<Self>) {
        self.saved_flash = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = this.update(cx, |this, cx| {
                this.saved_flash = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn connect_server(&mut self, cx: &mut Context<Self>) {
        let raw_local = self.conn_local_url.read(cx).text().trim().to_string();
        let raw_remote = self.conn_remote_url.read(cx).text().trim().to_string();
        let user = self.conn_user.read(cx).text().trim().to_string();
        let pass = self.conn_pass.read(cx).text().to_string();
        if (raw_local.is_empty() && raw_remote.is_empty()) || user.is_empty() {
            self.connect_error = Some("Enter at least a Local or Remote URL plus username".into());
            cx.notify();
            return;
        }
        let clean_local = normalize_server_url(&raw_local);
        let clean_remote = normalize_server_url(&raw_remote);
        let (local_ep, mut remote_ep) = if !clean_local.is_empty() && !clean_remote.is_empty() {
            (Some(clean_local), Some(clean_remote))
        } else if !clean_local.is_empty() {
            if is_probable_local_url(&clean_local) {
                (Some(clean_local), None)
            } else {
                (None, Some(clean_local))
            }
        } else {
            (None, Some(clean_remote))
        };
        if let (Some(l), Some(r)) = (&local_ep, &remote_ep) {
            if server_urls_equal(l, r) {
                remote_ep = None;
            }
        }

        let jf = self.app_state.read(cx).jellyfin.clone();
        self.is_connecting = true;
        self.connect_error = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let l_req = local_ep.clone();
            let r_req = remote_ep.clone();
            let res = crate::tokio_rt::run_tokio(async move {
                let ep = jf
                    .resolve_best_endpoint(l_req.as_deref(), r_req.as_deref())
                    .await?;
                let auth = jf.authenticate(&ep.url, &user, &pass).await?;
                anyhow::Ok(JellyfinSession {
                    server_url: ep.url,
                    user_id: auth.user.id,
                    username: auth.user.name,
                    token: auth.access_token,
                    server_name: Some(ep.info.server_name),
                    server_id: auth.server_id.or(Some(ep.info.id)),
                    primary_image_tag: auth.user.primary_image_tag,
                    local_url: local_ep,
                    remote_url: remote_ep,
                })
            })
            .await;

            let _ = this.update(cx, |this, cx| {
                this.is_connecting = false;
                match res {
                    Ok(sess) => {
                        this.app_state.update(cx, |s, cx| s.activate_session(sess, cx));
                    }
                    Err(e) => {
                        this.connect_error = Some(format!("{:#}", e));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn saved_github_token(&self, cx: &App) -> Option<String> {
        self.app_state
            .read(cx)
            .cache
            .get_setting("github_update_token")
            .ok()
            .flatten()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    fn refresh_engine_and_app_checks(&mut self, cx: &mut Context<Self>) {
        self.mpv_status = mpv_runner::detect_mpv_status();
        self.libmpv_status = mpv_runner::detect_libmpv_status();
        self.system_players = mpv_runner::detect_system_players();
        if self.mpv_latest.is_none() && !self.mpv_checking {
            self.check_mpv_update(cx);
        }
        if self.libmpv_latest.is_none() && !self.libmpv_checking {
            self.check_libmpv_update(cx);
        }
        if self.app_update.is_none() && !self.app_checking {
            self.check_app_update(cx);
        }
        cx.notify();
    }

    fn rescan_system_players(&mut self, cx: &mut Context<Self>) {
        self.system_players = mpv_runner::detect_system_players();
        cx.notify();
    }

    fn save_custom_player_path(&mut self, cx: &mut Context<Self>) {
        let path = self.custom_player_input.read(cx).text().trim().to_string();
        self.app_state.update(cx, |s, cx| {
            s.mpv_settings.custom_player_path = path;
            s.mpv_settings.external_player_id = "custom".to_string();
            let _ = s.cache.set_mpv_settings(&s.mpv_settings);
            cx.notify();
        });
        self.flash_saved(cx);
    }

    fn check_libmpv_update(&mut self, cx: &mut Context<Self>) {
        if self.libmpv_checking {
            return;
        }
        self.libmpv_status = mpv_runner::detect_libmpv_status();
        self.libmpv_checking = true;
        self.libmpv_msg = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = crate::tokio_rt::run_tokio(async move {
                mpv_runner::check_latest_libmpv_release().await
            })
            .await;

            let _ = this.update(cx, |this, cx| {
                this.libmpv_checking = false;
                this.libmpv_status = mpv_runner::detect_libmpv_status();
                match res {
                    Ok(rel) => {
                        let msg = if !this.libmpv_status.available {
                            format!("Ready to install inbuilt libmpv {}", rel.tag_name)
                        } else if this
                            .libmpv_status
                            .version
                            .as_deref()
                            .map(|v| crate::backend::app_updater::is_newer_semver(&rel.tag_name, v))
                            .unwrap_or(false)
                        {
                            format!("Inbuilt engine update available: {}", rel.tag_name)
                        } else {
                            format!("Inbuilt libmpv ready ({})", rel.tag_name)
                        };
                        this.libmpv_latest = Some(rel);
                        this.libmpv_msg = Some((msg, false));
                    }
                    Err(e) => {
                        this.libmpv_msg = Some((format!("{:#}", e), true));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn install_or_update_libmpv(&mut self, cx: &mut Context<Self>) {
        if self.libmpv_installing {
            return;
        }
        self.libmpv_installing = true;
        self.libmpv_msg = Some(("Downloading & installing inbuilt libmpv engine...".into(), false));
        let cached = self.libmpv_latest.clone();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = crate::tokio_rt::run_tokio(async move {
                let rel = match cached {
                    Some(r) => r,
                    None => mpv_runner::check_latest_libmpv_release().await?,
                };
                let status = mpv_runner::install_or_update_libmpv(&rel).await?;
                anyhow::Ok((rel, status))
            })
            .await;

            let _ = this.update(cx, |this, cx| {
                this.libmpv_installing = false;
                match res {
                    Ok((rel, status)) => {
                        this.libmpv_status = status;
                        this.libmpv_latest = Some(rel.clone());
                        this.libmpv_msg = Some((
                            format!("Inbuilt libmpv {} installed cleanly", rel.tag_name),
                            false,
                        ));
                        this.flash_saved(cx);
                    }
                    Err(e) => {
                        this.libmpv_status = mpv_runner::detect_libmpv_status();
                        this.libmpv_msg = Some((format!("{:#}", e), true));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn check_mpv_update(&mut self, cx: &mut Context<Self>) {
        if self.mpv_checking {
            return;
        }
        self.mpv_status = mpv_runner::detect_mpv_status();
        self.mpv_checking = true;
        self.mpv_msg = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = crate::tokio_rt::run_tokio(async move {
                mpv_runner::check_latest_mpv_release().await
            })
            .await;

            let _ = this.update(cx, |this, cx| {
                this.mpv_checking = false;
                this.mpv_status = mpv_runner::detect_mpv_status();
                match res {
                    Ok(rel) => {
                        let has_upd = mpv_runner::mpv_update_available(&this.mpv_status, &rel);
                        let msg = if this.mpv_status.path.is_none() {
                            format!("Ready to install MPV {}", rel.tag_name)
                        } else if has_upd {
                            format!("Update available: MPV {}", rel.tag_name)
                        } else {
                            format!("MPV is up to date ({})", rel.tag_name)
                        };
                        this.mpv_latest = Some(rel);
                        this.mpv_msg = Some((msg, false));
                    }
                    Err(e) => {
                        this.mpv_msg = Some((format!("{:#}", e), true));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn install_or_update_mpv(&mut self, cx: &mut Context<Self>) {
        if self.mpv_installing {
            return;
        }
        self.mpv_installing = true;
        self.mpv_msg = Some(("Downloading & installing official MPV...".into(), false));
        let cached_release = self.mpv_latest.clone();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = crate::tokio_rt::run_tokio(async move {
                let rel = match cached_release {
                    Some(r) => r,
                    None => mpv_runner::check_latest_mpv_release().await?,
                };
                let status = mpv_runner::install_or_update_mpv(&rel).await?;
                anyhow::Ok((rel, status))
            })
            .await;

            let _ = this.update(cx, |this, cx| {
                this.mpv_installing = false;
                match res {
                    Ok((rel, status)) => {
                        this.mpv_status = status;
                        this.mpv_latest = Some(rel.clone());
                        this.mpv_msg = Some((
                            format!("Installed MPV {} cleanly", rel.tag_name),
                            false,
                        ));
                        this.flash_saved(cx);
                    }
                    Err(e) => {
                        this.mpv_status = mpv_runner::detect_mpv_status();
                        this.mpv_msg = Some((format!("{:#}", e), true));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn check_app_update(&mut self, cx: &mut Context<Self>) {
        if self.app_checking {
            return;
        }
        self.app_checking = true;
        self.app_msg = None;
        let saved_tok = self.saved_github_token(cx);
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = crate::tokio_rt::run_tokio(async move {
                app_updater::check_for_app_update(saved_tok.as_deref()).await
            })
            .await;

            let _ = this.update(cx, |this, cx| {
                this.app_checking = false;
                match res {
                    Ok(info) => {
                        if info.auth_required {
                            this.show_token_input = true;
                        }
                        this.app_update = Some(info);
                    }
                    Err(e) => {
                        this.app_msg = Some((format!("{:#}", e), true));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn install_app_update(&mut self, cx: &mut Context<Self>) {
        if self.app_installing {
            return;
        }
        let Some(info) = self.app_update.clone() else {
            self.check_app_update(cx);
            return;
        };
        let saved_tok = self.saved_github_token(cx);
        self.app_installing = true;
        self.app_msg = Some(("Downloading release update from GitHub...".into(), false));
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = crate::tokio_rt::run_tokio(async move {
                app_updater::download_and_install_app_update(&info, saved_tok.as_deref()).await
            })
            .await;

            let mut should_quit = false;
            let _ = this.update(cx, |this, cx| {
                this.app_installing = false;
                match res {
                    Ok(AppUpdateApplyResult::Restarting) => {
                        this.app_msg = Some(("Update installed — restarting CrustyFin...".into(), false));
                        should_quit = true;
                    }
                    Ok(AppUpdateApplyResult::Revealed(path)) => {
                        this.app_msg = Some((
                            format!("Downloaded update to {} (close & launch new build)", path.display()),
                            false,
                        ));
                    }
                    Err(e) => {
                        this.app_msg = Some((format!("{:#}", e), true));
                    }
                }
                cx.notify();
            });
            if should_quit {
                let _ = cx.update(|cx| cx.quit());
            }
        })
        .detach();
    }

    fn save_github_token(&mut self, cx: &mut Context<Self>) {
        let raw = self.gh_token_input.read(cx).text().trim().to_string();
        self.app_state.update(cx, |s, _| {
            if raw.is_empty() {
                let _ = s.cache.delete_setting("github_update_token");
            } else {
                let _ = s.cache.set_setting("github_update_token", &raw);
            }
        });
        self.show_token_input = false;
        self.flash_saved(cx);
        self.check_app_update(cx);
    }

    fn clear_github_token(&mut self, cx: &mut Context<Self>) {
        self.gh_token_input.update(cx, |inp, cx| inp.set_text("", cx));
        self.app_state.update(cx, |s, _| {
            let _ = s.cache.delete_setting("github_update_token");
        });
        self.show_token_input = false;
        self.check_app_update(cx);
    }
}

impl Render for SettingsModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let st = self.app_state.read(cx);
        let active_session = st.active_session.clone();
        let saved_servers: Vec<(JellyfinServer, bool)> = st
            .saved_servers
            .iter()
            .map(|s| (s.clone(), st.preferred_profile_for_server(s).is_some()))
            .collect();
        let prefs = st.media_prefs.clone();
        let home_prefs = st.home_prefs.normalized();
        let vp = window.viewport_size();
        let metrics = DisplayMetrics::compute(vp.width.into(), vp.height.into(), home_prefs.ui_scale);
        let ui_scale = metrics.scale;
        let mpv = st.mpv_settings.clone();
        let profile_label = active_session
            .as_ref()
            .map(|s| s.username.clone())
            .unwrap_or_else(|| "Current User".to_string());
        let remote_val = self.conn_remote_url.read(cx).text().trim().to_string();
        let remote_plain_http = remote_val.to_ascii_lowercase().starts_with("http://")
            && !is_probable_local_url(&remote_val);

        div()
            .id("settings-backdrop")
            .occlude()
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
            .absolute()
            .inset_0()
            .bg(colors::overlay_backdrop())
            .flex()
            .items_center()
            .justify_center()
            .p(px(metrics.s(24.)))
            .on_click(cx.listener(|this, _, _, cx| {
                this.app_state.update(cx, |s, cx| {
                    s.active_modal = None;
                    cx.notify();
                });
            }))
            .child(
                div()
                    .id("settings-panel")
                    .w(px(metrics.s(740.).min((metrics.vw - metrics.s(48.)).max(420.))))
                    .max_w_full()
                    .max_h(px(metrics.s(800.).min((metrics.vh - metrics.s(48.)).max(400.))))
                    .rounded(radii::modal())
                    .bg(colors::surface())
                    .border_1()
                    .border_color(colors::border_subtle())
                    .shadow_2xl()
                    .overflow_hidden()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .flex()
                    .flex_col()
                    // Header
                    .child(
                        div()
                            .px(px(metrics.s(24.)))
                            .py(px(metrics.s(18.)))
                            .border_b_1()
                            .border_color(colors::border_faint())
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(metrics.s(12.)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .flex()
                                    .items_center()
                                    .gap(px(metrics.s(10.)))
                                    .child(icon(IconName::Settings, metrics.s(17.), colors::text_secondary()))
                                    .child(
                                        div()
                                            .font_family(theme::FONT_MONO)
                                            .text_size(px(metrics.s(13.)))
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(colors::white())
                                            .child("SETTINGS & PREFERENCES"),
                                    )
                                    .when(self.saved_flash, |r| {
                                        r.child(
                                            div()
                                                .px(px(metrics.s(9.)))
                                                .py(px(metrics.s(2.)))
                                                .rounded(radii::pill())
                                                .bg(colors::emerald_tint())
                                                .border_1()
                                                .border_color(colors::emerald_border())
                                                .text_size(px(metrics.s(11.)))
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(colors::emerald_light())
                                                .child("Saved"),
                                        )
                                    }),
                            )
                            .child({
                                let close_t = transitions::is_hover_animated("settings-close");
                                div()
                                    .id("settings-close")
                                    .relative()
                                    .flex_shrink_0()
                                    .cursor(CursorStyle::PointingHand)
                                    .size(px(metrics.s(32.)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .on_hover(|hovered, window, cx| {
                                        transitions::set_target(
                                            "settings-close",
                                            if *hovered { 1.0 } else { 0.0 },
                                            165,
                                            window,
                                            cx,
                                        );
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.app_state.update(cx, |s, cx| {
                                            s.active_modal = None;
                                            cx.notify();
                                        });
                                    }))
                                    .child(hover_pill_layer(
                                        close_t,
                                        1.5 * ui_scale,
                                        radii::pill(),
                                        lerp_hsla(
                                            colors::pill_surface(),
                                            colors::pill_hover(),
                                            close_t,
                                        ),
                                        lerp_hsla(
                                            gpui::rgba(0x00000000).into(),
                                            colors::border_medium(),
                                            close_t,
                                        ),
                                        colors::white(),
                                        0.22,
                                    ))
                                    .child(icon(
                                        IconName::X,
                                        metrics.s(15.),
                                        lerp_hsla(
                                            colors::text_secondary(),
                                            colors::white(),
                                            close_t,
                                        ),
                                    ))
                            }),
                    )
                    // Tabs bar
                    .child(
                        div()
                            .px(px(metrics.s(24.)))
                            .py(px(metrics.s(12.)))
                            .border_b_1()
                            .border_color(colors::border_faint())
                            .flex()
                            .items_center()
                            .gap(px(metrics.s(8.)))
                            .child(settings_tab_btn("st-t-srv", "Servers & Profiles", IconName::Server, self.tab == SettingsTab::Servers, ui_scale, cx.listener(|this, _, _, cx| {
                                this.tab = SettingsTab::Servers;
                                this.ping_all_servers(cx);
                                cx.notify();
                            })))
                            .child(settings_tab_btn("st-t-home", "Home & Interface", IconName::Home, self.tab == SettingsTab::HomeLayout, ui_scale, cx.listener(|this, _, _, cx| {
                                this.tab = SettingsTab::HomeLayout;
                                cx.notify();
                            })))
                            .child(settings_tab_btn("st-t-pref", "Audio & Subtitles", IconName::Languages, self.tab == SettingsTab::Preferences, ui_scale, cx.listener(|this, _, _, cx| {
                                this.tab = SettingsTab::Preferences;
                                cx.notify();
                            })))
                            .child(settings_tab_btn("st-t-eng", "MPV Engine & Hardware", IconName::Cpu, self.tab == SettingsTab::Engine, ui_scale, cx.listener(|this, _, _, cx| {
                                this.tab = SettingsTab::Engine;
                                this.refresh_engine_and_app_checks(cx);
                            }))),
                    )
                    // Scrollable Body
                    .child(
                        div()
                            .id("settings-scroll-body")
                            .flex_1()
                            .overflow_y_scroll()
                            .p(px(metrics.s(24.)))
                            .flex()
                            .flex_col()
                            .gap(px(metrics.s(20.)))
                            .map(|body| match self.tab {
                                SettingsTab::Servers => body
                                    .when_some(active_session.as_ref(), |col, sess| {
                                        col.child(
                                            div()
                                                .p(px(16.))
                                                .rounded(radii::control())
                                                .bg(colors::emerald_tint())
                                                .border_1()
                                                .border_color(colors::emerald_border())
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(3.))
                                                        .child(
                                                            div()
                                                                .text_size(px(13.))
                                                                .font_weight(gpui::FontWeight::BOLD)
                                                                .text_color(colors::white())
                                                                .child(format!(
                                                                    "Active Session: {} @ {}",
                                                                    sess.username,
                                                                    sess.server_name.as_deref().unwrap_or("Jellyfin")
                                                                )),
                                                        )
                                                        .child(
                                                            div()
                                                                .font_family(theme::FONT_MONO)
                                                                .text_size(px(11.))
                                                                .text_color(colors::emerald_light())
                                                                .child(sess.server_url.clone()),
                                                        ),
                                                )
                                                .child({
                                                    let sw_t =
                                                        transitions::is_hover_animated("st-switch-prof");
                                                    div()
                                                        .id("st-switch-prof")
                                                        .relative()
                                                        .cursor(CursorStyle::PointingHand)
                                                        .px(px(14.))
                                                        .py(px(7.))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .text_size(px(12.))
                                                        .font_weight(gpui::FontWeight::BOLD)
                                                        .text_color(colors::black())
                                                        .on_hover(|hovered, window, cx| {
                                                            transitions::set_target(
                                                                "st-switch-prof",
                                                                if *hovered { 1.0 } else { 0.0 },
                                                                175,
                                                                window,
                                                                cx,
                                                            );
                                                        })
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.app_state.update(cx, |s, cx| {
                                                                s.open_profile_switcher(false, None, cx);
                                                            });
                                                        }))
                                                        .child(hover_pill_layer(
                                                            sw_t,
                                                            1.5 * ui_scale,
                                                            radii::pill(),
                                                            lerp_hsla(
                                                                colors::white(),
                                                                gpui::rgb(0xF4F4F5).into(),
                                                                sw_t,
                                                            ),
                                                            colors::white(),
                                                            colors::white(),
                                                            0.34,
                                                        ))
                                                        .child("Switch Profile")
                                                }),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(8.))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(
                                                        div()
                                                            .text_size(px(12.))
                                                            .font_weight(gpui::FontWeight::BOLD)
                                                            .text_color(colors::text_muted())
                                                            .child("SAVED SERVERS"),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(8.))
                                                            .child({
                                                                let ping_t = transitions::is_hover_animated("st-refresh-pings");
                                                                div()
                                                                    .id("st-refresh-pings")
                                                                    .relative()
                                                                    .cursor(CursorStyle::PointingHand)
                                                                    .px(px(10.))
                                                                    .py(px(4.))
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .text_size(px(11.))
                                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                                    .text_color(lerp_hsla(
                                                                        colors::text_secondary(),
                                                                        colors::white(),
                                                                        ping_t,
                                                                    ))
                                                                    .on_hover(|hovered, window, cx| {
                                                                        transitions::set_target(
                                                                            "st-refresh-pings",
                                                                            if *hovered { 1.0 } else { 0.0 },
                                                                            170,
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    })
                                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                                        this.ping_all_servers(cx);
                                                                    }))
                                                                    .child(hover_pill_layer(
                                                                        ping_t,
                                                                        1.5 * ui_scale,
                                                                        radii::pill(),
                                                                        lerp_hsla(
                                                                            colors::pill_surface(),
                                                                            colors::pill_hover(),
                                                                            ping_t,
                                                                        ),
                                                                        lerp_hsla(
                                                                            colors::border_subtle(),
                                                                            colors::border_strong(),
                                                                            ping_t,
                                                                        ),
                                                                        colors::white(),
                                                                        0.20,
                                                                    ))
                                                                    .child("Ping All")
                                                            })
                                                            .child({
                                                                let mng_t = transitions::is_hover_animated("st-manage-srvs");
                                                                div()
                                                                    .id("st-manage-srvs")
                                                                    .relative()
                                                                    .cursor(CursorStyle::PointingHand)
                                                                    .px(px(10.))
                                                                    .py(px(4.))
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .text_size(px(11.))
                                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                                    .text_color(colors::white())
                                                                    .on_hover(|hovered, window, cx| {
                                                                        transitions::set_target(
                                                                            "st-manage-srvs",
                                                                            if *hovered { 1.0 } else { 0.0 },
                                                                            170,
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    })
                                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                                        this.app_state.update(cx, |s, cx| {
                                                                            s.open_profile_switcher(true, None, cx);
                                                                        });
                                                                    }))
                                                                    .child(hover_pill_layer(
                                                                        mng_t,
                                                                        1.5 * ui_scale,
                                                                        radii::pill(),
                                                                        lerp_hsla(
                                                                            colors::pill_surface(),
                                                                            colors::pill_hover(),
                                                                            mng_t,
                                                                        ),
                                                                        lerp_hsla(
                                                                            colors::border_subtle(),
                                                                            colors::border_strong(),
                                                                            mng_t,
                                                                        ),
                                                                        colors::white(),
                                                                        0.22,
                                                                    ))
                                                                    .child("Manage / Add")
                                                            }),
                                                    ),
                                            )
                                            .children(saved_servers.iter().enumerate().map(|(idx, (s, has_saved_prof))| {
                                                let has_saved_prof = *has_saved_prof;
                                                let is_active_srv = active_session
                                                    .as_ref()
                                                    .map(|sess| s.matches_url(&sess.server_url))
                                                    .unwrap_or(false);
                                                let ping_badge = match self.ping_states.get(&s.id) {
                                                    Some(SettingsPingState::Online { ms, is_local }) => Some((
                                                        format!(
                                                            "{}ms • {}",
                                                            ms,
                                                            if *is_local { "Local" } else { "Remote" }
                                                        ),
                                                        colors::emerald_light(),
                                                    )),
                                                    Some(SettingsPingState::Offline) => Some(("Offline".to_string(), colors::red_light())),
                                                    Some(SettingsPingState::Checking) => Some(("...".to_string(), colors::text_muted())),
                                                    None => s.ping_ms.map(|ms| (format!("{}ms", ms), colors::emerald_light())),
                                                };
                                                let (local_ep, remote_ep) = s.normalized_endpoints();
                                                let srv_switch = s.clone();
                                                let srv_prof = s.clone();
                                                let srv_edit = s.clone();

                                                div()
                                                    .id(SharedString::from(format!("st-srv-row-{}", idx)))
                                                    .px(px(14.))
                                                    .py(px(10.))
                                                    .rounded(radii::control())
                                                    .bg(colors::modal_wizard())
                                                    .border_1()
                                                    .border_color(if is_active_srv {
                                                        colors::emerald_border()
                                                    } else {
                                                        colors::border_subtle()
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap(px(12.))
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(3.))
                                                            .child(
                                                                div()
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap(px(8.))
                                                                    .child(
                                                                        div()
                                                                            .text_size(px(13.))
                                                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                                                            .text_color(colors::white())
                                                                            .child(s.name.clone()),
                                                                    )
                                                                    .when(is_active_srv, |r| {
                                                                        r.child(
                                                                            div()
                                                                                .px(px(7.))
                                                                                .py(px(1.))
                                                                                .rounded(radii::pill())
                                                                                .bg(colors::emerald_tint())
                                                                                .border_1()
                                                                                .border_color(colors::emerald_border())
                                                                                .font_family(theme::FONT_MONO)
                                                                                .text_size(px(9.))
                                                                                .font_weight(gpui::FontWeight::BOLD)
                                                                                .text_color(colors::emerald_light())
                                                                                .child("ACTIVE"),
                                                                        )
                                                                    })
                                                                    .when_some(ping_badge, |r, (txt, col)| {
                                                                        r.child(
                                                                            div()
                                                                                .font_family(theme::FONT_MONO)
                                                                                .text_size(px(11.))
                                                                                .text_color(col)
                                                                                .child(txt),
                                                                        )
                                                                    }),
                                                            )
                                                            .when_some(local_ep, |col, l| {
                                                                col.child(
                                                                    div()
                                                                        .font_family(theme::FONT_MONO)
                                                                        .text_size(px(11.))
                                                                        .text_color(colors::text_muted())
                                                                        .truncate()
                                                                        .child(format!("LAN   {}", l)),
                                                                )
                                                            })
                                                            .when_some(remote_ep, |col, r| {
                                                                col.child(
                                                                    div()
                                                                        .font_family(theme::FONT_MONO)
                                                                        .text_size(px(11.))
                                                                        .text_color(colors::text_muted())
                                                                        .truncate()
                                                                        .child(format!("HTTPS {}", r)),
                                                                )
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(8.))
                                                            .when(!is_active_srv, |r| {
                                                                let sw_key = format!("st-srv-switch-{}", idx);
                                                                let sw_key_h = sw_key.clone();
                                                                let sw_t = transitions::is_hover_animated(&sw_key);
                                                                r.child(
                                                                    div()
                                                                        .id(SharedString::from(sw_key))
                                                                        .relative()
                                                                        .cursor(CursorStyle::PointingHand)
                                                                        .px(px(12.))
                                                                        .py(px(5.))
                                                                        .flex()
                                                                        .items_center()
                                                                        .justify_center()
                                                                        .text_size(px(11.))
                                                                        .font_weight(gpui::FontWeight::BOLD)
                                                                        .text_color(colors::black())
                                                                        .on_hover(move |hovered, window, cx| {
                                                                            transitions::set_target(
                                                                                &sw_key_h,
                                                                                if *hovered { 1.0 } else { 0.0 },
                                                                                170,
                                                                                window,
                                                                                cx,
                                                                            );
                                                                        })
                                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                                            this.switch_to_server(srv_switch.clone(), cx);
                                                                        }))
                                                                        .child(hover_pill_layer(
                                                                            sw_t,
                                                                            1.5 * ui_scale,
                                                                            radii::pill(),
                                                                            lerp_hsla(
                                                                                colors::white(),
                                                                                gpui::rgb(0xF4F4F5).into(),
                                                                                sw_t,
                                                                            ),
                                                                            colors::white(),
                                                                            colors::white(),
                                                                            0.30,
                                                                        ))
                                                                        .child(if has_saved_prof { "Switch" } else { "Connect" }),
                                                                )
                                                            })
                                                            .when(is_active_srv && s.has_dual_endpoints(), |r| {
                                                                let au_key = format!("st-srv-auto-{}", idx);
                                                                let au_key_h = au_key.clone();
                                                                let au_t = transitions::is_hover_animated(&au_key);
                                                                r.child(
                                                                    div()
                                                                        .id(SharedString::from(au_key))
                                                                        .relative()
                                                                        .cursor(CursorStyle::PointingHand)
                                                                        .px(px(10.))
                                                                        .py(px(5.))
                                                                        .flex()
                                                                        .items_center()
                                                                        .justify_center()
                                                                        .text_size(px(11.))
                                                                        .font_weight(gpui::FontWeight::BOLD)
                                                                        .text_color(colors::emerald_light())
                                                                        .on_hover(move |hovered, window, cx| {
                                                                            transitions::set_target(
                                                                                &au_key_h,
                                                                                if *hovered { 1.0 } else { 0.0 },
                                                                                170,
                                                                                window,
                                                                                cx,
                                                                            );
                                                                        })
                                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                                            this.switch_to_server(srv_edit.clone(), cx);
                                                                        }))
                                                                        .child(hover_pill_layer(
                                                                            au_t,
                                                                            1.5 * ui_scale,
                                                                            radii::pill(),
                                                                            lerp_hsla(
                                                                                colors::emerald_tint(),
                                                                                gpui::rgba(0x10B98136).into(),
                                                                                au_t,
                                                                            ),
                                                                            colors::emerald_border(),
                                                                            colors::emerald_light(),
                                                                            0.28,
                                                                        ))
                                                                        .child("Re-route"),
                                                                )
                                                            })
                                                            .child({
                                                                let pr_key = format!("st-srv-prof-{}", idx);
                                                                let pr_key_h = pr_key.clone();
                                                                let pr_t = transitions::is_hover_animated(&pr_key);
                                                                div()
                                                                    .id(SharedString::from(pr_key))
                                                                    .relative()
                                                                    .cursor(CursorStyle::PointingHand)
                                                                    .px(px(10.))
                                                                    .py(px(5.))
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .text_size(px(11.))
                                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                                    .text_color(lerp_hsla(
                                                                        colors::text_secondary(),
                                                                        colors::white(),
                                                                        pr_t,
                                                                    ))
                                                                    .on_hover(move |hovered, window, cx| {
                                                                        transitions::set_target(
                                                                            &pr_key_h,
                                                                            if *hovered { 1.0 } else { 0.0 },
                                                                            170,
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    })
                                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                                        this.app_state.update(cx, |st, cx| {
                                                                            st.open_profile_switcher(false, Some(srv_prof.url.clone()), cx);
                                                                        });
                                                                    }))
                                                                    .child(hover_pill_layer(
                                                                        pr_t,
                                                                        1.5 * ui_scale,
                                                                        radii::pill(),
                                                                        lerp_hsla(
                                                                            colors::pill_surface(),
                                                                            colors::pill_hover(),
                                                                            pr_t,
                                                                        ),
                                                                        lerp_hsla(
                                                                            colors::border_subtle(),
                                                                            colors::border_strong(),
                                                                            pr_t,
                                                                        ),
                                                                        colors::white(),
                                                                        0.20,
                                                                    ))
                                                                    .child("Profiles")
                                                            }),
                                                    )
                                            })),
                                    )
                                    // Connect new server form
                                    .child(
                                        div()
                                            .p(px(16.))
                                            .rounded(radii::control())
                                            .bg(colors::modal_wizard())
                                            .border_1()
                                            .border_color(colors::border_subtle())
                                            .flex()
                                            .flex_col()
                                            .gap(px(10.))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(
                                                        div()
                                                            .text_size(px(13.))
                                                            .font_weight(gpui::FontWeight::BOLD)
                                                            .text_color(colors::white())
                                                            .child("Quick Connect / Pair Dual-URL Server"),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(11.))
                                                            .text_color(colors::text_muted())
                                                            .child("Local prioritized • HTTPS fallback"),
                                                    ),
                                            )
                                            .when_some(self.connect_error.as_ref(), |c, err| {
                                                c.child(div().text_size(px(12.)).text_color(colors::red_light()).child(err.clone()))
                                            })
                                            .when(remote_plain_http, |c| {
                                                c.child(
                                                    div()
                                                        .px(px(10.))
                                                        .py(px(6.))
                                                        .rounded(px(8.))
                                                        .bg(colors::amber_tint())
                                                        .border_1()
                                                        .border_color(colors::amber_border())
                                                        .text_size(px(11.))
                                                        .text_color(colors::amber_light())
                                                        .child("Remote URL uses unencrypted HTTP — HTTPS (e.g. Cloudflare Tunnel) is recommended."),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .h(px(40.))
                                                    .px(px(12.))
                                                    .rounded(radii::control())
                                                    .bg(colors::surface())
                                                    .border_1()
                                                    .border_color(colors::border_medium())
                                                    .flex()
                                                    .items_center()
                                                    .child(div().flex_1().h_full().flex().items_center().child(self.conn_local_url.clone())),
                                            )
                                            .child(
                                                div()
                                                    .h(px(40.))
                                                    .px(px(12.))
                                                    .rounded(radii::control())
                                                    .bg(colors::surface())
                                                    .border_1()
                                                    .border_color(colors::border_subtle())
                                                    .flex()
                                                    .items_center()
                                                    .child(div().flex_1().h_full().flex().items_center().child(self.conn_remote_url.clone())),
                                            )
                                            .child(
                                                div()
                                                    .grid()
                                                    .grid_cols(2)
                                                    .gap(px(10.))
                                                    .child(
                                                        div()
                                                            .h(px(40.))
                                                            .px(px(12.))
                                                            .rounded(radii::control())
                                                            .bg(colors::surface())
                                                            .border_1()
                                                            .border_color(colors::border_medium())
                                                            .flex()
                                                            .items_center()
                                                            .child(div().flex_1().h_full().flex().items_center().child(self.conn_user.clone())),
                                                    )
                                                    .child(
                                                        div()
                                                            .h(px(40.))
                                                            .px(px(12.))
                                                            .rounded(radii::control())
                                                            .bg(colors::surface())
                                                            .border_1()
                                                            .border_color(colors::border_medium())
                                                            .flex()
                                                            .items_center()
                                                            .child(div().flex_1().h_full().flex().items_center().child(self.conn_pass.clone())),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .justify_end()
                                                    .child({
                                                        let conn_t = transitions::is_hover_animated("st-connect-btn");
                                                        div()
                                                            .id("st-connect-btn")
                                                            .relative()
                                                            .cursor(CursorStyle::PointingHand)
                                                            .px(px(18.))
                                                            .py(px(8.))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .text_size(px(12.))
                                                            .font_weight(gpui::FontWeight::EXTRA_BOLD)
                                                            .text_color(colors::black())
                                                            .on_hover(|hovered, window, cx| {
                                                                transitions::set_target(
                                                                    "st-connect-btn",
                                                                    if *hovered { 1.0 } else { 0.0 },
                                                                    175,
                                                                    window,
                                                                    cx,
                                                                );
                                                            })
                                                            .on_click(cx.listener(|this, _, _, cx| {
                                                                this.connect_server(cx);
                                                            }))
                                                            .child(hover_pill_layer(
                                                                conn_t,
                                                                1.8 * ui_scale,
                                                                radii::pill(),
                                                                lerp_hsla(
                                                                    colors::white(),
                                                                    gpui::rgb(0xF4F4F5).into(),
                                                                    conn_t,
                                                                ),
                                                                colors::white(),
                                                                colors::white(),
                                                                0.34,
                                                            ))
                                                            .child(if self.is_connecting { "Connecting..." } else { "Connect & Switch" })
                                                    }),
                                            ),
                                    ),
                                SettingsTab::Preferences => body
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(10.))
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .font_weight(gpui::FontWeight::BOLD)
                                                    .text_color(colors::text_muted())
                                                    .child("PREFERRED AUDIO LANGUAGE"),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_wrap()
                                                    .gap(px(8.))
                                                    .children(AUDIO_LANGS.iter().map(|(code, label)| {
                                                        let active = prefs.preferred_audio_language == *code;
                                                        let c_str = (*code).to_string();
                                                        option_pill(
                                                            SharedString::from(format!("st-aud-{}", code)),
                                                            label,
                                                            active,
                                                            ui_scale,
                                                            cx.listener(move |this, _, _, cx| {
                                                                 this.app_state.update(cx, |s, cx| {
                                                                    s.media_prefs.preferred_audio_language = c_str.clone();
                                                                    s.save_media_prefs();
                                                                    cx.notify();
                                                                });
                                                                this.flash_saved(cx);
                                                            }),
                                                        )
                                                    })),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(10.))
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .font_weight(gpui::FontWeight::BOLD)
                                                    .text_color(colors::text_muted())
                                                    .child("DEFAULT SUBTITLE BEHAVIOR"),
                                            )
                                            .child(
                                                div()
                                                    .grid()
                                                    .grid_cols(3)
                                                    .gap(px(10.))
                                                    .child(sub_mode_card("off", "Off", "No subtitles by default", &prefs.default_subtitle_mode, cx))
                                                    .child(sub_mode_card("forced", "Forced Only", "Signs & foreign dialogue", &prefs.default_subtitle_mode, cx))
                                                    .child(sub_mode_card("always", "Always On", "Full subtitles automatically", &prefs.default_subtitle_mode, cx)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(10.))
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .font_weight(gpui::FontWeight::BOLD)
                                                    .text_color(colors::text_muted())
                                                    .child("PREFERRED SUBTITLE LANGUAGE"),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_wrap()
                                                    .gap(px(8.))
                                                    .children(SUB_LANGS.iter().map(|(code, label)| {
                                                        let active = prefs.preferred_subtitle_language == *code;
                                                        let c_str = (*code).to_string();
                                                        option_pill(
                                                            SharedString::from(format!("st-sub-{}", code)),
                                                            label,
                                                            active,
                                                            ui_scale,
                                                            cx.listener(move |this, _, _, cx| {
                                                                this.app_state.update(cx, |s, cx| {
                                                                    s.media_prefs.preferred_subtitle_language = c_str.clone();
                                                                    s.save_media_prefs();
                                                                    cx.notify();
                                                                });
                                                                this.flash_saved(cx);
                                                            }),
                                                        )
                                                    })),
                                            ),
                                    ),
                                SettingsTab::HomeLayout => {
                                    let sec_count = home_prefs.sections.len();
                                    let cur_scale = home_prefs.ui_scale;
                                    let scale_pct = (ui_scale * 100.0).round() as i32;
                                    body
                                        // 1. Display Resolution Scaling
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(metrics.s(10.)))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .child(
                                                            div()
                                                                .text_size(px(metrics.s(12.)))
                                                                .font_weight(gpui::FontWeight::BOLD)
                                                                .text_color(colors::text_muted())
                                                                .child("DISPLAY RESOLUTION SCALING"),
                                                        )
                                                        .child(
                                                            div()
                                                                .font_family(theme::FONT_MONO)
                                                                .text_size(px(metrics.s(11.)))
                                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                                .text_color(colors::emerald_light())
                                                                .child(format!("Active: {}%", scale_pct)),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_wrap()
                                                        .gap(px(metrics.s(8.)))
                                                        .children(UiScaleMode::all().iter().copied().map(|mode| {
                                                            let active = cur_scale == mode;
                                                            let id_s = match mode {
                                                                UiScaleMode::Auto => "st-scale-auto",
                                                                UiScaleMode::Compact => "st-scale-compact",
                                                                UiScaleMode::Standard => "st-scale-std",
                                                                UiScaleMode::Large => "st-scale-large",
                                                                UiScaleMode::ExtraLarge => "st-scale-xl",
                                                            };
                                                            option_pill(
                                                                id_s.into(),
                                                                mode.label(),
                                                                active,
                                                                ui_scale,
                                                                cx.listener(move |this, _, _, cx| {
                                                                    this.app_state.update(cx, |s, cx| {
                                                                        s.set_ui_scale(mode, cx);
                                                                    });
                                                                    this.flash_saved(cx);
                                                                }),
                                                            )
                                                        })),
                                                ),
                                        )
                                        // 2. Per-User Homepage Sections & Drag-and-Drop Reordering
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(metrics.s(10.)))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .flex_col()
                                                                .gap(px(metrics.s(2.)))
                                                                .child(
                                                                    div()
                                                                        .text_size(px(metrics.s(12.)))
                                                                        .font_weight(gpui::FontWeight::BOLD)
                                                                        .text_color(colors::text_muted())
                                                                        .child(format!(
                                                                            "HOMEPAGE LAYOUT — {}",
                                                                            profile_label.to_uppercase()
                                                                        )),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_size(px(metrics.s(11.)))
                                                                        .text_color(colors::text_subtle())
                                                                        .child("Drag cards to reorder or toggle visibility"),
                                                                ),
                                                        )
                                                        .child({
                                                            let rst_t =
                                                                transitions::is_hover_animated("st-home-reset");
                                                            div()
                                                                .id("st-home-reset")
                                                                .relative()
                                                                .cursor(CursorStyle::PointingHand)
                                                                .px(px(metrics.s(11.)))
                                                                .py(px(metrics.s(5.)))
                                                                .flex()
                                                                .items_center()
                                                                .gap(px(metrics.s(5.)))
                                                                .text_size(px(metrics.s(11.)))
                                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                                .text_color(lerp_hsla(
                                                                    colors::text_secondary(),
                                                                    colors::white(),
                                                                    rst_t,
                                                                ))
                                                                .on_hover(|hovered, window, cx| {
                                                                    transitions::set_target(
                                                                        "st-home-reset",
                                                                        if *hovered { 1.0 } else { 0.0 },
                                                                        170,
                                                                        window,
                                                                        cx,
                                                                    );
                                                                })
                                                                .on_click(cx.listener(|this, _, _, cx| {
                                                                    this.app_state.update(cx, |s, cx| {
                                                                        s.reset_home_prefs(cx);
                                                                    });
                                                                    this.flash_saved(cx);
                                                                }))
                                                                .child(hover_pill_layer(
                                                                    rst_t,
                                                                    1.5 * ui_scale,
                                                                    radii::pill(),
                                                                    lerp_hsla(
                                                                        colors::pill_surface(),
                                                                        colors::pill_hover(),
                                                                        rst_t,
                                                                    ),
                                                                    lerp_hsla(
                                                                        colors::border_subtle(),
                                                                        colors::border_strong(),
                                                                        rst_t,
                                                                    ),
                                                                    colors::white(),
                                                                    0.20,
                                                                ))
                                                                .child(icon(
                                                                    IconName::RotateCw,
                                                                    metrics.s(11.),
                                                                    lerp_hsla(
                                                                        colors::text_muted(),
                                                                        colors::white(),
                                                                        rst_t,
                                                                    ),
                                                                ))
                                                                .child("Reset Default")
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(metrics.s(8.)))
                                                        .children(home_prefs.sections.iter().enumerate().map(|(idx, sec)| {
                                                            let kind = sec.kind;
                                                            let enabled = sec.enabled;
                                                            let can_up = idx > 0;
                                                            let can_down = idx + 1 < sec_count;
                                                            let id_key = match kind {
                                                                HomeSectionKind::HeroSpotlight => "hero",
                                                                HomeSectionKind::ContinueWatching => "cw",
                                                                HomeSectionKind::RecentlyAddedMovies => "rec-mov",
                                                                HomeSectionKind::RecentlyAddedShows => "rec-shw",
                                                                HomeSectionKind::RecentlyAddedAll => "rec-all",
                                                                HomeSectionKind::NextUpEpisodes => "nextup",
                                                            };
                                                            let grip_dot = || {
                                                                div()
                                                                    .size(px(metrics.s(3.)))
                                                                    .rounded(radii::pill())
                                                                    .bg(colors::text_subtle())
                                                            };

                                                            div()
                                                                .id(SharedString::from(format!("st-hsec-{}", id_key)))
                                                                .cursor(CursorStyle::OpenHand)
                                                                .px(px(metrics.s(14.)))
                                                                .py(px(metrics.s(11.)))
                                                                .rounded(radii::control())
                                                                .bg(if enabled {
                                                                    gpui::rgba(0xFFFFFF0C).into()
                                                                } else {
                                                                    colors::modal_wizard()
                                                                })
                                                                .border_1()
                                                                .border_color(if enabled {
                                                                    colors::border_medium()
                                                                } else {
                                                                    colors::border_faint()
                                                                })
                                                                .hover(|s| s.border_color(colors::border_strong()))
                                                                .on_drag(
                                                                    DraggedHomeSection { index: idx, kind },
                                                                    move |dragged, _pos, _window, cx| {
                                                                        cx.new(|_| DragHomeSectionGhost {
                                                                            index: dragged.index,
                                                                            kind: dragged.kind,
                                                                            scale: ui_scale,
                                                                        })
                                                                    },
                                                                )
                                                                .drag_over::<DraggedHomeSection>(|style, _, _, _| {
                                                                    style
                                                                        .bg(colors::emerald_tint())
                                                                        .border_color(colors::emerald_light())
                                                                })
                                                                .on_drop::<DraggedHomeSection>(cx.listener(
                                                                    move |this, dragged: &DraggedHomeSection, _, cx| {
                                                                        this.app_state.update(cx, |s, cx| {
                                                                            s.move_home_section_to(dragged.index, idx, cx);
                                                                        });
                                                                        this.flash_saved(cx);
                                                                    },
                                                                ))
                                                                .flex()
                                                                .items_center()
                                                                .justify_between()
                                                                .gap(px(metrics.s(12.)))
                                                                .child(
                                                                    div()
                                                                        .flex_1()
                                                                        .min_w_0()
                                                                        .flex()
                                                                        .items_center()
                                                                        .gap(px(metrics.s(11.)))
                                                                        // 2x3 drag handle grip dots
                                                                        .child(
                                                                            div()
                                                                                .flex_shrink_0()
                                                                                .flex()
                                                                                .flex_col()
                                                                                .gap(px(metrics.s(2.5)))
                                                                                .child(
                                                                                    div()
                                                                                        .flex()
                                                                                        .gap(px(metrics.s(2.5)))
                                                                                        .child(grip_dot())
                                                                                        .child(grip_dot()),
                                                                                )
                                                                                .child(
                                                                                    div()
                                                                                        .flex()
                                                                                        .gap(px(metrics.s(2.5)))
                                                                                        .child(grip_dot())
                                                                                        .child(grip_dot()),
                                                                                )
                                                                                .child(
                                                                                    div()
                                                                                        .flex()
                                                                                        .gap(px(metrics.s(2.5)))
                                                                                        .child(grip_dot())
                                                                                        .child(grip_dot()),
                                                                                ),
                                                                        )
                                                                        .child(
                                                                            div()
                                                                                .flex_shrink_0()
                                                                                .size(px(metrics.s(26.)))
                                                                                .rounded(radii::pill())
                                                                                .bg(gpui::rgba(0xFFFFFF10))
                                                                                .flex()
                                                                                .items_center()
                                                                                .justify_center()
                                                                                .font_family(theme::FONT_MONO)
                                                                                .text_size(px(metrics.s(11.)))
                                                                                .font_weight(gpui::FontWeight::BOLD)
                                                                                .text_color(colors::text_muted())
                                                                                .child(format!("{}", idx + 1)),
                                                                        )
                                                                        .child(
                                                                            div()
                                                                                .flex_1()
                                                                                .min_w_0()
                                                                                .flex()
                                                                                .flex_col()
                                                                                .gap(px(metrics.s(2.)))
                                                                                .child(
                                                                                    div()
                                                                                        .text_size(px(metrics.s(13.)))
                                                                                        .font_weight(gpui::FontWeight::BOLD)
                                                                                        .text_color(if enabled {
                                                                                            colors::white()
                                                                                        } else {
                                                                                            colors::text_muted()
                                                                                        })
                                                                                        .child(kind.label()),
                                                                                )
                                                                                .child(
                                                                                    div()
                                                                                        .text_size(px(metrics.s(11.)))
                                                                                        .text_color(colors::text_subtle())
                                                                                        .child(kind.description()),
                                                                                ),
                                                                        ),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .flex_shrink_0()
                                                                        .flex()
                                                                        .items_center()
                                                                        .gap(px(metrics.s(6.)))
                                                                        .child({
                                                                            let up_key = format!("st-hsec-up-{}", id_key);
                                                                            let up_key_h = up_key.clone();
                                                                            let up_t = if can_up {
                                                                                transitions::is_hover_animated(&up_key)
                                                                            } else {
                                                                                0.0
                                                                            };
                                                                            div()
                                                                                .id(SharedString::from(up_key))
                                                                                .relative()
                                                                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                                                                .size(px(metrics.s(28.)))
                                                                                .flex()
                                                                                .items_center()
                                                                                .justify_center()
                                                                                .font_family(theme::FONT_MONO)
                                                                                .text_size(px(metrics.s(12.)))
                                                                                .text_color(if can_up {
                                                                                    colors::white()
                                                                                } else {
                                                                                    colors::text_subtle()
                                                                                })
                                                                                .when(can_up, |d| {
                                                                                    d.cursor(CursorStyle::PointingHand)
                                                                                        .on_hover(move |hovered, window, cx| {
                                                                                            transitions::set_target(
                                                                                                &up_key_h,
                                                                                                if *hovered { 1.0 } else { 0.0 },
                                                                                                165,
                                                                                                window,
                                                                                                cx,
                                                                                            );
                                                                                        })
                                                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                                                            this.app_state.update(cx, |s, cx| {
                                                                                                s.move_home_section(idx, -1, cx);
                                                                                            });
                                                                                            this.flash_saved(cx);
                                                                                        }))
                                                                                })
                                                                                .child(hover_pill_layer(
                                                                                    up_t,
                                                                                    1.2 * ui_scale,
                                                                                    px(metrics.s(8.)),
                                                                                    lerp_hsla(
                                                                                        colors::pill_surface(),
                                                                                        colors::pill_hover(),
                                                                                        up_t,
                                                                                    ),
                                                                                    lerp_hsla(
                                                                                        colors::border_subtle(),
                                                                                        colors::border_strong(),
                                                                                        up_t,
                                                                                    ),
                                                                                    colors::white(),
                                                                                    0.20,
                                                                                ))
                                                                                .child("↑")
                                                                        })
                                                                        .child({
                                                                            let dn_key = format!("st-hsec-dn-{}", id_key);
                                                                            let dn_key_h = dn_key.clone();
                                                                            let dn_t = if can_down {
                                                                                transitions::is_hover_animated(&dn_key)
                                                                            } else {
                                                                                0.0
                                                                            };
                                                                            div()
                                                                                .id(SharedString::from(dn_key))
                                                                                .relative()
                                                                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                                                                .size(px(metrics.s(28.)))
                                                                                .flex()
                                                                                .items_center()
                                                                                .justify_center()
                                                                                .font_family(theme::FONT_MONO)
                                                                                .text_size(px(metrics.s(12.)))
                                                                                .text_color(if can_down {
                                                                                    colors::white()
                                                                                } else {
                                                                                    colors::text_subtle()
                                                                                })
                                                                                .when(can_down, |d| {
                                                                                    d.cursor(CursorStyle::PointingHand)
                                                                                        .on_hover(move |hovered, window, cx| {
                                                                                            transitions::set_target(
                                                                                                &dn_key_h,
                                                                                                if *hovered { 1.0 } else { 0.0 },
                                                                                                165,
                                                                                                window,
                                                                                                cx,
                                                                                            );
                                                                                        })
                                                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                                                            this.app_state.update(cx, |s, cx| {
                                                                                                s.move_home_section(idx, 1, cx);
                                                                                            });
                                                                                            this.flash_saved(cx);
                                                                                        }))
                                                                                })
                                                                                .child(hover_pill_layer(
                                                                                    dn_t,
                                                                                    1.2 * ui_scale,
                                                                                    px(metrics.s(8.)),
                                                                                    lerp_hsla(
                                                                                        colors::pill_surface(),
                                                                                        colors::pill_hover(),
                                                                                        dn_t,
                                                                                    ),
                                                                                    lerp_hsla(
                                                                                        colors::border_subtle(),
                                                                                        colors::border_strong(),
                                                                                        dn_t,
                                                                                    ),
                                                                                    colors::white(),
                                                                                    0.20,
                                                                                ))
                                                                                .child("↓")
                                                                        })
                                                                        .child({
                                                                            let tog_key = format!("st-hsec-tog-{}", id_key);
                                                                            let tog_key_h = tog_key.clone();
                                                                            let tog_t = transitions::is_hover_animated(&tog_key);
                                                                            div()
                                                                                .id(SharedString::from(tog_key))
                                                                                .relative()
                                                                                .cursor(CursorStyle::PointingHand)
                                                                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                                                                .px(px(metrics.s(12.)))
                                                                                .py(px(metrics.s(5.)))
                                                                                .flex()
                                                                                .items_center()
                                                                                .justify_center()
                                                                                .text_size(px(metrics.s(11.)))
                                                                                .font_weight(gpui::FontWeight::BOLD)
                                                                                .text_color(if enabled {
                                                                                    colors::emerald_light()
                                                                                } else {
                                                                                    lerp_hsla(colors::text_muted(), colors::white(), tog_t)
                                                                                })
                                                                                .on_hover(move |hovered, window, cx| {
                                                                                    transitions::set_target(
                                                                                        &tog_key_h,
                                                                                        if *hovered { 1.0 } else { 0.0 },
                                                                                        165,
                                                                                        window,
                                                                                        cx,
                                                                                    );
                                                                                })
                                                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                                                    this.app_state.update(cx, |s, cx| {
                                                                                        s.set_home_section_enabled(kind, !enabled, cx);
                                                                                    });
                                                                                    this.flash_saved(cx);
                                                                                }))
                                                                                .child(hover_pill_layer(
                                                                                    tog_t,
                                                                                    1.5 * ui_scale,
                                                                                    radii::pill(),
                                                                                    if enabled {
                                                                                        lerp_hsla(
                                                                                            colors::emerald_tint(),
                                                                                            gpui::rgba(0x10B98136).into(),
                                                                                            tog_t,
                                                                                        )
                                                                                    } else {
                                                                                        lerp_hsla(
                                                                                            colors::pill_surface(),
                                                                                            colors::pill_hover(),
                                                                                            tog_t,
                                                                                        )
                                                                                    },
                                                                                    if enabled {
                                                                                        colors::emerald_border()
                                                                                    } else {
                                                                                        lerp_hsla(
                                                                                            colors::border_subtle(),
                                                                                            colors::border_strong(),
                                                                                            tog_t,
                                                                                        )
                                                                                    },
                                                                                    if enabled {
                                                                                        colors::emerald_light()
                                                                                    } else {
                                                                                        colors::white()
                                                                                    },
                                                                                    if enabled { 0.28 } else { 0.18 },
                                                                                ))
                                                                                .child(if enabled { "Visible" } else { "Hidden" })
                                                                        }),
                                                                )
                                                        })),
                                                ),
                                        )
                                }
                                SettingsTab::Engine => {
                                    let mpv_status = self.mpv_status.clone();
                                    let mpv_latest = self.mpv_latest.clone();
                                    let mpv_has_update = mpv_latest
                                        .as_ref()
                                        .map(|r| mpv_runner::mpv_update_available(&mpv_status, r))
                                        .unwrap_or(false);
                                    let mpv_is_installed = mpv_status.path.is_some();
                                    let mpv_checking = self.mpv_checking;
                                    let mpv_installing = self.mpv_installing;
                                    let mpv_msg = self.mpv_msg.clone();
                                    let mpv_managed_dir = mpv_status.managed_dir.clone();

                                    let app_update = self.app_update.clone();
                                    let app_checking = self.app_checking;
                                    let app_installing = self.app_installing;
                                    let app_msg = self.app_msg.clone();
                                    let show_token_input = self.show_token_input;
                                    let has_saved_tok = self.saved_github_token(cx).is_some();
                                    let release_url = app_update
                                        .as_ref()
                                        .map(|u| u.release_url.clone())
                                        .unwrap_or_else(|| GITHUB_RELEASES_URL.to_string());
                                    let can_install_app = app_update
                                        .as_ref()
                                        .map(|u| {
                                            u.update_available
                                                && (u.asset_download_url.is_some()
                                                    || u.asset_api_url.is_some())
                                        })
                                        .unwrap_or(false);
                                    let app_update_tag = app_update
                                        .as_ref()
                                        .and_then(|u| u.latest_tag.clone())
                                        .unwrap_or_default();

                                    let libmpv_status = self.libmpv_status.clone();
                                    let libmpv_latest = self.libmpv_latest.clone();
                                    let libmpv_has_update = libmpv_latest
                                        .as_ref()
                                        .and_then(|r| {
                                            libmpv_status.version.as_deref().map(|v| {
                                                crate::backend::app_updater::is_newer_semver(&r.tag_name, v)
                                            })
                                        })
                                        .unwrap_or(false);
                                    let libmpv_ready = libmpv_status.available;
                                    let libmpv_checking = self.libmpv_checking;
                                    let libmpv_installing = self.libmpv_installing;
                                    let libmpv_msg = self.libmpv_msg.clone();
                                    let system_players = self.system_players.clone();
                                    let is_inbuilt_mode = mpv.playback_mode == PlaybackEngineMode::Inbuilt;

                                    body
                                    // Playback Mode Selector (Inbuilt Inside App vs Installed System Player)
                                    .child(
                                        div()
                                            .p(px(metrics.s(16.)))
                                            .rounded(radii::control())
                                            .bg(colors::modal_wizard())
                                            .border_1()
                                            .border_color(colors::border_subtle())
                                            .flex()
                                            .flex_col()
                                            .gap(px(metrics.s(12.)))
                                            .child(
                                                div()
                                                    .text_size(px(metrics.s(12.)))
                                                    .font_weight(gpui::FontWeight::BOLD)
                                                    .text_color(colors::text_muted())
                                                    .child("PLAYBACK PLAYER MODE"),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_wrap()
                                                    .gap(px(metrics.s(8.)))
                                                    .child(option_pill(
                                                        "st-mode-inbuilt".into(),
                                                        "Inbuilt Player (Inside Window)",
                                                        is_inbuilt_mode,
                                                        ui_scale,
                                                        cx.listener(|this, _, _, cx| {
                                                            this.app_state.update(cx, |s, cx| {
                                                                s.mpv_settings.playback_mode = PlaybackEngineMode::Inbuilt;
                                                                let _ = s.cache.set_mpv_settings(&s.mpv_settings);
                                                                cx.notify();
                                                            });
                                                            this.flash_saved(cx);
                                                        }),
                                                    ))
                                                    .child(option_pill(
                                                        "st-mode-external".into(),
                                                        "System / External Player",
                                                        !is_inbuilt_mode,
                                                        ui_scale,
                                                        cx.listener(|this, _, _, cx| {
                                                            this.system_players = mpv_runner::detect_system_players();
                                                            this.app_state.update(cx, |s, cx| {
                                                                s.mpv_settings.playback_mode = PlaybackEngineMode::External;
                                                                let _ = s.cache.set_mpv_settings(&s.mpv_settings);
                                                                cx.notify();
                                                            });
                                                            this.flash_saved(cx);
                                                        }),
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(metrics.s(11.)))
                                                    .text_color(colors::text_muted())
                                                    .child(if is_inbuilt_mode {
                                                        "Streams video directly inside the CrustyFin window using libmpv with integrated seek, audio, and subtitle controls."
                                                    } else {
                                                        "Launches an external player installed on your machine (MPV, VLC, MPC-HC, PotPlayer, IINA, or a custom binary)."
                                                    }),
                                            )
                                            .when(!is_inbuilt_mode, |card| {
                                                let ext_id = mpv.external_player_id.clone();
                                                let custom_selected = ext_id.eq_ignore_ascii_case("custom");
                                                card.child(
                                                    div()
                                                        .pt(px(metrics.s(4.)))
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(metrics.s(8.)))
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .items_center()
                                                                .justify_between()
                                                                .child(
                                                                    div()
                                                                        .text_size(px(metrics.s(11.)))
                                                                        .font_weight(gpui::FontWeight::BOLD)
                                                                        .text_color(colors::text_muted())
                                                                        .child(format!(
                                                                            "INSTALLED SYSTEM PLAYERS ({} FOUND)",
                                                                            system_players.len()
                                                                        )),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .id("st-sys-rescan")
                                                                        .cursor(CursorStyle::PointingHand)
                                                                        .px(px(metrics.s(9.)))
                                                                        .py(px(metrics.s(3.)))
                                                                        .rounded(radii::pill())
                                                                        .bg(colors::pill_surface())
                                                                        .border_1()
                                                                        .border_color(colors::border_subtle())
                                                                        .text_size(px(metrics.s(10.5)))
                                                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                                                        .text_color(colors::text_secondary())
                                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                                            this.rescan_system_players(cx);
                                                                        }))
                                                                        .child("Rescan"),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .flex_wrap()
                                                                .gap(px(metrics.s(8.)))
                                                                .child(option_pill(
                                                                    "st-ext-auto".into(),
                                                                    "Auto (Prefer MPV)",
                                                                    ext_id.eq_ignore_ascii_case("auto") || ext_id.is_empty(),
                                                                    ui_scale,
                                                                    cx.listener(|this, _, _, cx| {
                                                                        this.app_state.update(cx, |s, cx| {
                                                                            s.mpv_settings.external_player_id = "auto".into();
                                                                            let _ = s.cache.set_mpv_settings(&s.mpv_settings);
                                                                            cx.notify();
                                                                        });
                                                                        this.flash_saved(cx);
                                                                    }),
                                                                ))
                                                                .children(system_players.into_iter().map(|p| {
                                                                    let active = ext_id.eq_ignore_ascii_case(&p.id);
                                                                    let pid = p.id.clone();
                                                                    let label = p.name;
                                                                    option_pill(
                                                                        SharedString::from(format!("st-ext-{}", pid)),
                                                                        label,
                                                                        active,
                                                                        ui_scale,
                                                                        cx.listener(move |this, _, _, cx| {
                                                                            let id_c = pid.clone();
                                                                            this.app_state.update(cx, |s, cx| {
                                                                                s.mpv_settings.external_player_id = id_c;
                                                                                let _ = s.cache.set_mpv_settings(&s.mpv_settings);
                                                                                cx.notify();
                                                                            });
                                                                            this.flash_saved(cx);
                                                                        }),
                                                                    )
                                                                }))
                                                                .child(option_pill(
                                                                    "st-ext-custom".into(),
                                                                    "Custom Executable",
                                                                    custom_selected,
                                                                    ui_scale,
                                                                    cx.listener(|this, _, _, cx| {
                                                                        this.app_state.update(cx, |s, cx| {
                                                                            s.mpv_settings.external_player_id = "custom".into();
                                                                            let _ = s.cache.set_mpv_settings(&s.mpv_settings);
                                                                            cx.notify();
                                                                        });
                                                                        this.flash_saved(cx);
                                                                    }),
                                                                )),
                                                        )
                                                        .when(custom_selected, |col| {
                                                            col.child(
                                                                div()
                                                                    .pt(px(metrics.s(4.)))
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap(px(metrics.s(8.)))
                                                                    .child(
                                                                        div()
                                                                            .flex_1()
                                                                            .h(px(metrics.s(34.)))
                                                                            .px(px(metrics.s(10.)))
                                                                            .rounded(radii::control())
                                                                            .bg(colors::surface())
                                                                            .border_1()
                                                                            .border_color(colors::border_medium())
                                                                            .flex()
                                                                            .items_center()
                                                                            .child(
                                                                                div()
                                                                                    .flex_1()
                                                                                    .h_full()
                                                                                    .flex()
                                                                                    .items_center()
                                                                                    .child(self.custom_player_input.clone()),
                                                                            ),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .id("st-ext-custom-save")
                                                                            .cursor(CursorStyle::PointingHand)
                                                                            .px(px(metrics.s(12.)))
                                                                            .py(px(metrics.s(7.)))
                                                                            .rounded(radii::pill())
                                                                            .bg(colors::white())
                                                                            .text_size(px(metrics.s(11.)))
                                                                            .font_weight(gpui::FontWeight::BOLD)
                                                                            .text_color(colors::black())
                                                                            .on_click(cx.listener(|this, _, _, cx| {
                                                                                this.save_custom_player_path(cx);
                                                                            }))
                                                                            .child("Save Path"),
                                                                    ),
                                                            )
                                                        }),
                                                )
                                            }),
                                    )
                                    // Inbuilt libmpv Engine Installer & Updater (only when Inbuilt mode is active)
                                    .when(is_inbuilt_mode, |body| {
                                        body.child(
                                        div()
                                            .p(px(metrics.s(16.)))
                                            .rounded(radii::control())
                                            .bg(colors::modal_wizard())
                                            .border_1()
                                            .border_color(if libmpv_ready {
                                                colors::border_subtle()
                                            } else {
                                                colors::amber_border()
                                            })
                                            .flex()
                                            .flex_col()
                                            .gap(px(metrics.s(10.)))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_wrap()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap(px(metrics.s(10.)))
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(metrics.s(8.)))
                                                            .child(
                                                                div()
                                                                    .text_size(px(metrics.s(12.)))
                                                                    .font_weight(gpui::FontWeight::BOLD)
                                                                    .text_color(colors::text_muted())
                                                                    .child("INBUILT ENGINE (LIBMPV)"),
                                                            )
                                                            .child(
                                                                div()
                                                                    .px(px(metrics.s(8.)))
                                                                    .py(px(metrics.s(2.)))
                                                                    .rounded(radii::pill())
                                                                    .bg(if libmpv_ready {
                                                                        colors::emerald_tint()
                                                                    } else {
                                                                        colors::amber_tint()
                                                                    })
                                                                    .border_1()
                                                                    .border_color(if libmpv_ready {
                                                                        colors::emerald_border()
                                                                    } else {
                                                                        colors::amber_border()
                                                                    })
                                                                    .text_size(px(metrics.s(10.)))
                                                                    .font_weight(gpui::FontWeight::BOLD)
                                                                    .text_color(if libmpv_ready {
                                                                        colors::emerald_light()
                                                                    } else {
                                                                        colors::amber_light()
                                                                    })
                                                                    .child(if libmpv_ready {
                                                                        libmpv_status.source.label()
                                                                    } else {
                                                                        "Not Installed"
                                                                    }),
                                                            )
                                                            .when_some(libmpv_status.version.clone(), |r, ver| {
                                                                r.child(
                                                                    div()
                                                                        .font_family(theme::FONT_MONO)
                                                                        .text_size(px(metrics.s(11.)))
                                                                        .text_color(colors::white())
                                                                        .child(ver),
                                                                )
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(metrics.s(8.)))
                                                            .child({
                                                                let primary_cta = !libmpv_ready || libmpv_has_update;
                                                                let lib_t = transitions::is_hover_animated("st-libmpv-install");
                                                                let btn_label = if libmpv_installing {
                                                                    "Installing..."
                                                                } else if !libmpv_ready {
                                                                    "Install Inbuilt Engine"
                                                                } else if libmpv_has_update {
                                                                    "Update Inbuilt"
                                                                } else {
                                                                    "Reinstall"
                                                                };
                                                                div()
                                                                    .id("st-libmpv-install")
                                                                    .relative()
                                                                    .cursor(CursorStyle::PointingHand)
                                                                    .px(px(metrics.s(12.)))
                                                                    .py(px(metrics.s(5.)))
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap(px(metrics.s(6.)))
                                                                    .text_size(px(metrics.s(11.)))
                                                                    .font_weight(gpui::FontWeight::BOLD)
                                                                    .text_color(if primary_cta {
                                                                        colors::black()
                                                                    } else {
                                                                        lerp_hsla(
                                                                            colors::text_secondary(),
                                                                            colors::white(),
                                                                            lib_t,
                                                                        )
                                                                    })
                                                                    .on_hover(|hovered, window, cx| {
                                                                        transitions::set_target(
                                                                            "st-libmpv-install",
                                                                            if *hovered { 1.0 } else { 0.0 },
                                                                            170,
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    })
                                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                                        this.install_or_update_libmpv(cx);
                                                                    }))
                                                                    .child(hover_pill_layer(
                                                                        lib_t,
                                                                        1.5 * ui_scale,
                                                                        radii::pill(),
                                                                        if primary_cta {
                                                                            colors::white()
                                                                        } else {
                                                                            lerp_hsla(colors::pill_surface(), colors::pill_hover(), lib_t)
                                                                        },
                                                                        if primary_cta {
                                                                            colors::white()
                                                                        } else {
                                                                            lerp_hsla(colors::border_subtle(), colors::border_strong(), lib_t)
                                                                        },
                                                                        colors::white(),
                                                                        if primary_cta { 0.30 } else { 0.20 },
                                                                    ))
                                                                    .child(icon(
                                                                        IconName::CloudDownload,
                                                                        metrics.s(12.),
                                                                        if primary_cta {
                                                                            colors::black()
                                                                        } else {
                                                                            colors::text_muted()
                                                                        },
                                                                    ))
                                                                    .child(btn_label)
                                                            })
                                                            .child({
                                                                let chk_t = transitions::is_hover_animated("st-libmpv-check");
                                                                div()
                                                                    .id("st-libmpv-check")
                                                                    .relative()
                                                                    .cursor(CursorStyle::PointingHand)
                                                                    .px(px(metrics.s(10.)))
                                                                    .py(px(metrics.s(5.)))
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap(px(metrics.s(5.)))
                                                                    .text_size(px(metrics.s(11.)))
                                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                                    .text_color(lerp_hsla(colors::text_secondary(), colors::white(), chk_t))
                                                                    .on_hover(|hovered, window, cx| {
                                                                        transitions::set_target(
                                                                            "st-libmpv-check",
                                                                            if *hovered { 1.0 } else { 0.0 },
                                                                            170,
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    })
                                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                                        this.check_libmpv_update(cx);
                                                                    }))
                                                                    .child(hover_pill_layer(
                                                                        chk_t,
                                                                        1.5 * ui_scale,
                                                                        radii::pill(),
                                                                        lerp_hsla(colors::pill_surface(), colors::pill_hover(), chk_t),
                                                                        lerp_hsla(colors::border_subtle(), colors::border_strong(), chk_t),
                                                                        colors::white(),
                                                                        0.20,
                                                                    ))
                                                                    .child(icon(IconName::RefreshCw, metrics.s(11.), colors::text_muted()))
                                                                    .child(if libmpv_checking { "Checking..." } else { "Check" })
                                                            }),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .font_family(theme::FONT_MONO)
                                                    .text_size(px(metrics.s(11.)))
                                                    .text_color(colors::text_muted())
                                                    .truncate()
                                                    .child(match &libmpv_status.path {
                                                        Some(p) => format!("Library: {}", p),
                                                        None => format!(
                                                            "Not installed — installs to {}",
                                                            libmpv_status.managed_dir.display()
                                                        ),
                                                    }),
                                            )
                                            .when_some(libmpv_msg.or_else(|| {
                                                libmpv_latest.as_ref().map(|rel| {
                                                    let sz = rel
                                                        .size_bytes
                                                        .map(|b| format!(" ({:.1} MB)", b as f64 / 1_048_576.0))
                                                        .unwrap_or_default();
                                                    (
                                                        format!("Official build: {} — {}{}", rel.tag_name, rel.asset_name, sz),
                                                        false,
                                                    )
                                                })
                                            }), |c, (msg, is_err)| {
                                                c.child(
                                                    div()
                                                        .text_size(px(metrics.s(11.)))
                                                        .text_color(if is_err { colors::red_light() } else { colors::emerald_light() })
                                                        .child(msg),
                                                )
                                            }),
                                        )
                                    })
                                    // Managed MPV Engine Installer & Updater (only when External mode is active)
                                    .when(!is_inbuilt_mode, |body| {
                                        body.child(
                                        div()
                                            .p(px(metrics.s(16.)))
                                            .rounded(radii::control())
                                            .bg(colors::modal_wizard())
                                            .border_1()
                                            .border_color(if mpv_is_installed {
                                                colors::border_subtle()
                                            } else {
                                                colors::amber_border()
                                            })
                                            .flex()
                                            .flex_col()
                                            .gap(px(metrics.s(10.)))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_wrap()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap(px(metrics.s(10.)))
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(metrics.s(8.)))
                                                            .child(
                                                                div()
                                                                    .text_size(px(metrics.s(12.)))
                                                                    .font_weight(gpui::FontWeight::BOLD)
                                                                    .text_color(colors::text_muted())
                                                                    .child("MPV CLI PLAYER (EXTERNAL)"),
                                                            )
                                                            .child(
                                                                div()
                                                                    .px(px(metrics.s(8.)))
                                                                    .py(px(metrics.s(2.)))
                                                                    .rounded(radii::pill())
                                                                    .bg(match mpv_status.source {
                                                                        MpvInstallSource::Managed
                                                                        | MpvInstallSource::Bundled => {
                                                                            colors::emerald_tint()
                                                                        }
                                                                        MpvInstallSource::System => {
                                                                            colors::pill_surface()
                                                                        }
                                                                        MpvInstallSource::NotFound => {
                                                                            colors::amber_tint()
                                                                        }
                                                                    })
                                                                    .border_1()
                                                                    .border_color(match mpv_status.source {
                                                                        MpvInstallSource::Managed
                                                                        | MpvInstallSource::Bundled => {
                                                                            colors::emerald_border()
                                                                        }
                                                                        MpvInstallSource::System => {
                                                                            colors::border_subtle()
                                                                        }
                                                                        MpvInstallSource::NotFound => {
                                                                            colors::amber_border()
                                                                        }
                                                                    })
                                                                    .text_size(px(metrics.s(10.)))
                                                                    .font_weight(gpui::FontWeight::BOLD)
                                                                    .text_color(match mpv_status.source {
                                                                        MpvInstallSource::Managed
                                                                        | MpvInstallSource::Bundled => {
                                                                            colors::emerald_light()
                                                                        }
                                                                        MpvInstallSource::System => {
                                                                            colors::text_secondary()
                                                                        }
                                                                        MpvInstallSource::NotFound => {
                                                                            colors::amber_light()
                                                                        }
                                                                    })
                                                                    .child(mpv_status.source.label()),
                                                            )
                                                            .when_some(mpv_status.version.clone(), |r, ver| {
                                                                r.child(
                                                                    div()
                                                                        .font_family(theme::FONT_MONO)
                                                                        .text_size(px(metrics.s(11.)))
                                                                        .text_color(colors::white())
                                                                        .child(ver),
                                                                )
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(metrics.s(8.)))
                                                            .child({
                                                                let primary_cta = !mpv_is_installed || mpv_has_update;
                                                                let inst_t = transitions::is_hover_animated("st-mpv-install");
                                                                let btn_label = if mpv_installing {
                                                                    "Installing..."
                                                                } else if !mpv_is_installed {
                                                                    "Install MPV"
                                                                } else if mpv_has_update {
                                                                    "Update MPV"
                                                                } else {
                                                                    "Reinstall Managed"
                                                                };
                                                                div()
                                                                    .id("st-mpv-install")
                                                                    .relative()
                                                                    .cursor(CursorStyle::PointingHand)
                                                                    .px(px(metrics.s(12.)))
                                                                    .py(px(metrics.s(5.)))
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap(px(metrics.s(6.)))
                                                                    .text_size(px(metrics.s(11.)))
                                                                    .font_weight(gpui::FontWeight::BOLD)
                                                                    .text_color(if primary_cta {
                                                                        colors::black()
                                                                    } else {
                                                                        lerp_hsla(
                                                                            colors::text_secondary(),
                                                                            colors::white(),
                                                                            inst_t,
                                                                        )
                                                                    })
                                                                    .on_hover(|hovered, window, cx| {
                                                                        transitions::set_target(
                                                                            "st-mpv-install",
                                                                            if *hovered { 1.0 } else { 0.0 },
                                                                            170,
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    })
                                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                                        this.install_or_update_mpv(cx);
                                                                    }))
                                                                    .child(hover_pill_layer(
                                                                        inst_t,
                                                                        1.5 * ui_scale,
                                                                        radii::pill(),
                                                                        if primary_cta {
                                                                            lerp_hsla(
                                                                                colors::white(),
                                                                                gpui::rgb(0xF4F4F5).into(),
                                                                                inst_t,
                                                                            )
                                                                        } else {
                                                                            lerp_hsla(
                                                                                colors::pill_surface(),
                                                                                colors::pill_hover(),
                                                                                inst_t,
                                                                            )
                                                                        },
                                                                        if primary_cta {
                                                                            colors::white()
                                                                        } else {
                                                                            lerp_hsla(
                                                                                colors::border_subtle(),
                                                                                colors::border_strong(),
                                                                                inst_t,
                                                                            )
                                                                        },
                                                                        colors::white(),
                                                                        if primary_cta { 0.30 } else { 0.20 },
                                                                    ))
                                                                    .child(icon(
                                                                        IconName::CloudDownload,
                                                                        metrics.s(12.),
                                                                        if primary_cta {
                                                                            colors::black()
                                                                        } else {
                                                                            lerp_hsla(
                                                                                colors::text_muted(),
                                                                                colors::white(),
                                                                                inst_t,
                                                                            )
                                                                        },
                                                                    ))
                                                                    .child(btn_label)
                                                            })
                                                            .child({
                                                                let chk_t = transitions::is_hover_animated("st-mpv-check");
                                                                div()
                                                                    .id("st-mpv-check")
                                                                    .relative()
                                                                    .cursor(CursorStyle::PointingHand)
                                                                    .px(px(metrics.s(10.)))
                                                                    .py(px(metrics.s(5.)))
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap(px(metrics.s(5.)))
                                                                    .text_size(px(metrics.s(11.)))
                                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                                    .text_color(lerp_hsla(
                                                                        colors::text_secondary(),
                                                                        colors::white(),
                                                                        chk_t,
                                                                    ))
                                                                    .on_hover(|hovered, window, cx| {
                                                                        transitions::set_target(
                                                                            "st-mpv-check",
                                                                            if *hovered { 1.0 } else { 0.0 },
                                                                            170,
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    })
                                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                                        this.check_mpv_update(cx);
                                                                    }))
                                                                    .child(hover_pill_layer(
                                                                        chk_t,
                                                                        1.5 * ui_scale,
                                                                        radii::pill(),
                                                                        lerp_hsla(
                                                                            colors::pill_surface(),
                                                                            colors::pill_hover(),
                                                                            chk_t,
                                                                        ),
                                                                        lerp_hsla(
                                                                            colors::border_subtle(),
                                                                            colors::border_strong(),
                                                                            chk_t,
                                                                        ),
                                                                        colors::white(),
                                                                        0.20,
                                                                    ))
                                                                    .child(icon(
                                                                        IconName::RefreshCw,
                                                                        metrics.s(11.),
                                                                        lerp_hsla(
                                                                            colors::text_muted(),
                                                                            colors::white(),
                                                                            chk_t,
                                                                        ),
                                                                    ))
                                                                    .child(if mpv_checking { "Checking..." } else { "Check" })
                                                            })
                                                            .child({
                                                                let fld_t = transitions::is_hover_animated("st-mpv-folder");
                                                                let dir_open = mpv_managed_dir.clone();
                                                                div()
                                                                    .id("st-mpv-folder")
                                                                    .relative()
                                                                    .cursor(CursorStyle::PointingHand)
                                                                    .size(px(metrics.s(26.)))
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .on_hover(|hovered, window, cx| {
                                                                        transitions::set_target(
                                                                            "st-mpv-folder",
                                                                            if *hovered { 1.0 } else { 0.0 },
                                                                            165,
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    })
                                                                    .on_click(move |_, _, _| {
                                                                        let _ = app_updater::open_directory(&dir_open);
                                                                    })
                                                                    .child(hover_pill_layer(
                                                                        fld_t,
                                                                        1.3 * ui_scale,
                                                                        radii::pill(),
                                                                        lerp_hsla(
                                                                            colors::pill_surface(),
                                                                            colors::pill_hover(),
                                                                            fld_t,
                                                                        ),
                                                                        lerp_hsla(
                                                                            colors::border_subtle(),
                                                                            colors::border_strong(),
                                                                            fld_t,
                                                                        ),
                                                                        colors::white(),
                                                                        0.18,
                                                                    ))
                                                                    .child(icon(
                                                                        IconName::FolderTree,
                                                                        metrics.s(12.),
                                                                        lerp_hsla(
                                                                            colors::text_muted(),
                                                                            colors::white(),
                                                                            fld_t,
                                                                        ),
                                                                    ))
                                                            }),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .font_family(theme::FONT_MONO)
                                                    .text_size(px(metrics.s(11.)))
                                                    .text_color(colors::text_muted())
                                                    .truncate()
                                                    .child(match &mpv_status.path {
                                                        Some(p) => format!("Binary: {}", p),
                                                        None => format!(
                                                            "Not installed — will install to {}",
                                                            mpv_status.managed_dir.display()
                                                        ),
                                                    }),
                                            )
                                            .when_some(mpv_msg.or_else(|| {
                                                mpv_latest.as_ref().map(|rel| {
                                                    let sz = rel
                                                        .size_bytes
                                                        .map(|b| format!(" ({:.1} MB)", b as f64 / 1_048_576.0))
                                                        .unwrap_or_default();
                                                    (
                                                        format!(
                                                            "Latest official build: {} — {}{}",
                                                            rel.tag_name, rel.asset_name, sz
                                                        ),
                                                        false,
                                                    )
                                                })
                                            }), |c, (msg, is_err)| {
                                                c.child(
                                                    div()
                                                        .text_size(px(metrics.s(11.)))
                                                        .text_color(if is_err {
                                                            colors::red_light()
                                                        } else if mpv_has_update {
                                                            colors::amber_light()
                                                        } else {
                                                            colors::emerald_light()
                                                        })
                                                        .child(msg),
                                                )
                                            }),
                                        )
                                    })
                                    // CrustyFin App Updater calling back to GitHub
                                    .child(
                                        div()
                                            .p(px(metrics.s(16.)))
                                            .rounded(radii::control())
                                            .bg(colors::modal_wizard())
                                            .border_1()
                                            .border_color(if can_install_app {
                                                colors::emerald_border()
                                            } else {
                                                colors::border_subtle()
                                            })
                                            .flex()
                                            .flex_col()
                                            .gap(px(metrics.s(10.)))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_wrap()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap(px(metrics.s(10.)))
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(metrics.s(8.)))
                                                            .child(
                                                                div()
                                                                    .text_size(px(metrics.s(12.)))
                                                                    .font_weight(gpui::FontWeight::BOLD)
                                                                    .text_color(colors::text_muted())
                                                                    .child("CRUSTYFIN APP UPDATES"),
                                                            )
                                                            .child(
                                                                div()
                                                                    .px(px(metrics.s(8.)))
                                                                    .py(px(metrics.s(2.)))
                                                                    .rounded(radii::pill())
                                                                    .bg(colors::pill_surface())
                                                                    .border_1()
                                                                    .border_color(colors::border_subtle())
                                                                    .font_family(theme::FONT_MONO)
                                                                    .text_size(px(metrics.s(10.)))
                                                                    .font_weight(gpui::FontWeight::BOLD)
                                                                    .text_color(colors::white())
                                                                    .child(concat!("v", env!("CARGO_PKG_VERSION"))),
                                                            )
                                                            .when_some(app_update.as_ref().and_then(|u| u.auth_source), |r, src| {
                                                                r.child(
                                                                    div()
                                                                        .font_family(theme::FONT_MONO)
                                                                        .text_size(px(metrics.s(10.)))
                                                                        .text_color(colors::text_muted())
                                                                        .child(src),
                                                                )
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_wrap()
                                                            .items_center()
                                                            .gap(px(metrics.s(8.)))
                                                            .when(can_install_app, |r| {
                                                                let inst_t = transitions::is_hover_animated("st-app-install");
                                                                let tag = app_update_tag.clone();
                                                                r.child(
                                                                    div()
                                                                        .id("st-app-install")
                                                                        .relative()
                                                                        .cursor(CursorStyle::PointingHand)
                                                                        .px(px(metrics.s(12.)))
                                                                        .py(px(metrics.s(5.)))
                                                                        .flex()
                                                                        .items_center()
                                                                        .gap(px(metrics.s(6.)))
                                                                        .text_size(px(metrics.s(11.)))
                                                                        .font_weight(gpui::FontWeight::BOLD)
                                                                        .text_color(colors::black())
                                                                        .on_hover(|hovered, window, cx| {
                                                                            transitions::set_target(
                                                                                "st-app-install",
                                                                                if *hovered { 1.0 } else { 0.0 },
                                                                                170,
                                                                                window,
                                                                                cx,
                                                                            );
                                                                        })
                                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                                            this.install_app_update(cx);
                                                                        }))
                                                                        .child(hover_pill_layer(
                                                                            inst_t,
                                                                            1.5 * ui_scale,
                                                                            radii::pill(),
                                                                            lerp_hsla(
                                                                                colors::white(),
                                                                                gpui::rgb(0xF4F4F5).into(),
                                                                                inst_t,
                                                                            ),
                                                                            colors::white(),
                                                                            colors::white(),
                                                                            0.30,
                                                                        ))
                                                                        .child(icon(IconName::CloudDownload, metrics.s(12.), colors::black()))
                                                                        .child(if app_installing {
                                                                            "Updating...".to_string()
                                                                        } else {
                                                                            format!("Update to {}", tag)
                                                                        }),
                                                                )
                                                            })
                                                            .child({
                                                                let chk_t = transitions::is_hover_animated("st-app-check");
                                                                div()
                                                                    .id("st-app-check")
                                                                    .relative()
                                                                    .cursor(CursorStyle::PointingHand)
                                                                    .px(px(metrics.s(10.)))
                                                                    .py(px(metrics.s(5.)))
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap(px(metrics.s(5.)))
                                                                    .text_size(px(metrics.s(11.)))
                                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                                    .text_color(lerp_hsla(
                                                                        colors::text_secondary(),
                                                                        colors::white(),
                                                                        chk_t,
                                                                    ))
                                                                    .on_hover(|hovered, window, cx| {
                                                                        transitions::set_target(
                                                                            "st-app-check",
                                                                            if *hovered { 1.0 } else { 0.0 },
                                                                            170,
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    })
                                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                                        this.check_app_update(cx);
                                                                    }))
                                                                    .child(hover_pill_layer(
                                                                        chk_t,
                                                                        1.5 * ui_scale,
                                                                        radii::pill(),
                                                                        lerp_hsla(
                                                                            colors::pill_surface(),
                                                                            colors::pill_hover(),
                                                                            chk_t,
                                                                        ),
                                                                        lerp_hsla(
                                                                            colors::border_subtle(),
                                                                            colors::border_strong(),
                                                                            chk_t,
                                                                        ),
                                                                        colors::white(),
                                                                        0.20,
                                                                    ))
                                                                    .child(icon(
                                                                        IconName::RefreshCw,
                                                                        metrics.s(11.),
                                                                        lerp_hsla(
                                                                            colors::text_muted(),
                                                                            colors::white(),
                                                                            chk_t,
                                                                        ),
                                                                    ))
                                                                    .child(if app_checking {
                                                                        "Checking..."
                                                                    } else {
                                                                        "Check GitHub"
                                                                    })
                                                            })
                                                            .child({
                                                                let lnk_t = transitions::is_hover_animated("st-app-gh-link");
                                                                let url_open = release_url.clone();
                                                                div()
                                                                    .id("st-app-gh-link")
                                                                    .relative()
                                                                    .cursor(CursorStyle::PointingHand)
                                                                    .px(px(metrics.s(10.)))
                                                                    .py(px(metrics.s(5.)))
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap(px(metrics.s(5.)))
                                                                    .text_size(px(metrics.s(11.)))
                                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                                    .text_color(colors::white())
                                                                    .on_hover(|hovered, window, cx| {
                                                                        transitions::set_target(
                                                                            "st-app-gh-link",
                                                                            if *hovered { 1.0 } else { 0.0 },
                                                                            170,
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    })
                                                                    .on_click(move |_, _, _| {
                                                                        let _ = app_updater::open_external_url(&url_open);
                                                                    })
                                                                    .child(hover_pill_layer(
                                                                        lnk_t,
                                                                        1.5 * ui_scale,
                                                                        radii::pill(),
                                                                        lerp_hsla(
                                                                            colors::pill_surface(),
                                                                            colors::pill_hover(),
                                                                            lnk_t,
                                                                        ),
                                                                        lerp_hsla(
                                                                            colors::border_subtle(),
                                                                            colors::border_strong(),
                                                                            lnk_t,
                                                                        ),
                                                                        colors::white(),
                                                                        0.20,
                                                                    ))
                                                                    .child("GitHub Releases ↗")
                                                            })
                                                            .child({
                                                                let tok_t = transitions::is_hover_animated("st-app-tok-toggle");
                                                                div()
                                                                    .id("st-app-tok-toggle")
                                                                    .relative()
                                                                    .cursor(CursorStyle::PointingHand)
                                                                    .px(px(metrics.s(10.)))
                                                                    .py(px(metrics.s(5.)))
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap(px(metrics.s(5.)))
                                                                    .text_size(px(metrics.s(11.)))
                                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                                    .text_color(if has_saved_tok {
                                                                        colors::emerald_light()
                                                                    } else {
                                                                        lerp_hsla(
                                                                            colors::text_secondary(),
                                                                            colors::white(),
                                                                            tok_t,
                                                                        )
                                                                    })
                                                                    .on_hover(|hovered, window, cx| {
                                                                        transitions::set_target(
                                                                            "st-app-tok-toggle",
                                                                            if *hovered { 1.0 } else { 0.0 },
                                                                            165,
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    })
                                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                                        this.show_token_input = !this.show_token_input;
                                                                        cx.notify();
                                                                    }))
                                                                    .child(hover_pill_layer(
                                                                        tok_t,
                                                                        1.5 * ui_scale,
                                                                        radii::pill(),
                                                                        if has_saved_tok {
                                                                            colors::emerald_tint()
                                                                        } else {
                                                                            lerp_hsla(
                                                                                colors::pill_surface(),
                                                                                colors::pill_hover(),
                                                                                tok_t,
                                                                            )
                                                                        },
                                                                        if has_saved_tok {
                                                                            colors::emerald_border()
                                                                        } else {
                                                                            lerp_hsla(
                                                                                colors::border_subtle(),
                                                                                colors::border_strong(),
                                                                                tok_t,
                                                                            )
                                                                        },
                                                                        if has_saved_tok {
                                                                            colors::emerald_light()
                                                                        } else {
                                                                            colors::white()
                                                                        },
                                                                        0.18,
                                                                    ))
                                                                    .child(icon(
                                                                        IconName::KeyRound,
                                                                        metrics.s(11.),
                                                                        if has_saved_tok {
                                                                            colors::emerald_light()
                                                                        } else {
                                                                            colors::text_muted()
                                                                        },
                                                                    ))
                                                                    .child(if has_saved_tok { "Token" } else { "Auth" })
                                                            }),
                                                    ),
                                            )
                                            .child({
                                                let (status_txt, status_col) = if let Some((msg, is_err)) = app_msg {
                                                    (
                                                        msg,
                                                        if is_err {
                                                            colors::red_light()
                                                        } else {
                                                            colors::emerald_light()
                                                        },
                                                    )
                                                } else if app_checking {
                                                    (
                                                        "Checking GitHub Releases (github.com/denindavis01/CrustyFin)...".into(),
                                                        colors::text_muted(),
                                                    )
                                                } else if let Some(u) = &app_update {
                                                    if u.auth_required {
                                                        (
                                                            "Private GitHub repo — use the Releases link above, `gh auth login`, or save a read-only GitHub token for 1-click updates.".into(),
                                                            colors::amber_light(),
                                                        )
                                                    } else if let Some(tag) = &u.latest_tag {
                                                        let date_s = u
                                                            .published_at
                                                            .as_deref()
                                                            .map(|d| format!(" • {}", d))
                                                            .unwrap_or_default();
                                                        let asset_s = match (&u.asset_name, u.asset_size_bytes) {
                                                            (Some(n), Some(b)) => format!(" • {} ({:.1} MB)", n, b as f64 / 1_048_576.0),
                                                            (Some(n), None) => format!(" • {}", n),
                                                            _ => String::new(),
                                                        };
                                                        if u.update_available {
                                                            (
                                                                format!(
                                                                    "New release {} available (current v{}){}{}",
                                                                    tag, u.current_version, date_s, asset_s
                                                                ),
                                                                colors::emerald_light(),
                                                            )
                                                        } else {
                                                            (
                                                                format!(
                                                                    "Up to date — GitHub latest is {}{}",
                                                                    tag, date_s
                                                                ),
                                                                colors::emerald_light(),
                                                            )
                                                        }
                                                    } else {
                                                        (
                                                            "No GitHub releases found yet.".into(),
                                                            colors::text_muted(),
                                                        )
                                                    }
                                                } else {
                                                    (
                                                        format!("Checks {} on GitHub for new releases.", GITHUB_RELEASES_URL),
                                                        colors::text_muted(),
                                                    )
                                                };
                                                div()
                                                    .text_size(px(metrics.s(11.)))
                                                    .text_color(status_col)
                                                    .child(status_txt)
                                            })
                                            .when(show_token_input, |card| {
                                                card.child(
                                                    div()
                                                        .pt(px(metrics.s(4.)))
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(metrics.s(8.)))
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .h(px(metrics.s(34.)))
                                                                .px(px(metrics.s(10.)))
                                                                .rounded(radii::control())
                                                                .bg(colors::surface())
                                                                .border_1()
                                                                .border_color(colors::border_medium())
                                                                .flex()
                                                                .items_center()
                                                                .child(div().flex_1().h_full().flex().items_center().child(self.gh_token_input.clone())),
                                                        )
                                                        .child({
                                                            let sv_t = transitions::is_hover_animated("st-app-tok-save");
                                                            div()
                                                                .id("st-app-tok-save")
                                                                .relative()
                                                                .cursor(CursorStyle::PointingHand)
                                                                .px(px(metrics.s(12.)))
                                                                .py(px(metrics.s(6.)))
                                                                .flex()
                                                                .items_center()
                                                                .text_size(px(metrics.s(11.)))
                                                                .font_weight(gpui::FontWeight::BOLD)
                                                                .text_color(colors::black())
                                                                .on_hover(|hovered, window, cx| {
                                                                    transitions::set_target(
                                                                        "st-app-tok-save",
                                                                        if *hovered { 1.0 } else { 0.0 },
                                                                        165,
                                                                        window,
                                                                        cx,
                                                                    );
                                                                })
                                                                .on_click(cx.listener(|this, _, _, cx| {
                                                                    this.save_github_token(cx);
                                                                }))
                                                                .child(hover_pill_layer(
                                                                    sv_t,
                                                                    1.3 * ui_scale,
                                                                    radii::pill(),
                                                                    colors::white(),
                                                                    colors::white(),
                                                                    colors::white(),
                                                                    0.24,
                                                                ))
                                                                .child("Save Token")
                                                        })
                                                        .when(has_saved_tok, |row| {
                                                            let clr_t = transitions::is_hover_animated("st-app-tok-clear");
                                                            row.child(
                                                                div()
                                                                    .id("st-app-tok-clear")
                                                                    .relative()
                                                                    .cursor(CursorStyle::PointingHand)
                                                                    .px(px(metrics.s(10.)))
                                                                    .py(px(metrics.s(6.)))
                                                                    .flex()
                                                                    .items_center()
                                                                    .text_size(px(metrics.s(11.)))
                                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                                    .text_color(colors::red_light())
                                                                    .on_hover(|hovered, window, cx| {
                                                                        transitions::set_target(
                                                                            "st-app-tok-clear",
                                                                            if *hovered { 1.0 } else { 0.0 },
                                                                            165,
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    })
                                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                                        this.clear_github_token(cx);
                                                                    }))
                                                                    .child(hover_pill_layer(
                                                                        clr_t,
                                                                        1.3 * ui_scale,
                                                                        radii::pill(),
                                                                        colors::pill_surface(),
                                                                        colors::border_subtle(),
                                                                        colors::red_light(),
                                                                        0.18,
                                                                    ))
                                                                    .child("Clear"),
                                                            )
                                                        }),
                                                )
                                            }),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(10.))
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .font_weight(gpui::FontWeight::BOLD)
                                                    .text_color(colors::text_muted())
                                                    .child("HARDWARE VIDEO DECODING (--hwdec)"),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_wrap()
                                                    .gap(px(8.))
                                                    .children({
                                                        #[cfg(target_os = "macos")]
                                                        let hw_opts = [
                                                            ("videotoolbox", "VideoToolbox (macOS)"),
                                                            ("auto-safe", "Auto Safe"),
                                                        ];
                                                        #[cfg(target_os = "windows")]
                                                        let hw_opts = [
                                                            ("nvdec", "NVDEC (NVIDIA CUDA)"),
                                                            ("d3d11va", "D3D11VA (DirectX 11)"),
                                                            ("vulkan", "Vulkan"),
                                                            ("auto-safe", "Auto Safe"),
                                                        ];
                                                        #[cfg(not(any(
                                                            target_os = "windows",
                                                            target_os = "macos"
                                                        )))]
                                                        let hw_opts = [
                                                            ("vaapi", "VAAPI"),
                                                            ("vulkan", "Vulkan"),
                                                            ("auto-safe", "Auto Safe"),
                                                        ];
                                                        hw_opts
                                                            .into_iter()
                                                            .map(|(val, label)| {
                                                                let active = mpv.hwdec == val;
                                                                let v = val.to_string();
                                                                option_pill(
                                                                    SharedString::from(format!("st-hw-{}", val)),
                                                                    label,
                                                                    active,
                                                                    ui_scale,
                                                                    cx.listener(move |this, _, _, cx| {
                                                                        this.app_state.update(cx, |s, cx| {
                                                                            s.mpv_settings.hwdec = v.clone();
                                                                            let _ = s.cache.set_mpv_settings(&s.mpv_settings);
                                                                            cx.notify();
                                                                        });
                                                                        this.flash_saved(cx);
                                                                    }),
                                                                )
                                                            })
                                                    }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(10.))
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .font_weight(gpui::FontWeight::BOLD)
                                                    .text_color(colors::text_muted())
                                                    .child("DEMUXER RAM CACHE BUFFER"),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .gap(px(8.))
                                                    .children(
                                                        [("512", "512 MB"), ("1024", "1024 MB"), ("2048", "2048 MB (Max)")]
                                                            .into_iter()
                                                            .map(|(val, label)| {
                                                                let active = mpv.cache_size == val;
                                                                let v = val.to_string();
                                                                option_pill(
                                                                    SharedString::from(format!("st-cache-{}", val)),
                                                                    label,
                                                                    active,
                                                                    ui_scale,
                                                                    cx.listener(move |this, _, _, cx| {
                                                                        this.app_state.update(cx, |s, cx| {
                                                                            s.mpv_settings.cache_size = v.clone();
                                                                            let _ = s.cache.set_mpv_settings(&s.mpv_settings);
                                                                            cx.notify();
                                                                        });
                                                                        this.flash_saved(cx);
                                                                    }),
                                                                )
                                                            }),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id("st-passthrough-toggle")
                                            .cursor(CursorStyle::PointingHand)
                                            .p(px(16.))
                                            .rounded(radii::control())
                                            .bg(colors::modal_wizard())
                                            .border_1()
                                            .border_color(if mpv.audio_passthrough {
                                                colors::emerald_border()
                                            } else {
                                                colors::border_subtle()
                                            })
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.app_state.update(cx, |s, cx| {
                                                    s.mpv_settings.audio_passthrough = !s.mpv_settings.audio_passthrough;
                                                    let _ = s.cache.set_mpv_settings(&s.mpv_settings);
                                                    cx.notify();
                                                });
                                                this.flash_saved(cx);
                                            }))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(3.))
                                                    .child(
                                                        div()
                                                            .text_size(px(13.))
                                                            .font_weight(gpui::FontWeight::BOLD)
                                                            .text_color(colors::white())
                                                            .child("HDMI / Optical Bitstream Passthrough"),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(12.))
                                                            .text_color(colors::text_muted())
                                                            .child("Pass TrueHD, Atmos, DTS-HD MA, EAC3 & AC3 directly to AVR"),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .px(px(12.))
                                                    .py(px(5.))
                                                    .rounded(radii::pill())
                                                    .bg(if mpv.audio_passthrough {
                                                        colors::emerald_tint()
                                                    } else {
                                                        colors::pill_surface()
                                                    })
                                                    .text_size(px(11.))
                                                    .font_weight(gpui::FontWeight::BOLD)
                                                    .text_color(if mpv.audio_passthrough {
                                                        colors::emerald_light()
                                                    } else {
                                                        colors::text_muted()
                                                    })
                                                    .child(if mpv.audio_passthrough { "ENABLED" } else { "DISABLED" }),
                                            ),
                                    )
                                }
                            }),
                    )
                    .with_animation(
                        "settings-panel-fade",
                        Animation::new(Duration::from_millis(160)).with_easing(gpui::ease_out_quint()),
                        |el, delta| el.opacity(0.15 + delta * 0.85),
                    ),
            )
    }
}

#[derive(Clone, Debug)]
struct DraggedHomeSection {
    index: usize,
    kind: HomeSectionKind,
}

struct DragHomeSectionGhost {
    index: usize,
    kind: HomeSectionKind,
    scale: f32,
}

impl gpui::Render for DragHomeSectionGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(14. * self.scale))
            .py(px(10. * self.scale))
            .rounded(radii::control())
            .bg(gpui::rgb(0x1E2028))
            .border_2()
            .border_color(colors::emerald_light())
            .shadow_2xl()
            .flex()
            .items_center()
            .gap(px(10. * self.scale))
            .child(
                div()
                    .font_family(theme::FONT_MONO)
                    .text_size(px(11. * self.scale))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(colors::emerald_light())
                    .child(format!("#{}", self.index + 1)),
            )
            .child(
                div()
                    .text_size(px(13. * self.scale))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(colors::white())
                    .child(self.kind.label()),
            )
    }
}

fn settings_tab_btn(
    id: &'static str,
    label: &'static str,
    ic: IconName,
    active: bool,
    ui_scale: f32,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let tab_t = transitions::is_hover_animated(id);
    div()
        .id(id)
        .relative()
        .cursor(CursorStyle::PointingHand)
        .px(px((14. * ui_scale).round()))
        .py(px((7. * ui_scale).round()))
        .flex()
        .items_center()
        .gap(px((7. * ui_scale).round()))
        .text_size(px(12. * ui_scale))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(if active {
            colors::black()
        } else {
            lerp_hsla(colors::text_secondary(), colors::white(), tab_t)
        })
        .on_hover(move |hovered, window, cx| {
            transitions::set_target(id, if *hovered { 1.0 } else { 0.0 }, 170, window, cx);
        })
        .on_click(on_click)
        .child(hover_pill_layer(
            tab_t,
            1.5 * ui_scale,
            radii::pill(),
            if active {
                colors::white()
            } else {
                lerp_hsla(colors::pill_surface(), colors::pill_hover(), tab_t)
            },
            if active {
                colors::white()
            } else {
                lerp_hsla(colors::border_subtle(), colors::border_medium(), tab_t)
            },
            colors::white(),
            if active { 0.28 } else { 0.20 },
        ))
        .child(icon(
            ic,
            13. * ui_scale,
            if active {
                colors::black()
            } else {
                lerp_hsla(colors::text_muted(), colors::white(), tab_t)
            },
        ))
        .child(label)
}

fn option_pill(
    id: SharedString,
    label: impl AsRef<str>,
    active: bool,
    ui_scale: f32,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let key_h = id.clone();
    let opt_t = transitions::is_hover_animated(id.as_ref());
    div()
        .id(id)
        .relative()
        .cursor(CursorStyle::PointingHand)
        .px(px((13. * ui_scale).round()))
        .py(px((7. * ui_scale).round()))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12. * ui_scale))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(if active {
            colors::black()
        } else {
            lerp_hsla(colors::text_secondary(), colors::white(), opt_t)
        })
        .on_hover(move |hovered, window, cx| {
            transitions::set_target(
                key_h.as_ref(),
                if *hovered { 1.0 } else { 0.0 },
                165,
                window,
                cx,
            );
        })
        .on_click(on_click)
        .child(hover_pill_layer(
            opt_t,
            1.5 * ui_scale,
            radii::pill(),
            if active {
                colors::white()
            } else {
                lerp_hsla(colors::modal_wizard(), colors::pill_hover(), opt_t)
            },
            if active {
                colors::white()
            } else {
                lerp_hsla(colors::border_subtle(), colors::border_strong(), opt_t)
            },
            colors::white(),
            if active { 0.26 } else { 0.20 },
        ))
        .child(label.as_ref().to_string())
}

fn sub_mode_card(
    mode: &'static str,
    title: &'static str,
    desc: &'static str,
    cur_mode: &str,
    cx: &mut Context<SettingsModal>,
) -> impl IntoElement {
    let active = cur_mode == mode;
    let m = mode.to_string();
    let card_id = format!("st-smode-{}", mode);
    let card_id_h = card_id.clone();
    let card_t = transitions::is_hover_animated(&card_id);
    div()
        .id(SharedString::from(card_id))
        .relative()
        .cursor(CursorStyle::PointingHand)
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .on_hover(move |hovered, window, cx| {
            transitions::set_target(
                &card_id_h,
                if *hovered { 1.0 } else { 0.0 },
                175,
                window,
                cx,
            );
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.app_state.update(cx, |s, cx| {
                s.media_prefs.default_subtitle_mode = m.clone();
                s.save_media_prefs();
                cx.notify();
            });
            this.flash_saved(cx);
        }))
        .child(hover_pill_layer(
            card_t,
            2.0,
            radii::control(),
            if active {
                gpui::rgba(0xFFFFFF18).into()
            } else {
                lerp_hsla(colors::modal_wizard(), colors::pill_surface(), card_t)
            },
            if active {
                colors::white()
            } else {
                lerp_hsla(colors::border_subtle(), colors::border_medium(), card_t)
            },
            colors::white(),
            if active { 0.24 } else { 0.18 },
        ))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(colors::white())
                .child(title),
        )
        .child(
            div()
                .text_size(px(11.))
                .text_color(colors::text_muted())
                .child(desc),
        )
}

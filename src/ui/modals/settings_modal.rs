use gpui::{AppContext, Context, CursorStyle, Entity, IntoElement, SharedString, Window, div, prelude::*, px};
use std::time::Duration;

use crate::backend::{models::JellyfinSession, normalizer::normalize_server_url};
use crate::ui::app_state::{ActiveModal, CrustyFinState, SettingsTab};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{self, colors, radii};
use crate::ui::widgets::text_input::TextInput;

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

pub struct SettingsModal {
    app_state: Entity<CrustyFinState>,
    tab: SettingsTab,
    saved_flash: bool,
    conn_url: Entity<TextInput>,
    conn_user: Entity<TextInput>,
    conn_pass: Entity<TextInput>,
    is_connecting: bool,
    connect_error: Option<String>,
}

impl SettingsModal {
    pub fn new(app_state: Entity<CrustyFinState>, tab: SettingsTab, cx: &mut Context<Self>) -> Self {
        let conn_url = cx.new(|cx| TextInput::new(cx).with_placeholder("http://192.168.1.100:8096").monospace(true));
        let conn_user = cx.new(|cx| TextInput::new(cx).with_placeholder("Username"));
        let conn_pass = cx.new(|cx| TextInput::new(cx).with_placeholder("Password").password(true));

        Self {
            app_state,
            tab,
            saved_flash: false,
            conn_url,
            conn_user,
            conn_pass,
            is_connecting: false,
            connect_error: None,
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
        let raw_url = self.conn_url.read(cx).text().trim().to_string();
        let user = self.conn_user.read(cx).text().trim().to_string();
        let pass = self.conn_pass.read(cx).text().to_string();
        if raw_url.is_empty() || user.is_empty() {
            self.connect_error = Some("Server URL and username are required".into());
            cx.notify();
            return;
        }
        let url = normalize_server_url(&raw_url);
        let jf = self.app_state.read(cx).jellyfin.clone();
        self.is_connecting = true;
        self.connect_error = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = crate::tokio_rt::run_tokio(async move {
                let info = jf.test_connection(&url).await?;
                let auth = jf.authenticate(&url, &user, &pass).await?;
                anyhow::Ok(JellyfinSession {
                    server_url: url,
                    user_id: auth.user.id,
                    username: auth.user.name,
                    token: auth.access_token,
                    server_name: Some(info.server_name),
                    server_id: auth.server_id.or(Some(info.id)),
                    primary_image_tag: auth.user.primary_image_tag,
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
                        this.connect_error = Some(e.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for SettingsModal {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let st = self.app_state.read(cx);
        let active_session = st.active_session.clone();
        let saved_servers = st.saved_servers.clone();
        let prefs = st.media_prefs.clone();
        let mpv = st.mpv_settings.clone();
        let url_val = self.conn_url.read(cx).text().trim().to_string();
        let is_plain_http = url_val.starts_with("http://");

        div()
            .id("settings-backdrop")
            .absolute()
            .inset_0()
            .bg(colors::overlay_backdrop())
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.))
            .on_click(cx.listener(|this, _, _, cx| {
                this.app_state.update(cx, |s, cx| {
                    s.active_modal = None;
                    cx.notify();
                });
            }))
            .child(
                div()
                    .id("settings-panel")
                    .w(px(680.))
                    .max_w_full()
                    .max_h(px(760.))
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
                            .px(px(24.))
                            .py(px(18.))
                            .border_b_1()
                            .border_color(colors::border_faint())
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.))
                                    .child(icon(IconName::Settings, 17., colors::text_secondary()))
                                    .child(
                                        div()
                                            .font_family(theme::FONT_MONO)
                                            .text_size(px(13.))
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(colors::white())
                                            .child("SETTINGS & PREFERENCES"),
                                    )
                                    .when(self.saved_flash, |r| {
                                        r.child(
                                            div()
                                                .px(px(9.))
                                                .py(px(2.))
                                                .rounded(radii::pill())
                                                .bg(colors::emerald_tint())
                                                .border_1()
                                                .border_color(colors::emerald_border())
                                                .text_size(px(11.))
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(colors::emerald_light())
                                                .child("Saved"),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .id("settings-close")
                                    .cursor(CursorStyle::PointingHand)
                                    .size(px(32.))
                                    .rounded(radii::pill())
                                    .bg(colors::pill_surface())
                                    .hover(|s| s.bg(colors::pill_hover()))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.app_state.update(cx, |s, cx| {
                                            s.active_modal = None;
                                            cx.notify();
                                        });
                                    }))
                                    .child(icon(IconName::X, 15., colors::text_secondary())),
                            ),
                    )
                    // Tabs bar
                    .child(
                        div()
                            .px(px(24.))
                            .py(px(12.))
                            .border_b_1()
                            .border_color(colors::border_faint())
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(settings_tab_btn("st-t-srv", "Servers & Profiles", IconName::Server, self.tab == SettingsTab::Servers, cx.listener(|this, _, _, cx| {
                                this.tab = SettingsTab::Servers;
                                cx.notify();
                            })))
                            .child(settings_tab_btn("st-t-pref", "Audio & Subtitles", IconName::Languages, self.tab == SettingsTab::Preferences, cx.listener(|this, _, _, cx| {
                                this.tab = SettingsTab::Preferences;
                                cx.notify();
                            })))
                            .child(settings_tab_btn("st-t-eng", "MPV Engine & Hardware", IconName::Cpu, self.tab == SettingsTab::Engine, cx.listener(|this, _, _, cx| {
                                this.tab = SettingsTab::Engine;
                                cx.notify();
                            }))),
                    )
                    // Scrollable Body
                    .child(
                        div()
                            .id("settings-scroll-body")
                            .flex_1()
                            .overflow_y_scroll()
                            .p(px(24.))
                            .flex()
                            .flex_col()
                            .gap(px(20.))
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
                                                .child(
                                                    div()
                                                        .id("st-switch-prof")
                                                        .cursor(CursorStyle::PointingHand)
                                                        .px(px(14.))
                                                        .py(px(7.))
                                                        .rounded(radii::pill())
                                                        .bg(colors::white())
                                                        .text_size(px(12.))
                                                        .font_weight(gpui::FontWeight::BOLD)
                                                        .text_color(colors::black())
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.app_state.update(cx, |s, cx| {
                                                                s.active_modal = Some(ActiveModal::ProfileSwitcher {
                                                                    initial_tab_servers: false,
                                                                });
                                                                cx.notify();
                                                            });
                                                        }))
                                                        .child("Switch Profile"),
                                                ),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(8.))
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .font_weight(gpui::FontWeight::BOLD)
                                                    .text_color(colors::text_muted())
                                                    .child("SAVED SERVERS"),
                                            )
                                            .children(saved_servers.iter().map(|s| {
                                                let is_active_srv = active_session
                                                    .as_ref()
                                                    .map(|sess| {
                                                        sess.server_url.trim_end_matches('/')
                                                            == s.url.trim_end_matches('/')
                                                    })
                                                    .unwrap_or(false);
                                                div()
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
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(2.))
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
                                                                    }),
                                                            )
                                                            .child(
                                                                div()
                                                                    .font_family(theme::FONT_MONO)
                                                                    .text_size(px(11.))
                                                                    .text_color(colors::text_muted())
                                                                    .child(s.url.clone()),
                                                            ),
                                                    )
                                                    .when_some(s.ping_ms, |r, ms| {
                                                        r.child(
                                                            div()
                                                                .font_family(theme::FONT_MONO)
                                                                .text_size(px(11.))
                                                                .text_color(colors::emerald_light())
                                                                .child(format!("{}ms", ms)),
                                                        )
                                                    })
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
                                            .gap(px(12.))
                                            .child(
                                                div()
                                                    .text_size(px(13.))
                                                    .font_weight(gpui::FontWeight::BOLD)
                                                    .text_color(colors::white())
                                                    .child("Quick Connect"),
                                            )
                                            .when_some(self.connect_error.as_ref(), |c, err| {
                                                c.child(div().text_size(px(12.)).text_color(colors::red_light()).child(err.clone()))
                                            })
                                            .when(is_plain_http, |c| {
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
                                                        .child("Unencrypted HTTP — recommended for trusted LAN servers only."),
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
                                                    .child(div().flex_1().h(px(22.)).child(self.conn_url.clone())),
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
                                                            .child(div().flex_1().h(px(22.)).child(self.conn_user.clone())),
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
                                                            .child(div().flex_1().h(px(22.)).child(self.conn_pass.clone())),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .justify_end()
                                                    .child(
                                                        div()
                                                            .id("st-connect-btn")
                                                            .cursor(CursorStyle::PointingHand)
                                                            .px(px(18.))
                                                            .py(px(8.))
                                                            .rounded(radii::pill())
                                                            .bg(colors::white())
                                                            .text_size(px(12.))
                                                            .font_weight(gpui::FontWeight::EXTRA_BOLD)
                                                            .text_color(colors::black())
                                                            .on_click(cx.listener(|this, _, _, cx| {
                                                                this.connect_server(cx);
                                                            }))
                                                            .child(if self.is_connecting { "Connecting..." } else { "Connect & Switch" }),
                                                    ),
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
                                                            cx.listener(move |this, _, _, cx| {
                                                                this.app_state.update(cx, |s, cx| {
                                                                    s.media_prefs.preferred_audio_language = c_str.clone();
                                                                    let _ = s.cache.set_media_prefs(&s.media_prefs);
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
                                                            cx.listener(move |this, _, _, cx| {
                                                                this.app_state.update(cx, |s, cx| {
                                                                    s.media_prefs.preferred_subtitle_language = c_str.clone();
                                                                    let _ = s.cache.set_media_prefs(&s.media_prefs);
                                                                    cx.notify();
                                                                });
                                                                this.flash_saved(cx);
                                                            }),
                                                        )
                                                    })),
                                            ),
                                    ),
                                SettingsTab::Engine => body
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
                                                    .children(
                                                        [
                                                            ("nvdec", "NVDEC (NVIDIA CUDA)"),
                                                            ("d3d11va", "D3D11VA (DirectX 11)"),
                                                            ("vulkan", "Vulkan"),
                                                            ("auto-safe", "Auto Safe"),
                                                        ]
                                                        .into_iter()
                                                        .map(|(val, label)| {
                                                            let active = mpv.hwdec == val;
                                                            let v = val.to_string();
                                                            option_pill(
                                                                SharedString::from(format!("st-hw-{}", val)),
                                                                label,
                                                                active,
                                                                cx.listener(move |this, _, _, cx| {
                                                                    this.app_state.update(cx, |s, cx| {
                                                                        s.mpv_settings.hwdec = v.clone();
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
                                    ),
                            }),
                    ),
            )
    }
}

fn settings_tab_btn(
    id: &'static str,
    label: &'static str,
    ic: IconName,
    active: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .px(px(14.))
        .py(px(7.))
        .rounded(radii::pill())
        .bg(if active { colors::white() } else { colors::pill_surface() })
        .border_1()
        .border_color(if active { colors::white() } else { colors::border_subtle() })
        .flex()
        .items_center()
        .gap(px(7.))
        .text_size(px(12.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(if active { colors::black() } else { colors::text_secondary() })
        .on_click(on_click)
        .child(icon(ic, 13., if active { colors::black() } else { colors::text_muted() }))
        .child(label)
}

fn option_pill(
    id: SharedString,
    label: &'static str,
    active: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .px(px(13.))
        .py(px(7.))
        .rounded(radii::pill())
        .bg(if active { colors::white() } else { colors::modal_wizard() })
        .border_1()
        .border_color(if active { colors::white() } else { colors::border_subtle() })
        .hover(|s| if active { s } else { s.border_color(colors::border_medium()) })
        .text_size(px(12.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(if active { colors::black() } else { colors::text_secondary() })
        .on_click(on_click)
        .child(label)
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
    div()
        .id(SharedString::from(format!("st-smode-{}", mode)))
        .cursor(CursorStyle::PointingHand)
        .p(px(12.))
        .rounded(radii::control())
        .bg(if active { gpui::rgba(0xFFFFFF18).into() } else { colors::modal_wizard() })
        .border_1()
        .border_color(if active { colors::white() } else { colors::border_subtle() })
        .flex()
        .flex_col()
        .gap(px(4.))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.app_state.update(cx, |s, cx| {
                s.media_prefs.default_subtitle_mode = m.clone();
                let _ = s.cache.set_media_prefs(&s.media_prefs);
                cx.notify();
            });
            this.flash_saved(cx);
        }))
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

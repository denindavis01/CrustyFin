use gpui::{
    AppContext, Context, CursorStyle, Entity, IntoElement, ObjectFit, SharedString, SharedUri,
    Subscription, Window, div, img, prelude::*, px,
};
use std::collections::HashMap;

use crate::backend::{
    models::{JellyfinPublicUser, JellyfinServer, JellyfinSession},
    normalizer::{build_user_avatar_url, normalize_server_url},
};
use crate::ui::app_state::{ActiveModal, CrustyFinState, SettingsTab};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{self, colors, radii};
use crate::ui::widgets::text_input::{TextInput, TextInputEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileViewMode {
    Profiles,
    Password,
    ManualLogin,
    Servers,
    AddServer,
    EditServer,
}

#[derive(Debug, Clone)]
enum ServerPingState {
    Checking,
    Online { ms: u64, version: String },
    Offline,
}

pub struct ProfileSwitcherModal {
    app_state: Entity<CrustyFinState>,
    mode: ProfileViewMode,
    target_server: Option<JellyfinServer>,
    public_users: Vec<JellyfinPublicUser>,
    loading_users: bool,
    selected_user: Option<JellyfinPublicUser>,
    is_logging_in: bool,
    error_msg: Option<String>,
    ping_states: HashMap<String, ServerPingState>,
    delete_confirm_server_id: Option<String>,

    pass_input: Entity<TextInput>,
    manual_user_input: Entity<TextInput>,
    manual_pass_input: Entity<TextInput>,
    srv_name_input: Entity<TextInput>,
    srv_url_input: Entity<TextInput>,
    _subs: Vec<Subscription>,
}

impl ProfileSwitcherModal {
    pub fn new(
        app_state: Entity<CrustyFinState>,
        initial_tab_servers: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let pass_input = cx.new(|cx| {
            TextInput::new(cx)
                .with_placeholder("Password")
                .password(true)
                .centered(true)
                .text_size(px(14.))
        });
        let manual_user_input = cx.new(|cx| {
            TextInput::new(cx)
                .with_placeholder("Username")
                .text_size(px(13.))
        });
        let manual_pass_input = cx.new(|cx| {
            TextInput::new(cx)
                .with_placeholder("Password")
                .password(true)
                .text_size(px(13.))
        });
        let srv_name_input = cx.new(|cx| {
            TextInput::new(cx)
                .with_placeholder("My Jellyfin Server")
                .text_size(px(13.))
        });
        let srv_url_input = cx.new(|cx| {
            TextInput::new(cx)
                .with_placeholder("http://192.168.1.100:8096")
                .monospace(true)
                .text_size(px(13.))
        });

        let sub1 = cx.subscribe(&pass_input, |this, _, ev: &TextInputEvent, cx| {
            if matches!(ev, TextInputEvent::Submit(_)) {
                this.submit_password_login(cx);
            }
        });
        let sub2 = cx.subscribe(&manual_pass_input, |this, _, ev: &TextInputEvent, cx| {
            if matches!(ev, TextInputEvent::Submit(_)) {
                this.submit_manual_login(cx);
            }
        });

        let state = app_state.read(cx);
        let target_server = state
            .active_session
            .as_ref()
            .and_then(|sess| {
                let norm = normalize_server_url(&sess.server_url);
                state
                    .saved_servers
                    .iter()
                    .find(|s| normalize_server_url(&s.url).eq_ignore_ascii_case(&norm))
                    .cloned()
                    .or_else(|| {
                        Some(JellyfinServer {
                            id: sess.server_id.clone().unwrap_or_else(|| norm.clone()),
                            name: sess
                                .server_name
                                .clone()
                                .unwrap_or_else(|| "Jellyfin".into()),
                            url: norm,
                            last_connected: None,
                            last_user_id: Some(sess.user_id.clone()),
                            last_username: Some(sess.username.clone()),
                            ping_ms: state.server_ping_ms,
                            version: state.server_version.clone(),
                        })
                    })
            })
            .or_else(|| state.saved_servers.first().cloned());

        let mode = if initial_tab_servers || target_server.is_none() {
            ProfileViewMode::Servers
        } else {
            ProfileViewMode::Profiles
        };

        let mut modal = Self {
            app_state,
            mode,
            target_server,
            public_users: Vec::new(),
            loading_users: false,
            selected_user: None,
            is_logging_in: false,
            error_msg: None,
            ping_states: HashMap::new(),
            delete_confirm_server_id: None,
            pass_input,
            manual_user_input,
            manual_pass_input,
            srv_name_input,
            srv_url_input,
            _subs: vec![sub1, sub2],
        };
        modal.ping_all_servers(cx);
        modal.fetch_public_users_for_target(cx);
        modal
    }

    fn ping_all_servers(&mut self, cx: &mut Context<Self>) {
        let servers = self.app_state.read(cx).saved_servers.clone();
        let jf = self.app_state.read(cx).jellyfin.clone();
        let cache = self.app_state.read(cx).cache.clone();

        for srv in servers {
            let sid = srv.id.clone();
            self.ping_states.insert(sid.clone(), ServerPingState::Checking);
            let jf_c = jf.clone();
            let cache_c = cache.clone();
            cx.spawn(async move |this, cx| {
                let u = srv.url.clone();
                let res = crate::tokio_rt::run_tokio(async move { jf_c.ping_server(&u).await }).await;
                let _ = this.update(cx, |this, cx| {
                    match res {
                        Ok((info, ms)) => {
                            let mut updated = srv.clone();
                            updated.ping_ms = Some(ms);
                            updated.version = Some(info.version.clone());
                            let _ = cache_c.save_server(&updated);
                            this.ping_states.insert(
                                sid,
                                ServerPingState::Online {
                                    ms,
                                    version: info.version,
                                },
                            );
                        }
                        Err(_) => {
                            this.ping_states.insert(sid, ServerPingState::Offline);
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    fn fetch_public_users_for_target(&mut self, cx: &mut Context<Self>) {
        let Some(srv) = self.target_server.clone() else {
            return;
        };
        let jf = self.app_state.read(cx).jellyfin.clone();
        self.loading_users = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let u = srv.url.clone();
            let users = crate::tokio_rt::run_tokio(async move {
                jf.get_public_users(&u).await.unwrap_or_default()
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.loading_users = false;
                this.public_users = users;
                cx.notify();
            });
        })
        .detach();
    }

    fn select_target_server(&mut self, srv: JellyfinServer, open_profiles: bool, cx: &mut Context<Self>) {
        self.target_server = Some(srv);
        self.error_msg = None;
        if open_profiles {
            self.mode = ProfileViewMode::Profiles;
        }
        self.fetch_public_users_for_target(cx);
        cx.notify();
    }

    fn login_with_credentials(&mut self, username: String, password: String, cx: &mut Context<Self>) {
        let Some(srv) = self.target_server.clone() else {
            return;
        };
        let jf = self.app_state.read(cx).jellyfin.clone();
        self.is_logging_in = true;
        self.error_msg = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let url = srv.url.clone();
            let uname = username.clone();
            let pass = password.clone();
            let res = crate::tokio_rt::run_tokio(async move {
                jf.authenticate(&url, &uname, &pass).await
            })
            .await;

            let _ = this.update(cx, |this, cx| {
                this.is_logging_in = false;
                match res {
                    Ok(auth) => {
                        let sess = JellyfinSession {
                            server_url: srv.url.clone(),
                            user_id: auth.user.id,
                            username: auth.user.name,
                            token: auth.access_token,
                            server_name: Some(srv.name.clone()),
                            server_id: auth.server_id.or_else(|| Some(srv.id.clone())),
                            primary_image_tag: auth.user.primary_image_tag,
                        };
                        this.app_state.update(cx, |s, cx| s.activate_session(sess, cx));
                    }
                    Err(e) => {
                        this.error_msg = Some(e.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn submit_password_login(&mut self, cx: &mut Context<Self>) {
        if let Some(u) = self.selected_user.clone() {
            let pw = self.pass_input.read(cx).text().to_string();
            self.login_with_credentials(u.name, pw, cx);
        }
    }

    fn submit_manual_login(&mut self, cx: &mut Context<Self>) {
        let user = self.manual_user_input.read(cx).text().trim().to_string();
        let pass = self.manual_pass_input.read(cx).text().to_string();
        if user.is_empty() {
            self.error_msg = Some("Enter username".into());
            cx.notify();
            return;
        }
        self.login_with_credentials(user, pass, cx);
    }

    fn save_new_or_edited_server(&mut self, is_edit: bool, cx: &mut Context<Self>) {
        let raw_url = self.srv_url_input.read(cx).text().trim().to_string();
        let name = self.srv_name_input.read(cx).text().trim().to_string();
        if raw_url.is_empty() {
            self.error_msg = Some("Server URL is required".into());
            cx.notify();
            return;
        }
        let clean = normalize_server_url(&raw_url);
        let jf = self.app_state.read(cx).jellyfin.clone();
        let cache = self.app_state.read(cx).cache.clone();
        let existing_id = if is_edit {
            self.target_server.as_ref().map(|s| s.id.clone())
        } else {
            None
        };

        self.is_logging_in = true;
        self.error_msg = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let u_ping = clean.clone();
            let res = crate::tokio_rt::run_tokio(async move { jf.ping_server(&u_ping).await }).await;

            let _ = this.update(cx, |this, cx| {
                this.is_logging_in = false;
                match res {
                    Ok((info, ms)) => {
                        let srv = JellyfinServer {
                            id: existing_id.unwrap_or_else(|| info.id.clone()),
                            name: if name.is_empty() { info.server_name } else { name },
                            url: clean,
                            last_connected: Some(chrono::Utc::now().to_rfc3339()),
                            last_user_id: None,
                            last_username: None,
                            ping_ms: Some(ms),
                            version: Some(info.version),
                        };
                        let _ = cache.save_server(&srv);
                        this.app_state.update(cx, |s, _| s.persist_from_cache());
                        this.target_server = Some(srv);
                        this.mode = ProfileViewMode::Servers;
                        this.ping_all_servers(cx);
                    }
                    Err(e) => {
                        this.error_msg = Some(format!("Failed to reach server: {}", e));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for ProfileSwitcherModal {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.app_state.read(cx);
        let active_session = state.active_session.clone();
        let saved_servers = state.saved_servers.clone();
        let saved_profiles = state.saved_profiles.clone();
        let has_session = active_session.is_some();

        let is_servers_view = matches!(
            self.mode,
            ProfileViewMode::Servers | ProfileViewMode::AddServer | ProfileViewMode::EditServer
        );

        let title = match self.mode {
            ProfileViewMode::Servers => "Saved Jellyfin Servers",
            ProfileViewMode::AddServer => "Add Jellyfin Server",
            ProfileViewMode::EditServer => "Edit Server",
            _ => "Switch Profile",
        };
        let subtitle = match self.mode {
            ProfileViewMode::Servers => {
                "Manage connections, ping latency, and profiles across servers"
            }
            ProfileViewMode::AddServer => "Connect a new local or remote Jellyfin instance",
            ProfileViewMode::EditServer => "Update server address, alias, or remove server",
            _ => "Select a saved profile or sign in to continue watching",
        };

        div()
            .id("profile-modal-backdrop")
            .absolute()
            .inset_0()
            .bg(colors::overlay_backdrop())
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.))
            .on_click(cx.listener(|this, _, _, cx| {
                if this.app_state.read(cx).active_session.is_some() {
                    this.app_state.update(cx, |s, cx| {
                        s.active_modal = None;
                        cx.notify();
                    });
                }
            }))
            .child(
                div()
                    .id("profile-modal-card")
                    .w(px(768.))
                    .max_w_full()
                    .rounded(radii::wizard())
                    .bg(colors::modal_wizard())
                    .border_1()
                    .border_color(colors::border_subtle())
                    .shadow_2xl()
                    .overflow_hidden()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .flex()
                    .flex_col()
                    // UNIFIED HEADER (matches screenshots 1 & 3)
                    .child(
                        div()
                            .px(px(28.))
                            .py(px(22.))
                            .border_b_1()
                            .border_color(colors::border_faint())
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(16.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(14.))
                                    .child(
                                        div()
                                            .size(px(40.))
                                            .rounded(radii::control())
                                            .bg(colors::emerald_tint())
                                            .border_1()
                                            .border_color(colors::emerald_border())
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(icon(IconName::Server, 18., colors::emerald_light())),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.))
                                            .child(
                                                div()
                                                    .text_size(px(19.))
                                                    .font_weight(gpui::FontWeight::BLACK)
                                                    .text_color(colors::white())
                                                    .child(title),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .text_color(colors::text_muted())
                                                    .child(subtitle),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.))
                                    .when(self.mode == ProfileViewMode::Servers, |r| {
                                        r.child(
                                            div()
                                                .id("pm-add-server-btn")
                                                .cursor(CursorStyle::PointingHand)
                                                .h(px(36.))
                                                .px(px(16.))
                                                .rounded(radii::pill())
                                                .bg(colors::white())
                                                .hover(|s| s.bg(gpui::rgba(0xFFFFFFE5)))
                                                .flex()
                                                .items_center()
                                                .gap(px(6.))
                                                .text_size(px(12.))
                                                .font_weight(gpui::FontWeight::EXTRA_BOLD)
                                                .text_color(colors::black())
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.srv_name_input.update(cx, |i, cx| i.clear(cx));
                                                    this.srv_url_input.update(cx, |i, cx| {
                                                        i.clear(cx);
                                                        i.focus(window);
                                                    });
                                                    this.error_msg = None;
                                                    this.mode = ProfileViewMode::AddServer;
                                                    cx.notify();
                                                }))
                                                .child(icon(IconName::Plus, 14., colors::black()))
                                                .child("ADD SERVER"),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id("pm-toggle-view-btn")
                                            .cursor(CursorStyle::PointingHand)
                                            .h(px(36.))
                                            .px(px(16.))
                                            .rounded(radii::pill())
                                            .bg(gpui::rgba(0xFFFFFF10))
                                            .border_1()
                                            .border_color(colors::border_medium())
                                            .hover(|s| s.bg(gpui::rgba(0xFFFFFF1A)))
                                            .flex()
                                            .items_center()
                                            .text_size(px(12.))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(colors::white())
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.error_msg = None;
                                                this.mode = if is_servers_view {
                                                    ProfileViewMode::Profiles
                                                } else {
                                                    ProfileViewMode::Servers
                                                };
                                                cx.notify();
                                            }))
                                            .child(if is_servers_view {
                                                "View Profiles"
                                            } else {
                                                "Manage Servers"
                                            }),
                                    )
                                    .when(has_session, |r| {
                                        r.child(
                                            div()
                                                .id("pm-close-btn")
                                                .cursor(CursorStyle::PointingHand)
                                                .size(px(36.))
                                                .rounded(radii::pill())
                                                .bg(colors::pill_surface())
                                                .border_1()
                                                .border_color(colors::border_subtle())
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
                                        )
                                    }),
                            ),
                    )
                    // BODY
                    .child(match self.mode {
                        ProfileViewMode::Servers => self
                            .render_servers_list(
                                &saved_servers,
                                &saved_profiles,
                                active_session.as_ref(),
                                cx,
                            )
                            .into_any_element(),
                        ProfileViewMode::AddServer => {
                            self.render_server_form(false, cx).into_any_element()
                        }
                        ProfileViewMode::EditServer => {
                            self.render_server_form(true, cx).into_any_element()
                        }
                        ProfileViewMode::Password => self.render_password_view(cx).into_any_element(),
                        ProfileViewMode::ManualLogin => {
                            self.render_manual_login_view(cx).into_any_element()
                        }
                        ProfileViewMode::Profiles => self
                            .render_profiles_view(
                                &saved_servers,
                                &saved_profiles,
                                active_session.as_ref(),
                                cx,
                            )
                            .into_any_element(),
                    })
                    // FOOTER (matches screenshots 1 & 3)
                    .child(
                        div()
                            .px(px(28.))
                            .py(px(18.))
                            .border_t_1()
                            .border_color(colors::border_faint())
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .id("pm-footer-settings")
                                    .cursor(CursorStyle::PointingHand)
                                    .h(px(38.))
                                    .px(px(16.))
                                    .rounded(radii::pill())
                                    .bg(colors::pill_surface())
                                    .border_1()
                                    .border_color(colors::border_subtle())
                                    .hover(|s| s.bg(colors::pill_hover()).border_color(colors::border_medium()))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .text_size(px(12.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(colors::text_secondary())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.app_state.update(cx, |s, cx| {
                                            s.active_modal =
                                                Some(ActiveModal::Settings(SettingsTab::Preferences));
                                            cx.notify();
                                        });
                                    }))
                                    .child(icon(IconName::Settings, 14., colors::text_muted()))
                                    .child("Settings & Preferences"),
                            )
                            .when(has_session, |r| {
                                r.child(
                                    div()
                                        .id("pm-footer-signout")
                                        .cursor(CursorStyle::PointingHand)
                                        .h(px(38.))
                                        .px(px(16.))
                                        .rounded(radii::pill())
                                        .bg(colors::red_tint())
                                        .border_1()
                                        .border_color(colors::red_border())
                                        .hover(|s| s.bg(gpui::rgba(0xEF444430)))
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .text_size(px(12.))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(colors::red_light())
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.app_state.update(cx, |s, cx| s.sign_out(cx));
                                        }))
                                        .child(icon(IconName::LogOut, 14., colors::red_light()))
                                        .child("Sign Out Current Profile"),
                                )
                            }),
                    ),
            )
    }
}

impl ProfileSwitcherModal {
    fn render_servers_list(
        &self,
        servers: &[JellyfinServer],
        saved_profiles: &[JellyfinSession],
        active_session: Option<&JellyfinSession>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .children(servers.iter().map(|srv| {
                let norm_srv = normalize_server_url(&srv.url);
                let is_active = active_session
                    .map(|a| normalize_server_url(&a.server_url).eq_ignore_ascii_case(&norm_srv))
                    .unwrap_or(false);
                let ping = self.ping_states.get(&srv.id).cloned();
                let srv_profiles: Vec<_> = saved_profiles
                    .iter()
                    .filter(|p| {
                        normalize_server_url(&p.server_url).eq_ignore_ascii_case(&norm_srv)
                    })
                    .cloned()
                    .collect();

                let srv_select = srv.clone();
                let srv_edit = srv.clone();
                let srv_profiles_btn = srv.clone();

                div()
                    .p(px(18.))
                    .rounded(radii::modal())
                    .bg(gpui::rgb(0x18181C))
                    .border_1()
                    .border_color(if is_active {
                        colors::border_medium()
                    } else {
                        colors::border_subtle()
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(16.))
                            .child(
                                div()
                                    .size(px(46.))
                                    .rounded(radii::control())
                                    .bg(gpui::rgba(0xFFFFFF0A))
                                    .border_1()
                                    .border_color(colors::border_subtle())
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(icon(IconName::Server, 20., colors::text_secondary())),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(5.))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .child(
                                                div()
                                                    .text_size(px(16.))
                                                    .font_weight(gpui::FontWeight::BLACK)
                                                    .text_color(colors::white())
                                                    .child(srv.name.clone()),
                                            )
                                            .when(is_active, |r| {
                                                r.child(
                                                    div()
                                                        .px(px(8.))
                                                        .py(px(2.))
                                                        .rounded(radii::pill())
                                                        .bg(colors::emerald_tint())
                                                        .border_1()
                                                        .border_color(colors::emerald_border())
                                                        .font_family(theme::FONT_MONO)
                                                        .text_size(px(10.))
                                                        .font_weight(gpui::FontWeight::BOLD)
                                                        .text_color(colors::emerald_light())
                                                        .child("ACTIVE"),
                                                )
                                            })
                                            .child(match ping {
                                                Some(ServerPingState::Online { ms, version }) => div()
                                                    .px(px(8.))
                                                    .py(px(2.))
                                                    .rounded(radii::pill())
                                                    .bg(colors::emerald_tint())
                                                    .font_family(theme::FONT_MONO)
                                                    .text_size(px(11.))
                                                    .text_color(colors::emerald_light())
                                                    .child(format!("• {}ms • {}", ms, version))
                                                    .into_any_element(),
                                                Some(ServerPingState::Offline) => div()
                                                    .px(px(8.))
                                                    .py(px(2.))
                                                    .rounded(radii::pill())
                                                    .bg(colors::red_tint())
                                                    .font_family(theme::FONT_MONO)
                                                    .text_size(px(11.))
                                                    .text_color(colors::red_light())
                                                    .child("• OFFLINE")
                                                    .into_any_element(),
                                                _ => div()
                                                    .px(px(8.))
                                                    .py(px(2.))
                                                    .rounded(radii::pill())
                                                    .bg(colors::pill_surface())
                                                    .font_family(theme::FONT_MONO)
                                                    .text_size(px(11.))
                                                    .text_color(colors::text_muted())
                                                    .child("CHECKING")
                                                    .into_any_element(),
                                            }),
                                    )
                                    .child(
                                        div()
                                            .font_family(theme::FONT_MONO)
                                            .text_size(px(12.))
                                            .text_color(colors::text_muted())
                                            .truncate()
                                            .child(srv.url.clone()),
                                    )
                                    .when(!srv_profiles.is_empty(), |col| {
                                        col.child(
                                            div()
                                                .pt(px(2.))
                                                .flex()
                                                .flex_wrap()
                                                .items_center()
                                                .gap(px(6.))
                                                .child(
                                                    div()
                                                        .font_family(theme::FONT_MONO)
                                                        .text_size(px(10.))
                                                        .text_color(colors::text_subtle())
                                                        .child("PROFILES:"),
                                                )
                                                .children(srv_profiles.into_iter().map(|prof| {
                                                    let p_login = prof.clone();
                                                    let p_del_url = prof.server_url.clone();
                                                    let p_del_uid = prof.user_id.clone();
                                                    div()
                                                        .px(px(9.))
                                                        .py(px(3.))
                                                        .rounded(px(7.))
                                                        .bg(gpui::rgba(0xFFFFFF0C))
                                                        .border_1()
                                                        .border_color(colors::border_subtle())
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(6.))
                                                        .text_size(px(11.))
                                                        .font_weight(gpui::FontWeight::MEDIUM)
                                                        .text_color(colors::white())
                                                        .child(
                                                            div()
                                                                .id(SharedString::from(format!("sp-pick-{}", prof.user_id)))
                                                                .cursor(CursorStyle::PointingHand)
                                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                                    this.app_state.update(cx, |s, cx| {
                                                                        s.activate_session(p_login.clone(), cx);
                                                                    });
                                                                }))
                                                                .child(prof.username),
                                                        )
                                                        .child(
                                                            div()
                                                                .id(SharedString::from(format!("sp-del-{}", prof.user_id)))
                                                                .cursor(CursorStyle::PointingHand)
                                                                .text_color(colors::text_muted())
                                                                .hover(|s| s.text_color(colors::red_light()))
                                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                                    cx.stop_propagation();
                                                                    this.app_state.update(cx, |s, cx| {
                                                                        let _ = s.cache.delete_profile(
                                                                            Some(&p_del_url),
                                                                            &p_del_uid,
                                                                        );
                                                                        s.persist_from_cache();
                                                                        cx.notify();
                                                                    });
                                                                }))
                                                                .child("×"),
                                                        )
                                                })),
                                        )
                                    }),
                            ),
                    )
                    // Right buttons
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .when(!is_active, |r| {
                                let s_pick = srv_select.clone();
                                r.child(
                                    div()
                                        .id(SharedString::from(format!("srv-sel-{}", srv.id)))
                                        .cursor(CursorStyle::PointingHand)
                                        .h(px(36.))
                                        .px(px(16.))
                                        .rounded(radii::pill())
                                        .bg(colors::white())
                                        .hover(|s| s.bg(gpui::rgba(0xFFFFFFE5)))
                                        .flex()
                                        .items_center()
                                        .text_size(px(12.))
                                        .font_weight(gpui::FontWeight::EXTRA_BOLD)
                                        .text_color(colors::black())
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.select_target_server(s_pick.clone(), true, cx);
                                        }))
                                        .child("Select Server"),
                                )
                            })
                            .child(
                                div()
                                    .id(SharedString::from(format!("srv-prof-{}", srv.id)))
                                    .cursor(CursorStyle::PointingHand)
                                    .h(px(36.))
                                    .px(px(16.))
                                    .rounded(radii::pill())
                                    .bg(gpui::rgba(0xFFFFFF10))
                                    .border_1()
                                    .border_color(colors::border_medium())
                                    .hover(|s| s.bg(colors::pill_hover()))
                                    .flex()
                                    .items_center()
                                    .text_size(px(12.))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(colors::white())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.select_target_server(srv_profiles_btn.clone(), true, cx);
                                    }))
                                    .child(if is_active { "View Profiles" } else { "Profiles" }),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("srv-edit-{}", srv.id)))
                                    .cursor(CursorStyle::PointingHand)
                                    .size(px(36.))
                                    .rounded(radii::pill())
                                    .bg(colors::pill_surface())
                                    .border_1()
                                    .border_color(colors::border_subtle())
                                    .hover(|s| s.bg(colors::pill_hover()))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.target_server = Some(srv_edit.clone());
                                        this.srv_name_input.update(cx, |i, cx| i.set_text(srv_edit.name.clone(), cx));
                                        this.srv_url_input.update(cx, |i, cx| {
                                            i.set_text(srv_edit.url.clone(), cx);
                                            i.focus(window);
                                        });
                                        this.error_msg = None;
                                        this.delete_confirm_server_id = None;
                                        this.mode = ProfileViewMode::EditServer;
                                        cx.notify();
                                    }))
                                    .child(icon(IconName::Edit3, 14., colors::text_secondary())),
                            ),
                    )
            }))
    }

    fn render_profiles_view(
        &self,
        servers: &[JellyfinServer],
        saved_profiles: &[JellyfinSession],
        active_session: Option<&JellyfinSession>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let srv_url = self
            .target_server
            .as_ref()
            .map(|s| normalize_server_url(&s.url))
            .unwrap_or_default();

        div()
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(18.))
            // Quick Server switcher strip
            .when(servers.len() > 1, |col| {
                col.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.))
                        .children(servers.iter().map(|s| {
                            let active = normalize_server_url(&s.url).eq_ignore_ascii_case(&srv_url);
                            let sc = s.clone();
                            div()
                                .id(SharedString::from(format!("pstrip-{}", s.id)))
                                .cursor(CursorStyle::PointingHand)
                                .px(px(12.))
                                .py(px(5.))
                                .rounded(radii::pill())
                                .bg(if active { colors::white() } else { colors::pill_surface() })
                                .border_1()
                                .border_color(if active { colors::white() } else { colors::border_subtle() })
                                .text_size(px(12.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(if active { colors::black() } else { colors::text_secondary() })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.select_target_server(sc.clone(), false, cx);
                                }))
                                .child(s.name.clone())
                        })),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_center()
                    .gap(px(20.))
                    .py(px(10.))
                    .children(self.public_users.iter().map(|u| {
                        let saved_match = saved_profiles.iter().find(|p| {
                            normalize_server_url(&p.server_url).eq_ignore_ascii_case(&srv_url)
                                && (p.user_id == u.id || p.username.eq_ignore_ascii_case(&u.name))
                        });
                        let is_cur = active_session
                            .map(|a| {
                                normalize_server_url(&a.server_url).eq_ignore_ascii_case(&srv_url)
                                    && a.user_id == u.id
                            })
                            .unwrap_or(false);
                        let av = build_user_avatar_url(&srv_url, &u.id, u.primary_image_tag.as_deref())
                            .unwrap_or_default();
                        let init = u
                            .name
                            .chars()
                            .next()
                            .map(|c| c.to_uppercase().to_string())
                            .unwrap_or_else(|| "U".into());
                        let u_clone = u.clone();
                        let saved_opt = saved_match.cloned();

                        div()
                            .id(SharedString::from(format!("pm-prof-{}", u.id)))
                            .cursor(CursorStyle::PointingHand)
                            .w(px(110.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(8.))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(sess) = saved_opt.clone() {
                                    this.app_state.update(cx, |s, cx| s.activate_session(sess, cx));
                                } else if u_clone.has_password.unwrap_or(true) {
                                    this.selected_user = Some(u_clone.clone());
                                    this.error_msg = None;
                                    this.pass_input.update(cx, |i, cx| {
                                        i.clear(cx);
                                        i.focus(window);
                                    });
                                    this.mode = ProfileViewMode::Password;
                                    cx.notify();
                                } else {
                                    this.login_with_credentials(
                                        u_clone.name.clone(),
                                        String::new(),
                                        cx,
                                    );
                                }
                            }))
                            .child(
                                div()
                                    .relative()
                                    .size(px(80.))
                                    .rounded(radii::pill())
                                    .bg(colors::surface())
                                    .border_2()
                                    .border_color(if is_cur {
                                        colors::emerald_light()
                                    } else {
                                        colors::border_subtle()
                                    })
                                    .hover(|s| s.border_color(colors::white()))
                                    .overflow_hidden()
                                    .child(
                                        img(SharedUri::from(av))
                                            .size_full()
                                            .rounded(radii::pill())
                                            .object_fit(ObjectFit::Cover)
                                            .with_fallback(move || {
                                                div()
                                                    .size_full()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .text_size(px(26.))
                                                    .font_weight(gpui::FontWeight::BOLD)
                                                    .text_color(colors::white())
                                                    .child(init.clone())
                                                    .into_any_element()
                                            }),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .bottom(px(2.))
                                            .right(px(2.))
                                            .size(px(24.))
                                            .rounded(radii::pill())
                                            .bg(colors::modal_wizard())
                                            .border_1()
                                            .border_color(colors::border_medium())
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(icon(
                                                if is_cur {
                                                    IconName::Check
                                                } else if saved_match.is_some() {
                                                    IconName::KeyRound
                                                } else {
                                                    IconName::Lock
                                                },
                                                12.,
                                                if is_cur || saved_match.is_some() {
                                                    colors::emerald_light()
                                                } else {
                                                    colors::text_secondary()
                                                },
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(colors::white())
                                    .truncate()
                                    .child(u.name.clone()),
                            )
                    })),
            )
            .child(
                div()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .id("pm-open-manual")
                            .cursor(CursorStyle::PointingHand)
                            .px(px(14.))
                            .py(px(7.))
                            .rounded(radii::pill())
                            .bg(colors::pill_surface())
                            .border_1()
                            .border_color(colors::border_subtle())
                            .hover(|s| s.bg(colors::pill_hover()))
                            .text_size(px(12.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(colors::text_secondary())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.error_msg = None;
                                this.mode = ProfileViewMode::ManualLogin;
                                this.manual_user_input.update(cx, |i, cx| {
                                    i.clear(cx);
                                    i.focus(window);
                                });
                                cx.notify();
                            }))
                            .child("Sign in with username & password"),
                    ),
            )
    }

    fn render_password_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(u) = self.selected_user.as_ref() else {
            return div().into_any_element();
        };
        let srv_url = self
            .target_server
            .as_ref()
            .map(|s| normalize_server_url(&s.url))
            .unwrap_or_default();
        let av = build_user_avatar_url(&srv_url, &u.id, u.primary_image_tag.as_deref())
            .unwrap_or_default();
        let init = u
            .name
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "U".into());

        div()
            .p(px(28.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(14.))
            .child(
                div()
                    .size(px(84.))
                    .rounded(radii::pill())
                    .bg(colors::surface())
                    .border_2()
                    .border_color(colors::emerald_border())
                    .overflow_hidden()
                    .child(
                        img(SharedUri::from(av))
                            .size_full()
                            .rounded(radii::pill())
                            .object_fit(ObjectFit::Cover)
                            .with_fallback(move || {
                                div()
                                    .size_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(26.))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(colors::white())
                                    .child(init.clone())
                                    .into_any_element()
                            }),
                    ),
            )
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(colors::white())
                    .child(u.name.clone()),
            )
            .when_some(self.error_msg.as_ref(), |col, err| {
                col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors::red_light())
                        .child(err.clone()),
                )
            })
            .child(
                div()
                    .w(px(300.))
                    .h(px(44.))
                    .px(px(18.))
                    .rounded(radii::pill())
                    .bg(colors::surface())
                    .border_1()
                    .border_color(colors::border_medium())
                    .flex()
                    .items_center()
                    .child(div().flex_1().h(px(22.)).child(self.pass_input.clone())),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .id("pm-pw-back")
                            .cursor(CursorStyle::PointingHand)
                            .h(px(38.))
                            .px(px(16.))
                            .rounded(radii::pill())
                            .bg(colors::pill_surface())
                            .border_1()
                            .border_color(colors::border_subtle())
                            .flex()
                            .items_center()
                            .text_size(px(12.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(colors::text_secondary())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.mode = ProfileViewMode::Profiles;
                                this.error_msg = None;
                                cx.notify();
                            }))
                            .child("Back"),
                    )
                    .child(
                        div()
                            .id("pm-pw-submit")
                            .cursor(CursorStyle::PointingHand)
                            .h(px(38.))
                            .px(px(24.))
                            .rounded(radii::pill())
                            .bg(colors::white())
                            .flex()
                            .items_center()
                            .text_size(px(13.))
                            .font_weight(gpui::FontWeight::EXTRA_BOLD)
                            .text_color(colors::black())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.submit_password_login(cx);
                            }))
                            .child(if self.is_logging_in { "Signing in..." } else { "Sign In" }),
                    ),
            )
            .into_any_element()
    }

    fn render_manual_login_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .p(px(28.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .when_some(self.error_msg.as_ref(), |col, err| {
                col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors::red_light())
                        .child(err.clone()),
                )
            })
            .child(
                div()
                    .h(px(44.))
                    .px(px(14.))
                    .rounded(radii::control())
                    .bg(colors::surface())
                    .border_1()
                    .border_color(colors::border_medium())
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(icon(IconName::User, 14., colors::text_muted()))
                    .child(div().flex_1().h(px(22.)).child(self.manual_user_input.clone())),
            )
            .child(
                div()
                    .h(px(44.))
                    .px(px(14.))
                    .rounded(radii::control())
                    .bg(colors::surface())
                    .border_1()
                    .border_color(colors::border_medium())
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(icon(IconName::Lock, 14., colors::text_muted()))
                    .child(div().flex_1().h(px(22.)).child(self.manual_pass_input.clone())),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(10.))
                    .child(
                        div()
                            .id("pm-man-back")
                            .cursor(CursorStyle::PointingHand)
                            .h(px(38.))
                            .px(px(16.))
                            .rounded(radii::pill())
                            .bg(colors::pill_surface())
                            .border_1()
                            .border_color(colors::border_subtle())
                            .flex()
                            .items_center()
                            .text_size(px(12.))
                            .text_color(colors::text_secondary())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.mode = ProfileViewMode::Profiles;
                                cx.notify();
                            }))
                            .child("Back"),
                    )
                    .child(
                        div()
                            .id("pm-man-go")
                            .cursor(CursorStyle::PointingHand)
                            .h(px(38.))
                            .px(px(22.))
                            .rounded(radii::pill())
                            .bg(colors::white())
                            .flex()
                            .items_center()
                            .text_size(px(12.))
                            .font_weight(gpui::FontWeight::EXTRA_BOLD)
                            .text_color(colors::black())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.submit_manual_login(cx);
                            }))
                            .child(if self.is_logging_in { "Signing in..." } else { "Sign In" }),
                    ),
            )
    }

    fn render_server_form(&self, is_edit: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let srv_id = self.target_server.as_ref().map(|s| s.id.clone());
        let confirming_del = srv_id.as_ref().is_some() && self.delete_confirm_server_id == srv_id;

        div()
            .p(px(28.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .when_some(self.error_msg.as_ref(), |col, err| {
                col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors::red_light())
                        .child(err.clone()),
                )
            })
            .child(
                div()
                    .h(px(44.))
                    .px(px(14.))
                    .rounded(radii::control())
                    .bg(colors::surface())
                    .border_1()
                    .border_color(colors::border_medium())
                    .flex()
                    .items_center()
                    .child(div().flex_1().h(px(22.)).child(self.srv_name_input.clone())),
            )
            .child(
                div()
                    .h(px(44.))
                    .px(px(14.))
                    .rounded(radii::control())
                    .bg(colors::surface())
                    .border_1()
                    .border_color(colors::border_medium())
                    .flex()
                    .items_center()
                    .child(div().flex_1().h(px(22.)).child(self.srv_url_input.clone())),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .when(is_edit, |d| {
                                if confirming_del {
                                    d.child(
                                        div()
                                            .id("pm-confirm-del-srv")
                                            .cursor(CursorStyle::PointingHand)
                                            .h(px(36.))
                                            .px(px(14.))
                                            .rounded(radii::pill())
                                            .bg(colors::red())
                                            .flex()
                                            .items_center()
                                            .text_size(px(12.))
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(colors::white())
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if let Some(s) = this.target_server.clone() {
                                                    this.app_state.update(cx, |st, cx| {
                                                        let _ = st.cache.remove_server(&s.id);
                                                        st.persist_from_cache();
                                                        cx.notify();
                                                    });
                                                    this.target_server = this
                                                        .app_state
                                                        .read(cx)
                                                        .saved_servers
                                                        .first()
                                                        .cloned();
                                                    this.mode = ProfileViewMode::Servers;
                                                    cx.notify();
                                                }
                                            }))
                                            .child("Confirm Remove"),
                                    )
                                } else {
                                    d.child(
                                        div()
                                            .id("pm-del-srv")
                                            .cursor(CursorStyle::PointingHand)
                                            .h(px(36.))
                                            .px(px(14.))
                                            .rounded(radii::pill())
                                            .bg(colors::red_tint())
                                            .border_1()
                                            .border_color(colors::red_border())
                                            .flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .text_size(px(12.))
                                            .text_color(colors::red_light())
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.delete_confirm_server_id =
                                                    this.target_server.as_ref().map(|s| s.id.clone());
                                                cx.notify();
                                            }))
                                            .child(icon(IconName::Trash2, 13., colors::red_light()))
                                            .child("Remove Server"),
                                    )
                                }
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .id("pm-srv-cancel")
                                    .cursor(CursorStyle::PointingHand)
                                    .h(px(38.))
                                    .px(px(16.))
                                    .rounded(radii::pill())
                                    .bg(colors::pill_surface())
                                    .border_1()
                                    .border_color(colors::border_subtle())
                                    .flex()
                                    .items_center()
                                    .text_size(px(12.))
                                    .text_color(colors::text_secondary())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.mode = ProfileViewMode::Servers;
                                        cx.notify();
                                    }))
                                    .child("Cancel"),
                            )
                            .child(
                                div()
                                    .id("pm-srv-save")
                                    .cursor(CursorStyle::PointingHand)
                                    .h(px(38.))
                                    .px(px(22.))
                                    .rounded(radii::pill())
                                    .bg(colors::white())
                                    .flex()
                                    .items_center()
                                    .text_size(px(12.))
                                    .font_weight(gpui::FontWeight::EXTRA_BOLD)
                                    .text_color(colors::black())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.save_new_or_edited_server(is_edit, cx);
                                    }))
                                    .child(if self.is_logging_in { "Testing..." } else { "Save Server" }),
                            ),
                    ),
            )
    }
}

use gpui::{
    AppContext, Context, CursorStyle, Entity, FocusHandle, Focusable, IntoElement, ScrollHandle,
    Subscription, Window, div, image_cache, prelude::*, px, retain_all,
};

use crate::ui::app_state::{ActiveModal, CrustyFinState, ViewCategory};
use crate::ui::components::{
    catalog_movies::render_movies_catalog,
    catalog_music::render_music_catalog,
    catalog_shows::render_shows_catalog,
    catalog_youtube::render_youtube_catalog,
    context_menu::render_context_menu,
    continue_watching::render_continue_watching,
    details_page::render_details_page,
    hero_banner::render_hero_banner,
    recently_added::render_recently_added_feed,
    top_nav::render_top_nav,
};
use crate::ui::widgets::media_card::render_poster_card;
use crate::ui::icons::{IconName, icon};
use crate::ui::modals::{
    dashboard_modal::ServerDashboardModal,
    edit_images_modal::EditImagesModal,
    media_info_modal::MediaInfoModal,
    profile_switcher_modal::ProfileSwitcherModal,
    search_modal::QuickSearchModal,
    settings_modal::SettingsModal,
    wizard_modal::StartupWizardModal,
};
use crate::ui::theme::{self, colors, radii};
use crate::ui::widgets::text_input::{TextInput, TextInputEvent};

enum MountedModal {
    StartupWizard(Entity<StartupWizardModal>),
    ProfileSwitcher(Entity<ProfileSwitcherModal>),
    Settings(Entity<SettingsModal>),
    QuickSearch(Entity<QuickSearchModal>),
    ServerDashboard(Entity<ServerDashboardModal>),
    EditImages(Entity<EditImagesModal>),
    MediaInfo(Entity<MediaInfoModal>),
}

pub struct CrustyFinApp {
    state: Entity<CrustyFinState>,
    focus_handle: FocusHandle,
    main_scroll: ScrollHandle,
    cw_scroll: ScrollHandle,
    rec_all_scroll: ScrollHandle,
    rec_mov_scroll: ScrollHandle,
    rec_shw_scroll: ScrollHandle,

    movies_search_input: Entity<TextInput>,
    shows_search_input: Entity<TextInput>,
    youtube_search_input: Entity<TextInput>,
    music_search_input: Entity<TextInput>,

    mounted_modal_key: Option<ActiveModal>,
    mounted_modal: Option<MountedModal>,
    pending_modal_focus: bool,
    _subs: Vec<Subscription>,
}

impl CrustyFinApp {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let state = cx.new(CrustyFinState::new);

        let movies_search_input = cx.new(|cx| {
            TextInput::new(cx)
                .with_placeholder("Search movies...")
                .text_size(px(12.))
        });
        let shows_search_input = cx.new(|cx| {
            TextInput::new(cx)
                .with_placeholder("Search series...")
                .text_size(px(12.))
        });
        let youtube_search_input = cx.new(|cx| {
            TextInput::new(cx)
                .with_placeholder("Search archive...")
                .text_size(px(12.))
        });
        let music_search_input = cx.new(|cx| {
            TextInput::new(cx)
                .with_placeholder("Search music...")
                .text_size(px(12.))
        });

        let sub_state = cx.observe(&state, |this, _, cx| {
            this.sync_modal(cx);
            cx.notify();
        });

        let st_m = state.clone();
        let sub_m = cx.subscribe(&movies_search_input, move |_, _, ev: &TextInputEvent, cx| {
            if let TextInputEvent::Change(q) = ev {
                let q = q.clone();
                st_m.update(cx, |s, cx| {
                    s.movies_search = q;
                    cx.notify();
                });
            }
        });

        let st_s = state.clone();
        let sub_s = cx.subscribe(&shows_search_input, move |_, _, ev: &TextInputEvent, cx| {
            if let TextInputEvent::Change(q) = ev {
                let q = q.clone();
                st_s.update(cx, |s, cx| {
                    s.shows_search = q;
                    cx.notify();
                });
            }
        });

        let st_y = state.clone();
        let sub_y = cx.subscribe(&youtube_search_input, move |_, _, ev: &TextInputEvent, cx| {
            if let TextInputEvent::Change(q) = ev {
                let q = q.clone();
                st_y.update(cx, |s, cx| {
                    s.youtube_search = q;
                    cx.notify();
                });
            }
        });

        let st_mu = state.clone();
        let sub_mu = cx.subscribe(&music_search_input, move |_, _, ev: &TextInputEvent, cx| {
            if let TextInputEvent::Change(q) = ev {
                let q = q.clone();
                st_mu.update(cx, |s, cx| {
                    s.music_search = q;
                    cx.notify();
                });
            }
        });

        let mut app = Self {
            state,
            focus_handle: cx.focus_handle(),
            main_scroll: ScrollHandle::new(),
            cw_scroll: ScrollHandle::new(),
            rec_all_scroll: ScrollHandle::new(),
            rec_mov_scroll: ScrollHandle::new(),
            rec_shw_scroll: ScrollHandle::new(),
            movies_search_input,
            shows_search_input,
            youtube_search_input,
            music_search_input,
            mounted_modal_key: None,
            mounted_modal: None,
            pending_modal_focus: false,
            _subs: vec![sub_state, sub_m, sub_s, sub_y, sub_mu],
        };
        app.sync_modal(cx);
        app
    }

    fn sync_modal(&mut self, cx: &mut Context<Self>) {
        let desired = self.state.read(cx).active_modal.clone();
        if desired == self.mounted_modal_key {
            return;
        }
        self.mounted_modal_key = desired.clone();
        self.mounted_modal = desired.map(|modal| {
            let st = self.state.clone();
            self.pending_modal_focus = true;
            match modal {
                ActiveModal::StartupWizard => {
                    MountedModal::StartupWizard(cx.new(|cx| StartupWizardModal::new(st, cx)))
                }
                ActiveModal::ProfileSwitcher { initial_tab_servers } => {
                    MountedModal::ProfileSwitcher(
                        cx.new(|cx| ProfileSwitcherModal::new(st, initial_tab_servers, cx)),
                    )
                }
                ActiveModal::Settings(tab) => {
                    MountedModal::Settings(cx.new(|cx| SettingsModal::new(st, tab, cx)))
                }
                ActiveModal::QuickSearch => {
                    MountedModal::QuickSearch(cx.new(|cx| QuickSearchModal::new(st, cx)))
                }
                ActiveModal::ServerDashboard => {
                    MountedModal::ServerDashboard(cx.new(|cx| ServerDashboardModal::new(st, cx)))
                }
                ActiveModal::EditImages {
                    item_id,
                    item_name,
                    ..
                } => MountedModal::EditImages(
                    cx.new(|cx| EditImagesModal::new(st, item_id, item_name, cx)),
                ),
                ActiveModal::MediaInfo(item_id) => {
                    MountedModal::MediaInfo(cx.new(|cx| MediaInfoModal::new(st, item_id, cx)))
                }
            }
        });
    }

    fn on_quick_search(
        &mut self,
        _: &crate::QuickSearch,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.update(cx, |s, cx| {
            if s.active_session.is_some() {
                s.active_modal = Some(ActiveModal::QuickSearch);
                cx.notify();
            }
        });
    }

    fn on_escape(
        &mut self,
        _: &crate::EscapePressed,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.update(cx, |s, cx| {
            if s.context_menu.is_some() {
                s.context_menu = None;
                cx.notify();
                return;
            }
            if let Some(m) = &s.active_modal {
                let can_dismiss = match m {
                    ActiveModal::StartupWizard => false,
                    ActiveModal::ProfileSwitcher { .. } => s.active_session.is_some(),
                    _ => true,
                };
                if can_dismiss {
                    s.active_modal = None;
                    cx.notify();
                    return;
                }
            }
            if s.selected_media_for_details.is_some() {
                s.close_details(cx);
            }
        });
    }
}

impl Focusable for CrustyFinApp {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for CrustyFinApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pending_modal_focus {
            self.pending_modal_focus = false;
            match &self.mounted_modal {
                Some(MountedModal::StartupWizard(w)) => w.read(cx).focus_initial(window, cx),
                Some(MountedModal::QuickSearch(q)) => q.read(cx).focus_input(window, cx),
                _ => {}
            }
        }

        let state = self.state.read(cx);
        let is_scrolled = f32::from(self.main_scroll.offset().y) < -24.0;
        let show_details = state.selected_media_for_details.is_some();
        let active_cat = state.active_view_category();
        let auth_failed = state.session_auth_failed;
        let toast = state.toast.clone();
        let ctx_menu = state.context_menu.clone();
        let entity = self.state.clone();

        image_cache(retain_all("crusty-main-img-cache"))
            .size_full()
            .child(
                div()
                    .id("crustyfin-root")
                    .relative()
                    .size_full()
                    .bg(colors::canvas())
                    .font_family(theme::FONT_SANS)
                    .text_color(colors::text_primary())
                    .track_focus(&self.focus_handle)
                    .on_action(cx.listener(Self::on_quick_search))
                    .on_action(cx.listener(Self::on_escape))
                    // Main Vertical Scroll Container
                    .child(
                        div()
                            .id("main-viewport-scroll")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.main_scroll)
                            .on_scroll_wheel(cx.listener(|this, _, window, cx| {
                                let off_y: f32 = this.main_scroll.offset().y.into();
                                let max_y: f32 = this.main_scroll.max_offset().height.into();
                                let vh: f32 = window.viewport_size().height.into();
                                if -off_y + vh + 500.0 >= max_y {
                                    this.state.update(cx, |s, cx| {
                                        match s.active_view_category() {
                                            ViewCategory::Movies => {
                                                if s.movies_visible_limit < s.movies_catalog.len() {
                                                    s.movies_visible_limit += 80;
                                                    cx.notify();
                                                }
                                            }
                                            ViewCategory::TvShows => {
                                                if s.shows_visible_limit < s.shows_catalog.len() {
                                                    s.shows_visible_limit += 80;
                                                    cx.notify();
                                                }
                                            }
                                            _ => {}
                                        }
                                    });
                                }
                            }))
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .flex_col()
                                    .map(|scroll_body| {
                        if show_details {
                            return scroll_body.child(render_details_page(
                                state,
                                entity.clone(),
                                window,
                            ));
                        }
                        if auth_failed {
                            let st_reauth = entity.clone();
                            return scroll_body.child(
                                div()
                                    .pt(px(120.))
                                    .pb(px(80.))
                                    .px(px(32.))
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(16.))
                                    .child(icon(IconName::ShieldCheck, 40., colors::amber_light()))
                                    .child(
                                        div()
                                            .text_size(px(22.))
                                            .font_weight(gpui::FontWeight::BLACK)
                                            .text_color(colors::white())
                                            .child("Session Expired or Revoked"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .text_color(colors::text_muted())
                                            .child("Re-authenticate your Jellyfin profile to resume browsing."),
                                    )
                                    .child(
                                        div()
                                            .id("reauth-btn")
                                            .cursor(CursorStyle::PointingHand)
                                            .px(px(22.))
                                            .py(px(10.))
                                            .rounded(radii::pill())
                                            .bg(colors::white())
                                            .text_size(px(13.))
                                            .font_weight(gpui::FontWeight::EXTRA_BOLD)
                                            .text_color(colors::black())
                                            .on_click(move |_, _, cx| {
                                                st_reauth.update(cx, |s, cx| {
                                                    s.active_modal = Some(ActiveModal::ProfileSwitcher {
                                                        initial_tab_servers: false,
                                                    });
                                                    cx.notify();
                                                });
                                            })
                                            .child("Switch Profile / Sign In"),
                                    ),
                            );
                        }

                        match active_cat {
                            ViewCategory::Home => scroll_body
                                .pb(px(56.))
                                .flex()
                                .flex_col()
                                .gap(px(30.))
                                .child(render_hero_banner(state, entity.clone()))
                                .child(render_continue_watching(
                                    state,
                                    entity.clone(),
                                    &self.cw_scroll,
                                ))
                                .child(render_recently_added_feed(
                                    "Recently Added",
                                    "rec-all",
                                    &state.recently_added,
                                    entity.clone(),
                                    &self.rec_all_scroll,
                                ))
                                .child(render_recently_added_feed(
                                    "Recently Added Movies",
                                    "rec-mov",
                                    &state.recently_added_movies,
                                    entity.clone(),
                                    &self.rec_mov_scroll,
                                ))
                                .child(render_recently_added_feed(
                                    "Recently Added Shows",
                                    "rec-shw",
                                    &state.recently_added_shows,
                                    entity.clone(),
                                    &self.rec_shw_scroll,
                                )),
                            ViewCategory::Movies => scroll_body.child(render_movies_catalog(
                                state,
                                entity.clone(),
                                &self.movies_search_input,
                                window,
                            )),
                            ViewCategory::TvShows => scroll_body.child(render_shows_catalog(
                                state,
                                entity.clone(),
                                &self.shows_search_input,
                                window,
                            )),
                            ViewCategory::YouTube => scroll_body.child(render_youtube_catalog(
                                state,
                                entity.clone(),
                                &self.youtube_search_input,
                                window,
                            )),
                            ViewCategory::Music => scroll_body.child(render_music_catalog(
                                state,
                                entity.clone(),
                                &self.music_search_input,
                                window,
                            )),
                            ViewCategory::Playlists | ViewCategory::Other => {
                                scroll_body.child(render_playlists_view(
                                    state,
                                    entity.clone(),
                                    window,
                                ))
                            }
                        }
                    }),
                    ),
            )
            // Sticky Overlay Top Navigation Bar (hidden behind initial setup wizard)
            .when(state.active_session.is_some(), |root| {
                root.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .child(render_top_nav(state, entity.clone(), is_scrolled)),
                )
            })
            // Floating Context Menu
            .when_some(ctx_menu, |root, menu| {
                root.child(render_context_menu(&menu, state, entity.clone(), window))
            })
            // Active Modal Stack
            .when_some(self.mounted_modal.as_ref(), |root, mounted| {
                root.child(match mounted {
                    MountedModal::StartupWizard(m) => m.clone().into_any_element(),
                    MountedModal::ProfileSwitcher(m) => m.clone().into_any_element(),
                    MountedModal::Settings(m) => m.clone().into_any_element(),
                    MountedModal::QuickSearch(m) => m.clone().into_any_element(),
                    MountedModal::ServerDashboard(m) => m.clone().into_any_element(),
                    MountedModal::EditImages(m) => m.clone().into_any_element(),
                    MountedModal::MediaInfo(m) => m.clone().into_any_element(),
                })
            })
            // Bottom-right Toast Banner
            .when_some(toast, |root, t| {
                root.child(
                    div()
                        .absolute()
                        .bottom(px(24.))
                        .right(px(24.))
                        .px(px(16.))
                        .py(px(11.))
                        .rounded(radii::control())
                        .bg(colors::surface())
                        .border_1()
                        .border_color(if t.is_error {
                            colors::red_border()
                        } else {
                            colors::border_medium()
                        })
                        .shadow_xl()
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .font_family(theme::FONT_MONO)
                        .text_size(px(12.))
                        .text_color(if t.is_error {
                            colors::red_light()
                        } else {
                            colors::white()
                        })
                        .child(icon(
                            if t.is_error {
                                IconName::AlertCircle
                            } else {
                                IconName::CheckCircle2
                            },
                            15.,
                            if t.is_error {
                                colors::red_light()
                            } else {
                                colors::emerald_light()
                            },
                        ))
                        .child(t.message),
                )
            }),
            )
    }
}

fn render_playlists_view(
    state: &CrustyFinState,
    entity: Entity<CrustyFinState>,
    window: &Window,
) -> impl IntoElement {
    let vw: f32 = window.viewport_size().width.into();
    let cols = ((vw - 64.0) / 215.0).floor().clamp(3.0, 8.0) as u16;
    let col_h = ((vw - 64.0 - (cols as f32 - 1.0) * 18.0) / cols as f32).max(120.0);
    let st_ref = entity.clone();

    div()
        .w_full()
        .pt(px(84.))
        .pb(px(48.))
        .px(px(32.))
        .flex()
        .flex_col()
        .gap(px(20.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(10.))
                        .child(
                            div()
                                .text_size(px(26.))
                                .font_weight(gpui::FontWeight::BLACK)
                                .text_color(colors::white())
                                .child("Playlists"),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(colors::text_muted())
                                .child(format!("{} items", state.playlists_catalog.len())),
                        ),
                )
                .child(
                    div()
                        .id("playlists-refresh-btn")
                        .cursor(CursorStyle::PointingHand)
                        .size(px(36.))
                        .rounded(radii::pill())
                        .bg(colors::surface())
                        .border_1()
                        .border_color(colors::border_subtle())
                        .hover(|s| s.border_color(colors::border_medium()))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(move |_, _, cx| {
                            st_ref.update(cx, |s, cx| s.load_playlists_catalog(cx));
                        })
                        .child(icon(IconName::RefreshCw, 14., colors::text_secondary())),
                ),
        )
        .map(|col| {
            if state.playlists_loading {
                col.child(
                    div()
                        .py(px(72.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(10.))
                        .text_size(px(14.))
                        .text_color(colors::text_muted())
                        .child(icon(IconName::Loader2, 18., colors::text_muted()))
                        .child("Loading Playlists..."),
                )
            } else if state.playlists_catalog.is_empty() {
                col.child(
                    div()
                        .py(px(72.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(8.))
                        .child(icon(IconName::Layers, 32., colors::text_subtle()))
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(colors::text_secondary())
                                .child("No playlists found on server"),
                        ),
                )
            } else {
                col.child(
                    div()
                        .grid()
                        .grid_cols(cols)
                        .gap(px(18.))
                        .children(state.playlists_catalog.iter().map(|pl| {
                            render_poster_card(pl, "pl-view", None, col_h, entity.clone())
                        })),
                )
            }
        })
}

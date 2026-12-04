use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AppContext, Context, CursorStyle, Entity, FocusHandle, Focusable,
    IntoElement, KeyDownEvent, Resource, RetainAllImageCache, ScrollHandle, SharedUri,
    Subscription, Window, div, image_cache, point, prelude::*, px,
};

use crate::backend::models::HomeSectionKind;
use crate::ui::app_state::{ActiveModal, CrustyFinState, SettingsTab, ViewCategory};
use crate::ui::components::{
    catalog_movies::render_movies_catalog,
    catalog_music::render_music_catalog,
    catalog_shows::render_shows_catalog,
    catalog_youtube::render_youtube_catalog,
    context_menu::{render_context_menu, render_text_input_context_menu},
    continue_watching::render_continue_watching,
    details_page::render_details_page,
    hero_banner::{render_hero_backdrop, render_hero_banner, render_hero_foreground_sized},
    recently_added::render_recently_added_feed,
    top_nav::render_top_nav,
};
use crate::ui::icons::{IconName, icon};
use crate::ui::modals::{
    dashboard_modal::ServerDashboardModal,
    edit_images_modal::EditImagesModal,
    edit_metadata_modal::EditMetadataModal,
    media_info_modal::MediaInfoModal,
    profile_switcher_modal::ProfileSwitcherModal,
    search_modal::QuickSearchModal,
    settings_modal::SettingsModal,
    wizard_modal::StartupWizardModal,
};
use crate::ui::theme::{
    self, AmbientPagePalette, DisplayMetrics, colors, hover_pill_layer, lerp_hsla, radii,
};
use crate::ui::transitions;
use crate::ui::widgets::media_card::render_poster_card_scaled;
use crate::ui::widgets::text_input::{self, TextInput, TextInputEvent};

enum MountedModal {
    StartupWizard(Entity<StartupWizardModal>),
    ProfileSwitcher(Entity<ProfileSwitcherModal>),
    Settings(Entity<SettingsModal>),
    QuickSearch(Entity<QuickSearchModal>),
    ServerDashboard(Entity<ServerDashboardModal>),
    EditImages(Entity<EditImagesModal>),
    EditMetadata(Entity<EditMetadataModal>),
    MediaInfo(Entity<MediaInfoModal>),
}

pub struct CrustyFinApp {
    state: Entity<CrustyFinState>,
    focus_handle: FocusHandle,
    main_image_cache: Entity<RetainAllImageCache>,
    main_scroll: ScrollHandle,
    cw_scroll: ScrollHandle,
    rec_all_scroll: ScrollHandle,
    rec_mov_scroll: ScrollHandle,
    rec_shw_scroll: ScrollHandle,
    rec_nextup_scroll: ScrollHandle,
    cast_scroll: ScrollHandle,

    movies_search_input: Entity<TextInput>,
    shows_search_input: Entity<TextInput>,
    youtube_search_input: Entity<TextInput>,
    music_search_input: Entity<TextInput>,
    details_episode_search_input: Entity<TextInput>,

    mounted_modal_key: Option<ActiveModal>,
    mounted_modal: Option<MountedModal>,
    pending_modal_focus: bool,
    needs_root_focus: bool,
    last_nav_key: (String, Option<String>),
    last_content_generation: u64,
    last_season_scroll_epoch: u64,
    last_details_season_key: (Option<String>, Option<String>),
    smooth_scroll_token: u64,
    _subs: Vec<Subscription>,
}

impl CrustyFinApp {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let state = cx.new(CrustyFinState::new);

        let st_ctx = state.clone();
        text_input::register_menu_broker(cx, move |req, app| {
            st_ctx.update(app, |s, cx| {
                s.context_menu = None;
                s.text_input_menu = Some(req);
                cx.notify();
            });
        });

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
        let details_episode_search_input = cx.new(|cx| {
            TextInput::new(cx)
                .with_placeholder("Find episode...")
                .text_size(px(11.5))
        });

        let sub_state = cx.observe(&state, |this, state_entity, cx| {
            let (cur_gen, s_epoch, eps_loading, in_details, ui_scale, d_item, d_season, ep_search_empty) = {
                let r = state_entity.read(cx);
                (
                    r.content_generation,
                    r.season_scroll_epoch,
                    r.details_episodes_loading,
                    r.selected_media_for_details.is_some(),
                    r.home_prefs.ui_scale.factor(1440.0),
                    r.selected_media_for_details.as_ref().map(|m| m.id.clone()),
                    r.selected_season_id.clone(),
                    r.details_episode_search.is_empty(),
                )
            };
            if cur_gen != this.last_content_generation {
                this.last_content_generation = cur_gen;
                this.movies_search_input.update(cx, |i, cx| i.clear(cx));
                this.shows_search_input.update(cx, |i, cx| i.clear(cx));
                this.youtube_search_input.update(cx, |i, cx| i.clear(cx));
                this.music_search_input.update(cx, |i, cx| i.clear(cx));
                this.details_episode_search_input.update(cx, |i, cx| i.clear(cx));
                this.smooth_scroll_token = this.smooth_scroll_token.wrapping_add(1);
                this.main_scroll.set_offset(point(px(0.), px(0.)));
            }
            let d_key = (d_item, d_season);
            if d_key != this.last_details_season_key {
                this.last_details_season_key = d_key;
                this.details_episode_search_input.update(cx, |i, cx| i.clear(cx));
            } else if ep_search_empty && !this.details_episode_search_input.read(cx).is_empty() {
                this.details_episode_search_input.update(cx, |i, cx| i.clear(cx));
            }
            if s_epoch != this.last_season_scroll_epoch && !eps_loading && in_details {
                this.last_season_scroll_epoch = s_epoch;
                this.start_season_smooth_scroll(ui_scale, cx);
            }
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

        let st_ep = state.clone();
        let sub_ep = cx.subscribe(&details_episode_search_input, move |_, _, ev: &TextInputEvent, cx| {
            if let TextInputEvent::Change(q) = ev {
                let q = q.clone();
                st_ep.update(cx, |s, cx| {
                    s.details_episode_search = q;
                    cx.notify();
                });
            }
        });

        let main_image_cache = RetainAllImageCache::new(cx);

        let mut app = Self {
            state,
            focus_handle: cx.focus_handle(),
            main_image_cache,
            main_scroll: ScrollHandle::new(),
            cw_scroll: ScrollHandle::new(),
            rec_all_scroll: ScrollHandle::new(),
            rec_mov_scroll: ScrollHandle::new(),
            rec_shw_scroll: ScrollHandle::new(),
            rec_nextup_scroll: ScrollHandle::new(),
            cast_scroll: ScrollHandle::new(),
            movies_search_input,
            shows_search_input,
            youtube_search_input,
            music_search_input,
            details_episode_search_input,
            mounted_modal_key: None,
            mounted_modal: None,
            pending_modal_focus: false,
            needs_root_focus: true,
            last_nav_key: ("home".into(), None),
            last_content_generation: 0,
            last_season_scroll_epoch: 0,
            last_details_season_key: (None, None),
            smooth_scroll_token: 0,
            _subs: vec![sub_state, sub_m, sub_s, sub_y, sub_mu, sub_ep],
        };
        app.sync_modal(cx);
        app
    }

    fn start_season_smooth_scroll(&mut self, ui_scale: f32, cx: &mut Context<Self>) {
        self.smooth_scroll_token = self.smooth_scroll_token.wrapping_add(1);
        let tok = self.smooth_scroll_token;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(24)).await;
            let mut init_pos: Option<(f32, f32)> = None;
            let start_time = std::time::Instant::now();
            let duration = Duration::from_millis(320);

            loop {
                let mut keep_going = true;
                let _ = this.update(cx, |this, cx| {
                    if this.smooth_scroll_token != tok {
                        keep_going = false;
                        return;
                    }
                    let max_y = f32::from(this.main_scroll.max_offset().height).max(0.0);
                    let (start_y, target_y) = match init_pos {
                        Some(pair) => (pair.0, pair.1.min(max_y)),
                        None => {
                            let cur = (-f32::from(this.main_scroll.offset().y)).max(0.0);
                            let tgt = (cur + 230.0 * ui_scale).min(max_y);
                            init_pos = Some((cur, tgt));
                            (cur, tgt)
                        }
                    };
                    if (target_y - start_y).abs() < 2.0 {
                        keep_going = false;
                        return;
                    }
                    let elapsed = start_time.elapsed().as_secs_f32() / duration.as_secs_f32();
                    let t = elapsed.clamp(0.0, 1.0);
                    let eased = 1.0 - (1.0 - t).powi(3);
                    let next_y = start_y + (target_y - start_y) * eased;
                    this.main_scroll.set_offset(point(px(0.), px(-next_y)));
                    cx.notify();
                    if t >= 1.0 {
                        keep_going = false;
                    }
                });
                if !keep_going {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(12)).await;
            }
        })
        .detach();
    }

    fn sync_modal(&mut self, cx: &mut Context<Self>) {
        let desired = self.state.read(cx).active_modal.clone();
        if desired == self.mounted_modal_key {
            return;
        }
        let closing_modal = self.mounted_modal_key.is_some() && desired.is_none();
        self.mounted_modal_key = desired.clone();
        if closing_modal {
            self.needs_root_focus = true;
        }
        self.mounted_modal = desired.map(|modal| {
            let st = self.state.clone();
            self.pending_modal_focus = true;
            match modal {
                ActiveModal::StartupWizard => {
                    MountedModal::StartupWizard(cx.new(|cx| StartupWizardModal::new(st, cx)))
                }
                ActiveModal::ProfileSwitcher {
                    initial_tab_servers,
                    initial_server_url,
                } => MountedModal::ProfileSwitcher(cx.new(|cx| {
                    ProfileSwitcherModal::new(st, initial_tab_servers, initial_server_url, cx)
                })),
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
                ActiveModal::EditMetadata {
                    item_id,
                    item_name,
                    item_type,
                    initial_identify,
                } => MountedModal::EditMetadata(cx.new(|cx| {
                    EditMetadataModal::new(st, item_id, item_name, item_type, initial_identify, cx)
                })),
                ActiveModal::MediaInfo(item_id) => {
                    MountedModal::MediaInfo(cx.new(|cx| MediaInfoModal::new(st, item_id, cx)))
                }
            }
        });
    }

    fn is_any_text_input_focused(&self, window: &Window, cx: &gpui::App) -> bool {
        self.movies_search_input.read(cx).focus_handle(cx).is_focused(window)
            || self.shows_search_input.read(cx).focus_handle(cx).is_focused(window)
            || self.youtube_search_input.read(cx).focus_handle(cx).is_focused(window)
            || self.music_search_input.read(cx).focus_handle(cx).is_focused(window)
            || self.details_episode_search_input.read(cx).focus_handle(cx).is_focused(window)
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

    fn on_toggle_fullscreen(
        &mut self,
        _: &crate::ToggleFullscreen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.toggle_fullscreen();
        cx.notify();
    }

    fn on_open_settings(
        &mut self,
        _: &crate::OpenSettings,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.update(cx, |s, cx| {
            if s.active_session.is_some() {
                s.active_modal = Some(ActiveModal::Settings(SettingsTab::HomeLayout));
                cx.notify();
            }
        });
    }

    fn on_refresh_view(
        &mut self,
        _: &crate::RefreshView,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.update(cx, |s, cx| {
            if s.active_session.is_some() && s.active_modal.is_none() {
                s.refresh_current_view(cx);
            }
        });
    }

    fn on_go_back(
        &mut self,
        _: &crate::GoBack,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.update(cx, |s, cx| {
            if s.active_modal.is_none() && s.selected_media_for_details.is_some() {
                s.close_details(cx);
            }
        });
    }

    fn on_escape(
        &mut self,
        _: &crate::EscapePressed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(player) = self.state.read(cx).active_inbuilt_player.clone() {
            player.update(cx, |v, cx| v.handle_escape(window, cx));
            return;
        }
        if self.is_any_text_input_focused(window, cx) && self.mounted_modal.is_none() {
            self.focus_handle.focus(window);
            return;
        }
        let mut closed_something = false;
        self.state.update(cx, |s, cx| {
            if s.text_input_menu.is_some() {
                s.text_input_menu = None;
                closed_something = true;
                cx.notify();
                return;
            }
            if s.context_menu.is_some() {
                s.context_menu = None;
                closed_something = true;
                cx.notify();
                return;
            }
            if s.details_more_menu_open {
                s.details_more_menu_open = false;
                closed_something = true;
                cx.notify();
                return;
            }
            if s.details_season_dropdown_open {
                s.details_season_dropdown_open = false;
                closed_something = true;
                cx.notify();
                return;
            }
            if s.music_view_popover_open {
                s.music_view_popover_open = false;
                closed_something = true;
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
                    if matches!(m, ActiveModal::Settings(_)) {
                        s.dismiss_settings_modal(cx);
                    } else {
                        s.active_modal = None;
                        cx.notify();
                    }
                    closed_something = true;
                    return;
                }
            }
            if s.selected_media_for_details.is_some() {
                s.close_details(cx);
                closed_something = true;
                return;
            }
            if s.music_drill_title.is_some() {
                s.music_drill_title = None;
                s.music_drill_items.clear();
                closed_something = true;
                cx.notify();
                return;
            }
        });
        if closed_something && self.state.read(cx).active_modal.is_none() {
            self.needs_root_focus = true;
        }
    }

    fn handle_root_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let player_open = self.state.read(cx).active_inbuilt_player.is_some();
        if player_open || self.mounted_modal.is_some() || self.is_any_text_input_focused(window, cx)
        {
            return;
        }
        if self.state.read(cx).active_session.is_none() {
            return;
        }
        let mods = ev.keystroke.modifiers;
        if mods.control || mods.alt || mods.platform || mods.function {
            return;
        }

        let key = ev.keystroke.key.as_str();
        let show_details = self.state.read(cx).selected_media_for_details.is_some();
        let active_cat = self.state.read(cx).active_view_category();

        match key {
            "/" => {
                self.state.update(cx, |s, cx| {
                    s.active_modal = Some(ActiveModal::QuickSearch);
                    cx.notify();
                });
                cx.stop_propagation();
            }
            "1" | "2" | "3" | "4" | "5" | "6" => {
                let idx = key.parse::<usize>().unwrap_or(1) - 1;
                self.state.update(cx, |s, cx| {
                    if idx == 0 {
                        s.select_nav_view("home", cx);
                    } else if let Some(view) = s.library_views.get(idx - 1) {
                        let vid = view.id.clone();
                        s.select_nav_view(vid, cx);
                    }
                });
                cx.stop_propagation();
            }
            "backspace" => {
                if show_details {
                    self.state.update(cx, |s, cx| s.close_details(cx));
                    cx.stop_propagation();
                }
            }
            "r" => {
                self.state.update(cx, |s, cx| s.refresh_current_view(cx));
                cx.stop_propagation();
            }
            "p" | "space" => {
                if let Some(it) = self.state.read(cx).current_details_or_hero_item() {
                    self.state.update(cx, |s, cx| {
                        s.play_item(it, None, None, None, true, cx);
                    });
                    cx.stop_propagation();
                }
            }
            "f" => {
                if let Some(it) = self.state.read(cx).current_details_or_hero_item() {
                    self.state.update(cx, |s, cx| s.toggle_favorite(it, cx));
                    cx.stop_propagation();
                }
            }
            "w" => {
                if let Some(it) = self.state.read(cx).current_details_or_hero_item() {
                    self.state.update(cx, |s, cx| s.toggle_watched(it, cx));
                    cx.stop_propagation();
                }
            }
            "i" => {
                if let Some(it) = self.state.read(cx).current_details_or_hero_item() {
                    if crate::ui::components::context_menu::supports_media_info(
                        it.media_type.as_deref(),
                    ) {
                        self.state.update(cx, |s, cx| {
                            s.active_modal = Some(ActiveModal::MediaInfo(it.id));
                            cx.notify();
                        });
                        cx.stop_propagation();
                    }
                }
            }
            "[" | "," => {
                if !show_details && active_cat == ViewCategory::Home {
                    self.state.update(cx, |s, cx| s.hero_prev(cx));
                    cx.stop_propagation();
                }
            }
            "]" | "." => {
                if !show_details && active_cat == ViewCategory::Home {
                    self.state.update(cx, |s, cx| s.hero_next(cx));
                    cx.stop_propagation();
                }
            }
            "left" => {
                if !show_details && active_cat == ViewCategory::Home {
                    self.state.update(cx, |s, cx| s.hero_prev(cx));
                    cx.stop_propagation();
                }
            }
            "right" => {
                if !show_details && active_cat == ViewCategory::Home {
                    self.state.update(cx, |s, cx| s.hero_next(cx));
                    cx.stop_propagation();
                }
            }
            "enter" => {
                if !show_details && active_cat == ViewCategory::Home {
                    if let Some(hero) = self.state.read(cx).current_details_or_hero_item() {
                        self.state.update(cx, |s, cx| s.open_details(hero, cx));
                        cx.stop_propagation();
                    }
                }
            }
            _ => {}
        }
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
        } else if self.needs_root_focus
            || (self.mounted_modal.is_none() && window.focused(cx).is_none())
        {
            self.needs_root_focus = false;
            self.focus_handle.focus(window);
        }

        let nav_key = {
            let st = self.state.read(cx);
            (
                st.active_view_id.clone(),
                st.selected_media_for_details.as_ref().map(|m| m.id.clone()),
            )
        };
        if nav_key != self.last_nav_key {
            self.last_nav_key = nav_key;
            self.smooth_scroll_token = self.smooth_scroll_token.wrapping_add(1);
            self.main_scroll.set_offset(point(px(0.), px(0.)));
            self.cast_scroll.set_offset(point(px(0.), px(0.)));
            transitions::cancel_horizontal_scroll("det-cast-scroll");
            self.needs_root_focus = true;
            self.focus_handle.focus(window);
        }

        let details_ambient_source = {
            let st = self.state.read(cx);
            st.selected_media_for_details.as_ref().map(|item| {
                let primary = if !item.backdrop_url.is_empty() {
                    item.backdrop_url.clone()
                } else {
                    item.poster_url.clone()
                };
                (item.id.clone(), primary, item.poster_url.clone())
            })
        };

        let details_ambient = details_ambient_source.map(|(item_id, bg_uri, fb_uri)| {
            let raw_pal = resolve_backdrop_ambient(
                &self.main_image_cache,
                &bg_uri,
                &fb_uri,
                window,
                cx,
            );
            let target_t = if raw_pal.is_tinted { 1.0 } else { 0.0 };
            let anim_key = format!("det-ambient-{}", item_id);
            transitions::set_target(&anim_key, target_t, 280, window, cx);
            let t = transitions::get_or_init(&anim_key, target_t);
            raw_pal.blend_from_neutral(t)
        });

        let state = self.state.read(cx);
        let win_handle = window.window_handle();
        let need_win_handle = state.main_window_handle != Some(win_handle);
        if need_win_handle {
            self.state.update(cx, |s, _| {
                s.main_window_handle = Some(win_handle);
            });
        }
        let state = self.state.read(cx);
        let vp = window.viewport_size();
        let metrics = DisplayMetrics::compute(
            vp.width.into(),
            vp.height.into(),
            state.home_prefs.ui_scale,
        );
        let show_details = state.selected_media_for_details.is_some();
        let active_cat = state.active_view_category();
        let home_prefs = state.home_prefs.normalized();
        let hero_is_top = home_prefs
            .sections
            .iter()
            .find(|s| s.enabled)
            .map(|s| s.kind == HomeSectionKind::HeroSpotlight)
            .unwrap_or(false)
            && !state.hero_items.is_empty();
        let has_top_backdrop = show_details || (active_cat == ViewCategory::Home && hero_is_top);
        let is_scrolled = f32::from(self.main_scroll.offset().y) < -20.0;
        let desired_nav_alpha = if !has_top_backdrop || is_scrolled {
            1.0
        } else {
            0.0
        };
        transitions::set_target("top-nav-alpha", desired_nav_alpha, 210, window, cx);
        let nav_alpha = transitions::get_or_init("top-nav-alpha", desired_nav_alpha);

        let auth_failed = state.session_auth_failed;
        let toast = state.toast.clone();
        let ctx_menu = state.context_menu.clone();
        let txt_menu = state.text_input_menu.clone();
        let inbuilt_player = state.active_inbuilt_player.clone();
        let entity = self.state.clone();

        let root_bg = details_ambient
            .as_ref()
            .filter(|p| p.is_tinted)
            .map(|p| p.page_deep)
            .unwrap_or_else(colors::canvas);

        image_cache(self.main_image_cache.clone())
            .size_full()
            .child(
                div()
                    .id("crustyfin-root")
                    .relative()
                    .size_full()
                    .bg(root_bg)
                    .font_family(theme::FONT_SANS)
                    .text_color(colors::text_primary())
                    .track_focus(&self.focus_handle)
                    .on_action(cx.listener(Self::on_quick_search))
                    .on_action(cx.listener(Self::on_escape))
                    .on_action(cx.listener(Self::on_toggle_fullscreen))
                    .on_action(cx.listener(Self::on_open_settings))
                    .on_action(cx.listener(Self::on_refresh_view))
                    .on_action(cx.listener(Self::on_go_back))
                    .on_key_down(cx.listener(Self::handle_root_key_down))
                    .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| {
                        this.state.update(cx, |s, cx| {
                            let mut changed = false;
                            if s.details_more_menu_open {
                                s.details_more_menu_open = false;
                                changed = true;
                            }
                            if s.details_season_dropdown_open {
                                s.details_season_dropdown_open = false;
                                changed = true;
                            }
                            if s.music_view_popover_open {
                                s.music_view_popover_open = false;
                                changed = true;
                            }
                            if changed {
                                cx.notify();
                            }
                        });
                    }))
                    // Main Vertical Scroll Container
                    .child(
                        div()
                            .id("main-viewport-scroll")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.main_scroll)
                            .on_scroll_wheel(cx.listener(|this, _, window, cx| {
                                this.smooth_scroll_token = this.smooth_scroll_token.wrapping_add(1);
                                let st_read = this.state.read(cx);
                                if this.mounted_modal.is_some()
                                    || st_read.context_menu.is_some()
                                    || st_read.text_input_menu.is_some()
                                    || st_read.active_inbuilt_player.is_some()
                                {
                                    cx.stop_propagation();
                                    return;
                                }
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
                            let pal = details_ambient.unwrap_or_else(AmbientPagePalette::neutral);
                            return scroll_body.child(render_details_page(
                                state,
                                entity.clone(),
                                &metrics,
                                &pal,
                                &self.details_episode_search_input,
                                &self.cast_scroll,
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
                                    .child({
                                        let reauth_t = transitions::is_hover_animated("reauth-btn");
                                        div()
                                            .id("reauth-btn")
                                            .relative()
                                            .cursor(CursorStyle::PointingHand)
                                            .px(px(22.))
                                            .py(px(10.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(13.))
                                            .font_weight(gpui::FontWeight::EXTRA_BOLD)
                                            .text_color(colors::black())
                                            .on_hover(|hovered, window, cx| {
                                                transitions::set_target(
                                                    "reauth-btn",
                                                    if *hovered { 1.0 } else { 0.0 },
                                                    175,
                                                    window,
                                                    cx,
                                                );
                                            })
                                            .on_click(move |_, _, cx| {
                                                st_reauth.update(cx, |s, cx| {
                                                    s.open_profile_switcher(false, None, cx);
                                                });
                                            })
                                            .child(hover_pill_layer(
                                                reauth_t,
                                                2.0,
                                                radii::pill(),
                                                lerp_hsla(
                                                    colors::white(),
                                                    gpui::rgb(0xF4F4F5).into(),
                                                    reauth_t,
                                                ),
                                                colors::white(),
                                                colors::white(),
                                                0.36,
                                            ))
                                            .child("Switch Profile / Sign In")
                                    }),
                            );
                        }

                        if state.active_session.is_none() && state.is_initializing {
                            return scroll_body.child(
                                crate::ui::components::loading_skeleton::render_home_loading_screen(
                                    state,
                                    &metrics,
                                ),
                            );
                        }

                        match active_cat {
                            ViewCategory::Home => {
                                if (state.is_initializing || state.is_loading_content)
                                    && state.hero_items.is_empty()
                                    && state.continue_watching.is_empty()
                                    && state.recently_added.is_empty()
                                    && state.recently_added_movies.is_empty()
                                    && state.recently_added_shows.is_empty()
                                {
                                    return scroll_body.child(
                                        crate::ui::components::loading_skeleton::render_home_loading_screen(
                                            state,
                                            &metrics,
                                        ),
                                    );
                                }
                                let fg_h = (metrics.hero_height - metrics.s(28.0)).max(metrics.s(460.0));
                                let next_blend_tail = if !state.continue_watching.is_empty() {
                                    metrics.cw_card_h + metrics.s(104.0)
                                } else {
                                    metrics.rec_card_h + metrics.s(90.0)
                                };
                                let backdrop_h = fg_h + next_blend_tail;

                                let mut col = scroll_body
                                    .relative()
                                    .when(!hero_is_top, |d| d.pt(px(metrics.nav_height + metrics.s(16.0))))
                                    .pb(px(metrics.s(56.)))
                                    .flex()
                                    .flex_col();

                                if hero_is_top {
                                    col = col.child(
                                        div()
                                            .id("home-hero-backdrop-layer")
                                            .absolute()
                                            .top_0()
                                            .left_0()
                                            .right_0()
                                            .h(px(backdrop_h))
                                            .child(render_hero_backdrop(state, backdrop_h)),
                                    );
                                }

                                let enabled_sections: Vec<_> =
                                    home_prefs.sections.iter().filter(|s| s.enabled).collect();
                                for (sec_idx, sec) in enabled_sections.into_iter().enumerate() {
                                    let sec_el = match sec.kind {
                                        HomeSectionKind::HeroSpotlight => {
                                            if hero_is_top && sec_idx == 0 {
                                                render_hero_foreground_sized(
                                                    state,
                                                    entity.clone(),
                                                    &metrics,
                                                    fg_h,
                                                )
                                                .into_any_element()
                                            } else {
                                                render_hero_banner(state, entity.clone(), &metrics)
                                                    .into_any_element()
                                            }
                                        }
                                        HomeSectionKind::ContinueWatching => {
                                            render_continue_watching(
                                                state,
                                                entity.clone(),
                                                &self.cw_scroll,
                                                &metrics,
                                            )
                                            .into_any_element()
                                        }
                                        HomeSectionKind::RecentlyAddedMovies => {
                                            render_recently_added_feed(
                                                "Recently Added Movies",
                                                "rec-mov",
                                                &state.recently_added_movies,
                                                entity.clone(),
                                                &self.rec_mov_scroll,
                                                &metrics,
                                            )
                                            .into_any_element()
                                        }
                                        HomeSectionKind::RecentlyAddedShows => {
                                            render_recently_added_feed(
                                                "Recently Added Shows",
                                                "rec-shw",
                                                &state.recently_added_shows,
                                                entity.clone(),
                                                &self.rec_shw_scroll,
                                                &metrics,
                                            )
                                            .into_any_element()
                                        }
                                        HomeSectionKind::RecentlyAddedAll => {
                                            render_recently_added_feed(
                                                "Recently Added",
                                                "rec-all",
                                                &state.recently_added,
                                                entity.clone(),
                                                &self.rec_all_scroll,
                                                &metrics,
                                            )
                                            .into_any_element()
                                        }
                                        HomeSectionKind::NextUpEpisodes => {
                                            render_recently_added_feed(
                                                "Next Up",
                                                "rec-nextup",
                                                &state.next_up_shows,
                                                entity.clone(),
                                                &self.rec_nextup_scroll,
                                                &metrics,
                                            )
                                            .into_any_element()
                                        }
                                    };
                                    let top_pad = if hero_is_top && sec_idx == 0 {
                                        0.0
                                    } else if hero_is_top && sec_idx == 1 {
                                        metrics.s(4.0)
                                    } else if sec_idx == 0 {
                                        0.0
                                    } else {
                                        metrics.section_gap
                                    };
                                    col = col.child(
                                        div()
                                            .w_full()
                                            .relative()
                                            .when(top_pad > 0.0, |d| d.pt(px(top_pad)))
                                            .child(sec_el),
                                    );
                                }
                                col
                            }
                            ViewCategory::Movies => scroll_body.child(render_movies_catalog(
                                state,
                                entity.clone(),
                                &self.movies_search_input,
                                &metrics,
                            )),
                            ViewCategory::TvShows => scroll_body.child(render_shows_catalog(
                                state,
                                entity.clone(),
                                &self.shows_search_input,
                                &metrics,
                            )),
                            ViewCategory::YouTube => scroll_body.child(render_youtube_catalog(
                                state,
                                entity.clone(),
                                &self.youtube_search_input,
                                &metrics,
                            )),
                            ViewCategory::Music => scroll_body.child(render_music_catalog(
                                state,
                                entity.clone(),
                                &self.music_search_input,
                                &metrics,
                            )),
                            ViewCategory::Playlists | ViewCategory::Other => {
                                scroll_body.child(render_playlists_view(
                                    state,
                                    entity.clone(),
                                    &metrics,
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
                        .child(render_top_nav(
                            state,
                            entity.clone(),
                            &metrics,
                            nav_alpha,
                            details_ambient.as_ref(),
                        )),
                )
            })
            // Floating Context Menu
            .when_some(ctx_menu, |root, menu| {
                root.child(render_context_menu(
                    &menu,
                    state,
                    entity.clone(),
                    details_ambient.as_ref(),
                    window,
                ))
            })
            // Inbuilt MPV Player Viewport (covers main browsing UI inside the same app window)
            .when_some(inbuilt_player, |root, player_view| {
                root.child(player_view)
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
                    MountedModal::EditMetadata(m) => m.clone().into_any_element(),
                    MountedModal::MediaInfo(m) => m.clone().into_any_element(),
                })
            })
            // TextInput Right-Click Menu (floats above modals and main canvas)
            .when_some(txt_menu, |root, req| {
                root.child(render_text_input_context_menu(&req, entity.clone(), cx, window))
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
                        .child(t.message)
                        .with_animation(
                            "toast-slide-in",
                            Animation::new(Duration::from_millis(160)).with_easing(gpui::ease_out_quint()),
                            |el, delta| el.opacity(delta),
                        ),
                )
            }),
            )
    }
}

fn resolve_backdrop_ambient(
    cache: &Entity<RetainAllImageCache>,
    primary_uri: &str,
    fallback_uri: &str,
    window: &mut Window,
    cx: &mut gpui::App,
) -> AmbientPagePalette {
    for uri in [primary_uri, fallback_uri] {
        if uri.is_empty() {
            continue;
        }
        if let Some(hit) = theme::get_cached_ambient_palette(uri) {
            return hit;
        }
        let res = Resource::Uri(SharedUri::from(uri.to_string()));
        let loaded = cache.update(cx, |c, cx| c.load(&res, window, cx));
        match loaded {
            Some(Ok(img)) => {
                return theme::extract_and_cache_ambient_palette(uri, &img);
            }
            Some(Err(_)) => continue,
            None => return AmbientPagePalette::neutral(),
        }
    }
    AmbientPagePalette::neutral()
}

fn render_playlists_view(
    state: &CrustyFinState,
    entity: Entity<CrustyFinState>,
    metrics: &DisplayMetrics,
) -> impl IntoElement {
    let cols = metrics.poster_cols;
    let gap = metrics.s(18.0);
    let usable_w = (metrics.vw - metrics.page_pad_x * 2.0).max(720.0);
    let col_h = ((usable_w - (cols as f32 - 1.0) * gap) / cols as f32)
        .max(120.0)
        .round();
    let pad_x = metrics.page_pad_x;
    let top_pad = metrics.nav_height + metrics.s(16.0);
    let title_px = metrics.section_title_px + metrics.s(4.0);
    let card_title_px = metrics.card_title_px;
    let card_sub_px = metrics.card_sub_px;
    let st_ref = entity.clone();

    div()
        .w_full()
        .pt(px(top_pad))
        .pb(px(metrics.s(48.)))
        .px(px(pad_x))
        .flex()
        .flex_col()
        .gap(px(metrics.s(20.)))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(metrics.s(10.)))
                        .child(
                            div()
                                .text_size(px(title_px))
                                .font_weight(gpui::FontWeight::BLACK)
                                .text_color(colors::white())
                                .child("Playlists"),
                        )
                        .child(
                            div()
                                .text_size(px(metrics.s(13.)))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(colors::text_muted())
                                .child(format!("{} items", state.playlists_catalog.len())),
                        ),
                )
                .child({
                    let ref_t = transitions::is_hover_animated("playlists-refresh-btn");
                    div()
                        .id("playlists-refresh-btn")
                        .relative()
                        .cursor(CursorStyle::PointingHand)
                        .size(px(metrics.s(36.)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_hover(|hovered, window, cx| {
                            transitions::set_target(
                                "playlists-refresh-btn",
                                if *hovered { 1.0 } else { 0.0 },
                                175,
                                window,
                                cx,
                            );
                        })
                        .on_click(move |_, _, cx| {
                            st_ref.update(cx, |s, cx| s.load_playlists_catalog(cx));
                        })
                        .child(hover_pill_layer(
                            ref_t,
                            1.5 * metrics.scale,
                            radii::pill(),
                            lerp_hsla(colors::surface(), colors::pill_hover(), ref_t),
                            lerp_hsla(
                                colors::border_subtle(),
                                colors::border_strong(),
                                ref_t,
                            ),
                            colors::white(),
                            0.24,
                        ))
                        .child(icon(
                            IconName::RefreshCw,
                            metrics.s(14.),
                            lerp_hsla(colors::text_secondary(), colors::white(), ref_t),
                        ))
                }),
        )
        .map(|col| {
            if state.playlists_loading {
                col.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(16.0 * metrics.scale))
                        .child(
                            div().flex().items_center().child(
                                crate::ui::components::loading_skeleton::status_loading_pill(
                                    "pl-sync-pill",
                                    "Loading Playlists...".to_string(),
                                    metrics.scale,
                                ),
                            ),
                        )
                        .child(
                            crate::ui::components::loading_skeleton::render_poster_grid_skeleton(
                                "pl-skel", metrics, 2,
                            ),
                        ),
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
                        .gap(px(gap))
                        .children(state.playlists_catalog.iter().map(|pl| {
                            render_poster_card_scaled(
                                pl,
                                "pl-view",
                                None,
                                col_h,
                                card_title_px,
                                card_sub_px,
                                metrics.scale,
                                entity.clone(),
                            )
                        })),
                )
            }
        })
}

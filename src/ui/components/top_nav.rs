use gpui::{
    CursorStyle, Entity, Hsla, IntoElement, MouseButton, SharedString, div, prelude::*, px,
};

use crate::backend::normalizer::build_user_avatar_url;
use crate::ui::app_state::{ActiveModal, CrustyFinState, ViewCategory, classify_library};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{
    self, AmbientPagePalette, DisplayMetrics, colors, hover_pill_layer, lerp_hsla, radii,
    with_alpha,
};
use crate::ui::transitions;
use crate::ui::widgets::cover_image::circle_avatar_img;

pub fn render_top_nav(
    state: &CrustyFinState,
    entity: Entity<CrustyFinState>,
    metrics: &DisplayMetrics,
    nav_alpha: f32,
    ambient: Option<&AmbientPagePalette>,
) -> impl IntoElement {
    let show_back = state.selected_media_for_details.is_some();
    let active_view_id = state.active_view_id.clone();
    let scale = metrics.scale;
    let compact = metrics.vw < 1120.0;
    let pill_h = metrics.nav_pill_h;
    let nav_h = metrics.nav_height;
    let pad_x = if compact {
        metrics.s(16.0)
    } else {
        metrics.page_pad_x
    };
    let font_sz = metrics.s(if compact { 12.0 } else { 13.0 });

    let header_bg: Hsla = if let Some(pal) = ambient.filter(|p| p.is_tinted) {
        lerp_hsla(with_alpha(pal.nav_scrolled, 0.0), pal.nav_scrolled, nav_alpha)
    } else {
        lerp_hsla(
            gpui::rgba(0x0D0D0F00).into(),
            gpui::rgba(0x0D0D0FEC).into(),
            nav_alpha,
        )
    };
    let border_col: Hsla = lerp_hsla(
        gpui::rgba(0xFFFFFF00).into(),
        colors::border_faint(),
        nav_alpha,
    );

    let server_name = state.active_server_display_label();

    let username = state
        .active_session
        .as_ref()
        .map(|s| s.username.clone())
        .unwrap_or_else(|| "Profiles".to_string());

    let avatar_url = state.active_session.as_ref().and_then(|s| {
        build_user_avatar_url(&s.server_url, &s.user_id, s.primary_image_tag.as_deref())
    });
    let avatar_initial = username
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "U".to_string());

    let online_dot = if state.server_online {
        colors::emerald_light()
    } else {
        colors::red_light()
    };

    div()
        .id("top-nav-bar")
        .occlude()
        .w_full()
        .h(px(nav_h))
        .px(px(pad_x))
        .bg(header_bg)
        .border_b_1()
        .border_color(border_col)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
        .flex()
        .items_center()
        .justify_between()
        .gap(px(metrics.s(12.)))
        .child(
            // Left navigation pills
            div()
                .id("nav-links-scroll")
                .flex_1()
                .min_w_0()
                .overflow_x_scroll()
                .flex()
                .items_center()
                .gap(px(metrics.s(if compact { 5. } else { 8. })))
                .when(show_back, |this| {
                    let st = entity.clone();
                    let back_t = transitions::is_hover_animated("nav-back-btn");
                    this.child(
                        div()
                            .id("nav-back-btn")
                            .relative()
                            .flex_shrink_0()
                            .cursor(CursorStyle::PointingHand)
                            .h(px(pill_h))
                            .px(px(metrics.s(if compact { 10. } else { 14. })))
                            .flex()
                            .items_center()
                            .gap(px(metrics.s(6.)))
                            .text_size(px(font_sz))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(colors::white())
                            .on_hover(|hovered, window, cx| {
                                transitions::set_target(
                                    "nav-back-btn",
                                    if *hovered { 1.0 } else { 0.0 },
                                    175,
                                    window,
                                    cx,
                                );
                            })
                            .on_click(move |_, _, cx| {
                                st.update(cx, |s, cx| s.close_details(cx));
                            })
                            .child(hover_pill_layer(
                                back_t,
                                1.5 * scale,
                                radii::pill(),
                                lerp_hsla(
                                    gpui::rgba(0xFFFFFF18).into(),
                                    gpui::rgba(0xFFFFFF30).into(),
                                    back_t,
                                ),
                                lerp_hsla(
                                    colors::border_medium(),
                                    colors::border_strong(),
                                    back_t,
                                ),
                                colors::white(),
                                0.24,
                            ))
                            .child(icon(IconName::ArrowLeft, metrics.s(14.), colors::white()))
                            .child("Back"),
                    )
                })
                .child({
                    let active = !show_back && active_view_id == "home";
                    let st = entity.clone();
                    nav_pill(
                        "nav-home",
                        IconName::Home,
                        "Home",
                        active,
                        pill_h,
                        font_sz,
                        scale,
                        compact,
                        move |cx| {
                            st.update(cx, |s, cx| s.select_nav_view("home", cx));
                        },
                    )
                })
                .children(state.library_views.iter().map(|view| {
                    let vid = view.id.clone();
                    let label = view.name.clone();
                    let pill_id_str = format!("nav-lib-{}", vid);
                    let active = !show_back && active_view_id == vid;
                    let ic = match classify_library(view) {
                        ViewCategory::Movies => IconName::Film,
                        ViewCategory::TvShows => IconName::Tv,
                        ViewCategory::YouTube => IconName::Video,
                        ViewCategory::Music => IconName::Music,
                        _ => IconName::Layers,
                    };
                    let st = entity.clone();
                    nav_pill(
                        SharedString::from(pill_id_str),
                        ic,
                        label,
                        active,
                        pill_h,
                        font_sz,
                        scale,
                        compact,
                        move |cx| {
                            st.update(cx, |s, cx| s.select_nav_view(vid.clone(), cx));
                        },
                    )
                })),
        )
        .child(
            // Right utility bar
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(metrics.s(if compact { 6. } else { 10. })))
                .when_some(state.active_pip_session.clone(), |row, pip_sess| {
                    let st = entity.clone();
                    let pip_t = transitions::is_hover_animated("nav-pip-restore-btn");
                    row.child(
                        div()
                            .id("nav-pip-restore-btn")
                            .relative()
                            .cursor(CursorStyle::PointingHand)
                            .h(px(pill_h))
                            .px(px(metrics.s(13.)))
                            .flex()
                            .items_center()
                            .gap(px(metrics.s(7.)))
                            .text_size(px(metrics.s(12.)))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(colors::white())
                            .on_hover(|hovered, window, cx| {
                                transitions::set_target(
                                    "nav-pip-restore-btn",
                                    if *hovered { 1.0 } else { 0.0 },
                                    175,
                                    window,
                                    cx,
                                );
                            })
                            .on_click(move |_, _, cx| {
                                st.update(cx, |s, cx| {
                                    s.activate_inbuilt_session(pip_sess.clone(), cx);
                                });
                            })
                            .child(hover_pill_layer(
                                pip_t,
                                1.5 * scale,
                                radii::pill(),
                                lerp_hsla(colors::nav_pill_bg(), colors::pill_hover(), pip_t),
                                lerp_hsla(colors::border_medium(), colors::border_strong(), pip_t),
                                colors::white(),
                                0.22,
                            ))
                            .child(icon(IconName::Pip, metrics.s(13.), colors::white()))
                            .child(
                                div()
                                    .max_w(px(metrics.s(150.)))
                                    .truncate()
                                    .child("Resume Full Player"),
                            ),
                    )
                })
                .child({
                    let st = entity.clone();
                    let s_hover = transitions::is_hover_animated("nav-search-btn");
                    div()
                        .id("nav-search-btn")
                        .relative()
                        .cursor(CursorStyle::PointingHand)
                        .h(px(pill_h))
                        .px(px(metrics.s(if compact { 10. } else { 14. })))
                        .flex()
                        .items_center()
                        .gap(px(metrics.s(if compact { 6. } else { 8. })))
                        .text_size(px(metrics.s(12.)))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(lerp_hsla(colors::text_secondary(), colors::white(), s_hover))
                        .on_hover(|hovered, window, cx| {
                            transitions::set_target(
                                "nav-search-btn",
                                if *hovered { 1.0 } else { 0.0 },
                                175,
                                window,
                                cx,
                            );
                        })
                        .on_click(move |_, _, cx| {
                            st.update(cx, |s, cx| {
                                s.active_modal = Some(ActiveModal::QuickSearch);
                                cx.notify();
                            });
                        })
                        .child(hover_pill_layer(
                            s_hover,
                            1.5 * scale,
                            radii::pill(),
                            lerp_hsla(colors::nav_pill_bg(), colors::pill_hover(), s_hover),
                            lerp_hsla(
                                colors::border_subtle(),
                                colors::border_strong(),
                                s_hover,
                            ),
                            colors::white(),
                            0.22,
                        ))
                        .child(icon(
                            IconName::Search,
                            metrics.s(13.),
                            lerp_hsla(colors::text_muted(), colors::white(), s_hover),
                        ))
                        .child("Search")
                        .when(!compact, |this| {
                            this.child(
                                div()
                                    .px(px(metrics.s(6.)))
                                    .py(px(metrics.s(1.5)))
                                    .rounded(px(metrics.s(5.)))
                                    .bg(gpui::rgba(0xFFFFFF10))
                                    .border_1()
                                    .border_color(colors::border_subtle())
                                    .font_family(theme::FONT_MONO)
                                    .text_size(px(metrics.s(10.)))
                                    .text_color(colors::text_muted())
                                    .child("Ctrl+K"),
                            )
                        })
                })
                .child({
                    let st = entity.clone();
                    let srv_hover = transitions::is_hover_animated("nav-server-btn");
                    div()
                        .id("nav-server-btn")
                        .relative()
                        .cursor(CursorStyle::PointingHand)
                        .h(px(pill_h))
                        .px(px(metrics.s(if compact { 10. } else { 13. })))
                        .flex()
                        .items_center()
                        .gap(px(metrics.s(if compact { 5. } else { 7. })))
                        .text_size(px(metrics.s(12.)))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(lerp_hsla(
                            colors::text_secondary(),
                            colors::white(),
                            srv_hover,
                        ))
                        .on_hover(|hovered, window, cx| {
                            transitions::set_target(
                                "nav-server-btn",
                                if *hovered { 1.0 } else { 0.0 },
                                175,
                                window,
                                cx,
                            );
                        })
                        .on_click(move |_, _, cx| {
                            st.update(cx, |s, cx| {
                                s.active_modal = Some(ActiveModal::ServerDashboard);
                                cx.notify();
                            });
                        })
                        .child(hover_pill_layer(
                            srv_hover,
                            1.5 * scale,
                            radii::pill(),
                            lerp_hsla(colors::nav_pill_bg(), colors::pill_hover(), srv_hover),
                            lerp_hsla(
                                colors::border_subtle(),
                                colors::border_strong(),
                                srv_hover,
                            ),
                            colors::white(),
                            0.22,
                        ))
                        .child(icon(
                            IconName::Server,
                            metrics.s(13.),
                            lerp_hsla(colors::text_muted(), colors::white(), srv_hover),
                        ))
                        .child(div().max_w(px(metrics.s(if compact { 88. } else { 210. }))).truncate().child(server_name))
                        .child(div().size(px(metrics.s(7.))).rounded(radii::pill()).bg(online_dot))
                })
                .child({
                    let st = entity.clone();
                    let p_hover = transitions::is_hover_animated("nav-profile-btn");
                    div()
                        .id("nav-profile-btn")
                        .relative()
                        .cursor(CursorStyle::PointingHand)
                        .h(px(pill_h))
                        .pl(px(metrics.s(5.)))
                        .pr(px(metrics.s(if compact { 9. } else { 13. })))
                        .flex()
                        .items_center()
                        .gap(px(metrics.s(if compact { 6. } else { 8. })))
                        .text_size(px(metrics.s(12.)))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(colors::white())
                        .on_hover(|hovered, window, cx| {
                            transitions::set_target(
                                "nav-profile-btn",
                                if *hovered { 1.0 } else { 0.0 },
                                175,
                                window,
                                cx,
                            );
                        })
                        .on_click(move |_, _, cx| {
                            st.update(cx, |s, cx| {
                                s.open_profile_switcher(false, None, cx);
                            });
                        })
                        .child(hover_pill_layer(
                            p_hover,
                            1.5 * scale,
                            radii::pill(),
                            lerp_hsla(colors::nav_pill_bg(), colors::pill_hover(), p_hover),
                            lerp_hsla(
                                colors::border_subtle(),
                                colors::border_strong(),
                                p_hover,
                            ),
                            colors::white(),
                            0.22,
                        ))
                        .child(
                            div()
                                .relative()
                                .size(px(metrics.s(24.)))
                                .rounded(radii::pill())
                                .bg(gpui::rgba(0xFFFFFF18))
                                .border_1()
                                .border_color(colors::border_medium())
                                .overflow_hidden()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(metrics.s(11.)))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(colors::white())
                                .map(|el| {
                                    if let Some(url) = avatar_url.clone() {
                                        let init = avatar_initial.clone();
                                        el.child(
                                            circle_avatar_img("nav-user-avatar", url).with_fallback(
                                                move || {
                                                    div()
                                                        .size_full()
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .child(init.clone())
                                                        .into_any_element()
                                                },
                                            ),
                                        )
                                    } else {
                                        el.child(avatar_initial)
                                    }
                                }),
                        )
                        .child(div().max_w(px(metrics.s(if compact { 70. } else { 110. }))).truncate().child(username))
                })
                .child({
                    let st = entity;
                    let st_hover = transitions::is_hover_animated("nav-settings-btn");
                    div()
                        .id("nav-settings-btn")
                        .relative()
                        .cursor(CursorStyle::PointingHand)
                        .size(px(pill_h))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_hover(|hovered, window, cx| {
                            transitions::set_target(
                                "nav-settings-btn",
                                if *hovered { 1.0 } else { 0.0 },
                                175,
                                window,
                                cx,
                            );
                        })
                        .on_click(move |_, _, cx| {
                            st.update(cx, |s, cx| {
                                s.active_modal =
                                    Some(ActiveModal::Settings(crate::ui::app_state::SettingsTab::Servers));
                                cx.notify();
                            });
                        })
                        .child(hover_pill_layer(
                            st_hover,
                            1.5 * scale,
                            radii::pill(),
                            lerp_hsla(colors::nav_pill_bg(), colors::pill_hover(), st_hover),
                            lerp_hsla(
                                colors::border_subtle(),
                                colors::border_strong(),
                                st_hover,
                            ),
                            colors::white(),
                            0.24,
                        ))
                        .child(icon(
                            IconName::Settings,
                            metrics.s(15.),
                            lerp_hsla(colors::text_secondary(), colors::white(), st_hover),
                        ))
                }),
        )
}

fn nav_pill(
    id: impl Into<SharedString>,
    ic: IconName,
    label: impl Into<SharedString>,
    active: bool,
    pill_h: f32,
    font_sz: f32,
    scale: f32,
    compact: bool,
    on_click: impl Fn(&mut gpui::App) + 'static,
) -> impl IntoElement {
    let key: SharedString = id.into();
    let key_hover = key.clone();
    let hover_t = transitions::is_hover_animated(key.as_ref());
    let icon_color = if active {
        colors::black()
    } else {
        lerp_hsla(colors::text_secondary(), colors::white(), hover_t)
    };
    let text_color = if active {
        colors::black()
    } else {
        lerp_hsla(colors::text_secondary(), colors::white(), hover_t)
    };
    let bg = if active {
        colors::white()
    } else {
        lerp_hsla(colors::nav_pill_bg(), gpui::rgba(0xFFFFFF18).into(), hover_t)
    };
    let border = if active {
        colors::white()
    } else {
        lerp_hsla(colors::border_subtle(), colors::border_strong(), hover_t)
    };

    div()
        .id(key)
        .relative()
        .flex_shrink_0()
        .cursor(CursorStyle::PointingHand)
        .h(px(pill_h))
        .px(px((if compact { 9.5 } else { 14.0 } * scale).round()))
        .flex()
        .items_center()
        .gap(px((if compact { 5.0 } else { 7.0 } * scale).round()))
        .text_size(px(font_sz))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(text_color)
        .on_hover(move |hovered, window, cx| {
            transitions::set_target(
                key_hover.as_ref(),
                if *hovered { 1.0 } else { 0.0 },
                175,
                window,
                cx,
            );
        })
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            on_click(cx);
        })
        .child(hover_pill_layer(
            hover_t,
            1.5 * scale,
            radii::pill(),
            bg,
            border,
            colors::white(),
            if active { 0.28 } else { 0.22 },
        ))
        .child(icon(ic, 14.0 * scale, icon_color))
        .child(label.into())
}

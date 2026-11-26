use gpui::{
    CursorStyle, Entity, Hsla, IntoElement, ObjectFit, SharedUri, div, img, prelude::*, px,
};

use crate::backend::normalizer::build_user_avatar_url;
use crate::ui::app_state::{ActiveModal, CrustyFinState, ViewCategory, classify_library};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{self, colors, radii};

pub fn render_top_nav(
    state: &CrustyFinState,
    entity: Entity<CrustyFinState>,
    is_scrolled: bool,
) -> impl IntoElement {
    let show_back = state.selected_media_for_details.is_some();
    let active_view_id = state.active_view_id.clone();

    let header_bg: Hsla = if is_scrolled {
        gpui::rgba(0x0D0D0FE6).into()
    } else {
        colors::nav_header_bg()
    };

    let server_name = state
        .active_session
        .as_ref()
        .and_then(|s| s.server_name.clone())
        .or_else(|| state.saved_servers.first().map(|s| s.name.clone()))
        .unwrap_or_else(|| "Jellyfin".to_string());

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
        .w_full()
        .h(px(68.))
        .px(px(28.))
        .bg(header_bg)
        .border_b_1()
        .border_color(if is_scrolled {
            colors::border_faint()
        } else {
            gpui::rgba(0x00000000).into()
        })
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(
            // Left navigation pills
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .when(show_back, |this| {
                    let st = entity.clone();
                    this.child(
                        div()
                            .id("nav-back-btn")
                            .cursor(CursorStyle::PointingHand)
                            .px(px(14.))
                            .py(px(7.))
                            .rounded(radii::pill())
                            .bg(gpui::rgba(0xFFFFFF18))
                            .hover(|s| s.bg(gpui::rgba(0xFFFFFF2A)))
                            .border_1()
                            .border_color(colors::border_medium())
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(13.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(colors::white())
                            .on_click(move |_, _, cx| {
                                st.update(cx, |s, cx| s.close_details(cx));
                            })
                            .child(icon(IconName::ArrowLeft, 14., colors::white()))
                            .child("Back"),
                    )
                })
                .child({
                    let active = !show_back && active_view_id == "home";
                    let st = entity.clone();
                    nav_pill("nav-home", IconName::Home, "Home", active, move |cx| {
                        st.update(cx, |s, cx| s.select_nav_view("home", cx));
                    })
                })
                .children(state.library_views.iter().map(|view| {
                    let vid = view.id.clone();
                    let label = view.name.clone();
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
                        gpui::SharedString::from(format!("nav-lib-{}", vid)),
                        ic,
                        label,
                        active,
                        move |cx| {
                            st.update(cx, |s, cx| s.select_nav_view(vid.clone(), cx));
                        },
                    )
                })),
        )
        .child(
            // Right utility bar
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child({
                    let st = entity.clone();
                    div()
                        .id("nav-search-btn")
                        .cursor(CursorStyle::PointingHand)
                        .h(px(34.))
                        .px(px(14.))
                        .rounded(radii::pill())
                        .bg(colors::nav_pill_bg())
                        .border_1()
                        .border_color(colors::border_subtle())
                        .hover(|s| s.border_color(colors::border_strong()).bg(colors::surface()))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(12.))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(colors::text_secondary())
                        .on_click(move |_, _, cx| {
                            st.update(cx, |s, cx| {
                                s.active_modal = Some(ActiveModal::QuickSearch);
                                cx.notify();
                            });
                        })
                        .child(icon(IconName::Search, 13., colors::text_muted()))
                        .child("Search")
                        .child(
                            div()
                                .px(px(6.))
                                .py(px(1.5))
                                .rounded(px(5.))
                                .bg(gpui::rgba(0xFFFFFF10))
                                .border_1()
                                .border_color(colors::border_subtle())
                                .font_family(theme::FONT_MONO)
                                .text_size(px(10.))
                                .text_color(colors::text_muted())
                                .child("Ctrl+K"),
                        )
                })
                .child({
                    let st = entity.clone();
                    div()
                        .id("nav-server-btn")
                        .cursor(CursorStyle::PointingHand)
                        .h(px(34.))
                        .px(px(13.))
                        .rounded(radii::pill())
                        .bg(colors::nav_pill_bg())
                        .border_1()
                        .border_color(colors::border_subtle())
                        .hover(|s| s.border_color(colors::border_strong()).bg(colors::surface()))
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .text_size(px(12.))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(colors::text_secondary())
                        .on_click(move |_, _, cx| {
                            st.update(cx, |s, cx| {
                                s.active_modal = Some(ActiveModal::ServerDashboard);
                                cx.notify();
                            });
                        })
                        .child(icon(IconName::Server, 13., colors::text_muted()))
                        .child(div().max_w(px(130.)).truncate().child(server_name))
                        .child(div().size(px(7.)).rounded(radii::pill()).bg(online_dot))
                })
                .child({
                    let st = entity.clone();
                    div()
                        .id("nav-profile-btn")
                        .cursor(CursorStyle::PointingHand)
                        .h(px(34.))
                        .pl(px(5.))
                        .pr(px(13.))
                        .rounded(radii::pill())
                        .bg(colors::nav_pill_bg())
                        .border_1()
                        .border_color(colors::border_subtle())
                        .hover(|s| s.border_color(colors::border_strong()).bg(colors::surface()))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(12.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(colors::white())
                        .on_click(move |_, _, cx| {
                            st.update(cx, |s, cx| {
                                s.active_modal = Some(ActiveModal::ProfileSwitcher {
                                    initial_tab_servers: false,
                                });
                                cx.notify();
                            });
                        })
                        .child(
                            div()
                                .relative()
                                .size(px(24.))
                                .rounded(radii::pill())
                                .bg(gpui::rgba(0xFFFFFF18))
                                .border_1()
                                .border_color(colors::border_medium())
                                .overflow_hidden()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(11.))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(colors::white())
                                .map(|el| {
                                    if let Some(url) = avatar_url.clone() {
                                        let init = avatar_initial.clone();
                                        el.child(
                                            img(SharedUri::from(url))
                                                .size_full()
                                                .rounded(radii::pill())
                                                .object_fit(ObjectFit::Cover)
                                                .with_fallback(move || {
                                                    div()
                                                        .size_full()
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .child(init.clone())
                                                        .into_any_element()
                                                }),
                                        )
                                    } else {
                                        el.child(avatar_initial)
                                    }
                                })
                                .child(
                                    div()
                                        .absolute()
                                        .bottom_0()
                                        .right_0()
                                        .size(px(7.))
                                        .rounded(radii::pill())
                                        .bg(colors::emerald_light())
                                        .border_1()
                                        .border_color(colors::canvas()),
                                ),
                        )
                        .child(div().max_w(px(110.)).truncate().child(username))
                })
                .child({
                    let st = entity;
                    div()
                        .id("nav-settings-btn")
                        .cursor(CursorStyle::PointingHand)
                        .size(px(34.))
                        .rounded(radii::pill())
                        .bg(colors::nav_pill_bg())
                        .border_1()
                        .border_color(colors::border_subtle())
                        .hover(|s| s.border_color(colors::border_strong()).bg(colors::surface()))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(move |_, _, cx| {
                            st.update(cx, |s, cx| {
                                s.active_modal =
                                    Some(ActiveModal::Settings(crate::ui::app_state::SettingsTab::Servers));
                                cx.notify();
                            });
                        })
                        .child(icon(IconName::Settings, 15., colors::text_secondary()))
                }),
        )
}

fn nav_pill(
    id: impl Into<gpui::ElementId>,
    ic: IconName,
    label: impl Into<gpui::SharedString>,
    active: bool,
    on_click: impl Fn(&mut gpui::App) + 'static,
) -> impl IntoElement {
    let icon_color = if active {
        colors::black()
    } else {
        colors::text_secondary()
    };
    let text_color = if active {
        colors::black()
    } else {
        colors::text_secondary()
    };
    let bg = if active {
        colors::white()
    } else {
        colors::nav_pill_bg()
    };
    let border = if active {
        colors::white()
    } else {
        colors::border_subtle()
    };

    div()
        .id(id.into())
        .cursor(CursorStyle::PointingHand)
        .h(px(34.))
        .px(px(14.))
        .rounded(radii::pill())
        .bg(bg)
        .border_1()
        .border_color(border)
        .when(!active, |s| {
            s.hover(|h| {
                h.bg(gpui::rgba(0xFFFFFF18))
                    .border_color(colors::border_strong())
                    .text_color(colors::white())
            })
        })
        .flex()
        .items_center()
        .gap(px(7.))
        .text_size(px(13.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(text_color)
        .on_click(move |_, _, cx| on_click(cx))
        .child(icon(ic, 14., icon_color))
        .child(label.into())
}

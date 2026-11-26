use gpui::{
    CursorStyle, Entity, IntoElement, MouseButton, ObjectFit, ScrollHandle, SharedString,
    SharedUri, div, img, linear_color_stop, linear_gradient, point, prelude::*, px,
};

use crate::ui::app_state::{ContextMenuState, CrustyFinState};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{colors, radii};

pub fn render_continue_watching(
    state: &CrustyFinState,
    entity: Entity<CrustyFinState>,
    scroll_handle: &ScrollHandle,
) -> impl IntoElement {
    if state.continue_watching.is_empty() {
        return div().into_any_element();
    }

    let sh_next = scroll_handle.clone();
    let sh_track = scroll_handle.clone();

    div()
        .w_full()
        .flex_shrink_0()
        .px(px(32.))
        .flex()
        .flex_col()
        .gap(px(14.))
        // Header row
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(18.))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(colors::white())
                        .child("Continue Watching"),
                )
                .child(
                    div()
                        .id("cw-scroll-next")
                        .cursor(CursorStyle::PointingHand)
                        .size(px(28.))
                        .rounded(radii::pill())
                        .bg(colors::pill_surface())
                        .border_1()
                        .border_color(colors::border_subtle())
                        .hover(|s| s.bg(colors::pill_hover()).border_color(colors::border_strong()))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(move |_, _, _| {
                            let cur = sh_next.offset();
                            let next_x = cur.x - px(560.);
                            sh_next.set_offset(point(next_x, cur.y));
                        })
                        .child(icon(IconName::ChevronRight, 14., colors::text_secondary())),
                ),
        )
        // Horizontal 16:9 card strip
        .child(
            div()
                .id("cw-scroll-row")
                .w_full()
                .overflow_x_scroll()
                .track_scroll(&sh_track)
                .pb(px(6.))
                .flex()
                .flex_row()
                .gap(px(16.))
                .children(state.continue_watching.iter().map(|item| {
                    let st_open = entity.clone();
                    let st_play = entity.clone();
                    let st_fav = entity.clone();
                    let st_watch = entity.clone();
                    let st_ctx = entity.clone();
                    let item_open = item.clone();
                    let item_play = item.clone();
                    let item_fav = item.clone();
                    let item_watch = item.clone();
                    let item_ctx = item.clone();

                    let thumb = item
                        .thumb_url
                        .clone()
                        .filter(|u| !u.is_empty())
                        .unwrap_or_else(|| {
                            if !item.backdrop_url.is_empty() {
                                item.backdrop_url.clone()
                            } else {
                                item.poster_url.clone()
                            }
                        });

                    let pos = item.playback_position_seconds.unwrap_or(0).max(0);
                    let total = item
                        .total_duration_seconds
                        .unwrap_or(item.duration_minutes * 60)
                        .max(1);
                    let pct = ((pos as f32 / total as f32) * 100.0).clamp(1.0, 99.0);
                    let rem_mins = ((total - pos).max(0) / 60).max(1);
                    let is_fav = item.is_favorite.unwrap_or(false);
                    let is_played = item.is_played.unwrap_or(false);

                    let subtitle = if let Some(series) = &item.series_title {
                        let sn = item.season_number.unwrap_or(1);
                        let en = item.episode_number.unwrap_or(1);
                        format!("{} • S{:02}E{:02}", series, sn, en)
                    } else if item.year > 0 {
                        format!("{} • {}", item.year, item.resolution)
                    } else {
                        item.resolution.clone()
                    };

                    let grp: SharedString = format!("cw-group-{}", item.id).into();

                    div()
                        .id(SharedString::from(format!("cw-wrap-{}", item.id)))
                        .w(px(328.))
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            div()
                                .id(SharedString::from(format!("cw-card-{}", item.id)))
                                .group(grp.clone())
                                .cursor(CursorStyle::PointingHand)
                                .relative()
                                .w_full()
                                .h(px(184.))
                                .rounded(radii::media_card())
                                .bg(colors::card_placeholder())
                                .border_1()
                                .border_color(colors::border_subtle())
                                .hover(|s| s.border_color(colors::border_strong()))
                                .overflow_hidden()
                                .on_click(move |_, _, cx| {
                                    st_open.update(cx, |s, cx| s.open_details(item_open.clone(), cx));
                                })
                                .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                                    cx.stop_propagation();
                                    let pos = ev.position;
                                    st_ctx.update(cx, |s, cx| {
                                        s.context_menu = Some(ContextMenuState {
                                            item: item_ctx.clone(),
                                            position: pos,
                                        });
                                        cx.notify();
                                    });
                                })
                                .child(
                                    img(SharedUri::from(thumb))
                                        .size_full()
                                        .rounded(radii::media_card())
                                        .object_fit(ObjectFit::Cover),
                                )
                                // Bottom vignette
                                .child(
                                    div()
                                        .absolute()
                                        .bottom_0()
                                        .left_0()
                                        .right_0()
                                        .h(px(70.))
                                        .bg(linear_gradient(
                                            0.0,
                                            linear_color_stop(gpui::rgba(0x0D0D0FE8), 0.0),
                                            linear_color_stop(gpui::rgba(0x0D0D0F00), 1.0),
                                        )),
                                )
                                // Top-right Heart & Check circles
                                .child(
                                    div()
                                        .absolute()
                                        .top(px(10.))
                                        .right(px(10.))
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .id(SharedString::from(format!("cw-fav-{}", item.id)))
                                                .cursor(CursorStyle::PointingHand)
                                                .size(px(26.))
                                                .rounded(radii::pill())
                                                .bg(if is_fav {
                                                    colors::rose_tint()
                                                } else {
                                                    gpui::rgba(0x0000008A).into()
                                                })
                                                .border_1()
                                                .border_color(if is_fav {
                                                    colors::rose_border()
                                                } else {
                                                    colors::border_medium()
                                                })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .on_click(move |_, _, cx| {
                                                    cx.stop_propagation();
                                                    st_fav.update(cx, |s, cx| {
                                                        s.toggle_favorite(item_fav.clone(), cx);
                                                    });
                                                })
                                                .child(icon(
                                                    if is_fav {
                                                        IconName::HeartFilled
                                                    } else {
                                                        IconName::Heart
                                                    },
                                                    12.,
                                                    if is_fav {
                                                        colors::rose()
                                                    } else {
                                                        colors::white()
                                                    },
                                                )),
                                        )
                                        .child(
                                            div()
                                                .id(SharedString::from(format!("cw-watch-{}", item.id)))
                                                .cursor(CursorStyle::PointingHand)
                                                .size(px(26.))
                                                .rounded(radii::pill())
                                                .bg(if is_played {
                                                    colors::emerald_tint()
                                                } else {
                                                    gpui::rgba(0x0000008A).into()
                                                })
                                                .border_1()
                                                .border_color(if is_played {
                                                    colors::emerald_border()
                                                } else {
                                                    colors::border_medium()
                                                })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .on_click(move |_, _, cx| {
                                                    cx.stop_propagation();
                                                    st_watch.update(cx, |s, cx| {
                                                        s.toggle_watched(item_watch.clone(), cx);
                                                    });
                                                })
                                                .child(icon(
                                                    IconName::Check,
                                                    12.,
                                                    if is_played {
                                                        colors::emerald_light()
                                                    } else {
                                                        colors::white()
                                                    },
                                                )),
                                        ),
                                )
                                // Hover Play button
                                .child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .opacity(0.0)
                                        .group_hover(grp, |s| s.opacity(1.0))
                                        .child(
                                            div()
                                                .id(SharedString::from(format!("cw-play-{}", item.id)))
                                                .cursor(CursorStyle::PointingHand)
                                                .size(px(44.))
                                                .rounded(radii::pill())
                                                .bg(colors::white())
                                                .shadow_lg()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .on_click(move |_, _, cx| {
                                                    cx.stop_propagation();
                                                    st_play.update(cx, |s, cx| {
                                                        s.play_item(item_play.clone(), None, None, None, true, cx);
                                                    });
                                                })
                                                .child(icon(IconName::PlayFilled, 17., colors::black())),
                                        ),
                                )
                                // Bottom progress track & remaining minutes
                                .child(
                                    div()
                                        .absolute()
                                        .bottom(px(10.))
                                        .left(px(12.))
                                        .right(px(12.))
                                        .flex()
                                        .flex_col()
                                        .gap(px(5.))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .text_size(px(10.))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(colors::text_secondary())
                                                .child(format!("{}m left", rem_mins))
                                                .child(format!("{:.0}%", pct)),
                                        )
                                        .child(
                                            div()
                                                .w_full()
                                                .h(px(3.))
                                                .rounded(radii::pill())
                                                .bg(gpui::rgba(0xFFFFFF38))
                                                .overflow_hidden()
                                                .child(
                                                    div()
                                                        .h_full()
                                                        .w(gpui::relative(pct / 100.0))
                                                        .rounded(radii::pill())
                                                        .bg(colors::white()),
                                                ),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .px(px(2.))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(colors::text_primary())
                                        .truncate()
                                        .child(item.title.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(colors::text_muted())
                                        .truncate()
                                        .child(subtitle),
                                ),
                        )
                })),
        )
        .into_any_element()
}

#![allow(dead_code)]

use gpui::{
    CursorStyle, Entity, IntoElement, MouseButton, ObjectFit, SharedString, SharedUri, div, img,
    linear_color_stop, linear_gradient, prelude::*, px,
};

use crate::backend::models::MediaItem;
use crate::ui::app_state::{ContextMenuState, CrustyFinState};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{colors, radii};

pub fn render_poster_card(
    item: &MediaItem,
    id_prefix: &str,
    fixed_width: Option<f32>,
    card_height: f32,
    entity: Entity<CrustyFinState>,
) -> impl IntoElement {
    let item_id = item.id.clone();
    let title = item.title.clone();
    let poster_url = item.poster_url.clone();
    let is_fav = item.is_favorite.unwrap_or(false);
    let is_played = item.is_played.unwrap_or(false);
    let genre = item.genres.first().cloned().unwrap_or_default();
    let score_opt = item.community_rating;
    let year = item.year;
    let resolution = item.resolution.clone();
    let group_name: SharedString = format!("poster-card-{}-{}", id_prefix, item_id).into();

    let item_for_details = item.clone();
    let item_for_play = item.clone();
    let item_for_fav = item.clone();
    let item_for_watch = item.clone();
    let item_for_ctx = item.clone();
    let st_play = entity.clone();
    let st_fav = entity.clone();
    let st_watch = entity.clone();
    let st_ctx = entity.clone();
    let st_open = entity;

    div()
        .id(SharedString::from(format!("{}-wrap-{}", id_prefix, item_id)))
        .when_some(fixed_width, |d, w| d.w(px(w)).flex_shrink_0())
        .when(fixed_width.is_none(), |d| d.w_full())
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .id(SharedString::from(format!("{}-card-{}", id_prefix, item_id)))
                .group(group_name.clone())
                .cursor(CursorStyle::PointingHand)
                .relative()
                .w_full()
                .h(px(card_height))
                .rounded(radii::media_card())
                .bg(colors::card_placeholder())
                .border_1()
                .border_color(colors::border_subtle())
                .hover(|s| s.border_color(colors::border_strong()))
                .overflow_hidden()
                .on_click(move |_, _, cx| {
                    st_open.update(cx, |s, cx| s.open_details(item_for_details.clone(), cx));
                })
                .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                    cx.stop_propagation();
                    let pos = ev.position;
                    st_ctx.update(cx, |s, cx| {
                        s.context_menu = Some(ContextMenuState {
                            item: item_for_ctx.clone(),
                            position: pos,
                        });
                        cx.notify();
                    });
                })
                .when(!poster_url.is_empty(), |d| {
                    d.child(
                        img(SharedUri::from(poster_url.clone()))
                            .size_full()
                            .rounded(radii::media_card())
                            .object_fit(ObjectFit::Cover),
                    )
                })
                .when(poster_url.is_empty(), |d| {
                    d.child(
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .p(px(12.))
                            .text_size(px(12.))
                            .text_color(colors::text_subtle())
                            .child(title.clone()),
                    )
                })
                // Bottom gradient overlay
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(72.))
                        .bg(linear_gradient(
                            0.0,
                            linear_color_stop(gpui::rgba(0x0D0D0FE8), 0.0),
                            linear_color_stop(gpui::rgba(0x0D0D0F00), 1.0),
                        )),
                )
                // Top-right Favorite & Watched circles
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
                                .id(SharedString::from(format!("{}-fav-{}", id_prefix, item_id)))
                                .cursor(CursorStyle::PointingHand)
                                .size(px(26.))
                                .rounded(radii::pill())
                                .bg(if is_fav {
                                    colors::rose_tint()
                                } else {
                                    gpui::rgba(0x00000088).into()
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
                                        s.toggle_favorite(item_for_fav.clone(), cx);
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
                                .id(SharedString::from(format!("{}-watch-{}", id_prefix, item_id)))
                                .cursor(CursorStyle::PointingHand)
                                .size(px(26.))
                                .rounded(radii::pill())
                                .bg(if is_played {
                                    colors::emerald_tint()
                                } else {
                                    gpui::rgba(0x00000088).into()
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
                                        s.toggle_watched(item_for_watch.clone(), cx);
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
                // Hover centered Play circle
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .opacity(0.0)
                        .group_hover(group_name, |s| s.opacity(1.0))
                        .child(
                            div()
                                .id(SharedString::from(format!("{}-play-{}", id_prefix, item_id)))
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
                                        s.play_item(item_for_play.clone(), None, None, None, true, cx);
                                    });
                                })
                                .child(icon(IconName::PlayFilled, 17., colors::black())),
                        ),
                )
                // Bottom inside text: Genre • ★ score
                .when(!genre.is_empty() || score_opt.is_some(), |d| {
                    d.child(
                        div()
                            .absolute()
                            .bottom(px(10.))
                            .left(px(12.))
                            .right(px(12.))
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .text_size(px(11.))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(colors::text_secondary())
                            .when(!genre.is_empty(), |r| {
                                r.child(div().truncate().child(genre.clone()))
                            })
                            .when(!genre.is_empty() && score_opt.is_some(), |r| {
                                r.child("•")
                            })
                            .when_some(score_opt, |r, s| {
                                r.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(3.))
                                        .child(icon(IconName::StarFilled, 10., colors::amber_light()))
                                        .child(format!("{:.1}", s)),
                                )
                            }),
                    )
                }),
        )
        // Below card: Title + Year • Resolution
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
                        .child(title),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(11.))
                        .text_color(colors::text_muted())
                        .when(year > 0, |r| r.child(year.to_string()))
                        .when(year > 0 && !resolution.is_empty(), |r| r.child("•"))
                        .when(!resolution.is_empty(), |r| r.child(resolution)),
                ),
        )
}

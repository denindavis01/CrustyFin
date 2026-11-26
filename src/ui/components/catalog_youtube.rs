use gpui::{
    CursorStyle, Entity, IntoElement, MouseButton, ObjectFit, SharedString, SharedUri, Window,
    div, img, linear_color_stop, linear_gradient, prelude::*, px,
};

use crate::ui::app_state::{ContextMenuState, CrustyFinState};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{colors, format_duration_colon, radii};
use crate::ui::widgets::text_input::TextInput;

pub fn render_youtube_catalog(
    state: &CrustyFinState,
    entity: Entity<CrustyFinState>,
    search_input: &Entity<TextInput>,
    window: &Window,
) -> impl IntoElement {
    let q = state.youtube_search.trim().to_lowercase();
    let filtered: Vec<_> = state
        .youtube_catalog
        .iter()
        .filter(|m| q.is_empty() || m.title.to_lowercase().contains(&q))
        .cloned()
        .collect();

    let vw: f32 = window.viewport_size().width.into();
    let cols = ((vw - 64.0) / 340.0).floor().clamp(2.0, 5.0) as u16;
    let wide_h = ((vw - 64.0 - (cols as f32 - 1.0) * 18.0) / cols as f32).max(200.0) * (9.0 / 16.0);

    div()
        .w_full()
        .pt(px(84.))
        .pb(px(48.))
        .px(px(32.))
        .flex()
        .flex_col()
        .gap(px(22.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(icon(IconName::Video, 24., colors::red()))
                        .child(
                            div()
                                .text_size(px(26.))
                                .font_weight(gpui::FontWeight::BLACK)
                                .text_color(colors::white())
                                .child("YouTube Archive"),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(colors::text_muted())
                                .child(format!("{} videos", filtered.len())),
                        ),
                )
                .child(
                    div()
                        .w(px(260.))
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(radii::pill())
                        .bg(colors::surface())
                        .border_1()
                        .border_color(colors::border_subtle())
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(icon(IconName::Search, 14., colors::text_muted()))
                        .child(div().flex_1().h(px(22.)).child(search_input.clone())),
                ),
        )
        .map(|col| {
            if filtered.is_empty() {
                col.child(
                    div()
                        .py(px(72.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(8.))
                        .child(icon(IconName::Video, 32., colors::text_subtle()))
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(colors::text_secondary())
                                .child("No YouTube videos found"),
                        ),
                )
            } else {
                col.child(
                    div()
                        .grid()
                        .grid_cols(cols)
                        .gap(px(18.))
                        .children(filtered.into_iter().map(|vid| {
                            let st_open = entity.clone();
                            let st_play = entity.clone();
                            let st_fav = entity.clone();
                            let st_watch = entity.clone();
                            let st_ctx = entity.clone();
                            let vid_open = vid.clone();
                            let vid_play = vid.clone();
                            let vid_fav = vid.clone();
                            let vid_watch = vid.clone();
                            let vid_ctx = vid.clone();

                            let thumb = vid
                                .thumb_url
                                .clone()
                                .filter(|u| !u.is_empty())
                                .or_else(|| {
                                    (!vid.backdrop_url.is_empty())
                                        .then(|| vid.backdrop_url.clone())
                                })
                                .unwrap_or_else(|| vid.poster_url.clone());
                            let fallback_thumb = vid.poster_url.clone();
                            let yt_img_id = SharedString::from(format!("yt-img-{}", vid.id));
                            let is_fav = vid.is_favorite.unwrap_or(false);
                            let is_played = vid.is_played.unwrap_or(false);
                            let dur_str = format_duration_colon(
                                vid.total_duration_seconds
                                    .unwrap_or(vid.duration_minutes * 60),
                            );
                            let grp: SharedString = format!("yt-grp-{}", vid.id).into();

                            div()
                                .id(SharedString::from(format!("yt-wrap-{}", vid.id)))
                                .flex()
                                .flex_col()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .id(SharedString::from(format!("yt-card-{}", vid.id)))
                                        .group(grp.clone())
                                        .cursor(CursorStyle::PointingHand)
                                        .relative()
                                        .w_full()
                                        .h(px(wide_h))
                                        .rounded(radii::media_card())
                                        .bg(colors::card_placeholder())
                                        .border_1()
                                        .border_color(colors::border_subtle())
                                        .hover(|s| s.border_color(colors::border_strong()))
                                        .overflow_hidden()
                                        .on_click(move |_, _, cx| {
                                            st_open.update(cx, |s, cx| s.open_details(vid_open.clone(), cx));
                                        })
                                        .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                                            cx.stop_propagation();
                                            let pos = ev.position;
                                            st_ctx.update(cx, |s, cx| {
                                                s.context_menu = Some(ContextMenuState {
                                                    item: vid_ctx.clone(),
                                                    position: pos,
                                                });
                                                cx.notify();
                                            });
                                        })
                                        .child(
                                            img(SharedUri::from(thumb))
                                                .id(yt_img_id)
                                                .size_full()
                                                .rounded(radii::media_card())
                                                .object_fit(ObjectFit::Cover)
                                                .with_fallback(move || {
                                                    img(SharedUri::from(fallback_thumb.clone()))
                                                        .size_full()
                                                        .rounded(radii::media_card())
                                                        .object_fit(ObjectFit::Cover)
                                                        .into_any_element()
                                                }),
                                        )
                                        .child(
                                            div()
                                                .absolute()
                                                .bottom_0()
                                                .left_0()
                                                .right_0()
                                                .h(px(64.))
                                                .bg(linear_gradient(
                                                    0.0,
                                                    linear_color_stop(gpui::rgba(0x0D0D0FE8), 0.0),
                                                    linear_color_stop(gpui::rgba(0x0D0D0F00), 1.0),
                                                )),
                                        )
                                        .child(
                                            div()
                                                .absolute()
                                                .top(px(10.))
                                                .left(px(10.))
                                                .px(px(8.))
                                                .py(px(3.))
                                                .rounded(radii::pill())
                                                .bg(colors::cream_badge())
                                                .text_size(px(10.))
                                                .font_weight(gpui::FontWeight::EXTRA_BOLD)
                                                .text_color(colors::black())
                                                .child("YouTube"),
                                        )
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
                                                        .id(SharedString::from(format!("yt-fav-{}", vid.id)))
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
                                                                s.toggle_favorite(vid_fav.clone(), cx);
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
                                                        .id(SharedString::from(format!("yt-watch-{}", vid.id)))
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
                                                                s.toggle_watched(vid_watch.clone(), cx);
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
                                        .child(
                                            div()
                                                .absolute()
                                                .bottom(px(10.))
                                                .right(px(10.))
                                                .px(px(7.))
                                                .py(px(2.))
                                                .rounded(px(5.))
                                                .bg(gpui::rgba(0x000000B3))
                                                .font_family(crate::ui::theme::FONT_MONO)
                                                .text_size(px(10.))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(colors::white())
                                                .child(dur_str),
                                        )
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
                                                        .id(SharedString::from(format!("yt-play-{}", vid.id)))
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
                                                                s.play_item(vid_play.clone(), None, None, None, true, cx);
                                                            });
                                                        })
                                                        .child(icon(IconName::PlayFilled, 17., colors::black())),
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
                                                .text_color(colors::white())
                                                .truncate()
                                                .child(vid.title),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(colors::text_muted())
                                                .child("YouTube Video"),
                                        ),
                                )
                        })),
                )
            }
        })
}

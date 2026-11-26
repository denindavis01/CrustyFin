use gpui::{
    CursorStyle, Entity, IntoElement, ObjectFit, SharedString, SharedUri, div, img,
    linear_color_stop, linear_gradient, prelude::*, px,
};

use crate::ui::app_state::CrustyFinState;
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{colors, format_runtime_hm, radii};

pub fn render_hero_banner(
    state: &CrustyFinState,
    entity: Entity<CrustyFinState>,
) -> impl IntoElement {
    let items = &state.hero_items;
    if items.is_empty() {
        if state.active_session.is_none() {
            return div().into_any_element();
        }
        return div()
            .w_full()
            .h(px(320.))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(colors::text_muted())
                    .child(if state.is_loading_content {
                        "Loading featured showcase..."
                    } else {
                        "No spotlight titles available"
                    }),
            )
            .into_any_element();
    }

    let idx = state.hero_index % items.len();
    let item = &items[idx];
    let item_clone_play = item.clone();
    let item_clone_details = item.clone();
    let item_clone_watch = item.clone();
    let item_clone_fav = item.clone();

    let is_episode = item
        .media_type
        .as_deref()
        .map(|t| t.eq_ignore_ascii_case("Episode"))
        .unwrap_or(false);
    let is_series = item
        .media_type
        .as_deref()
        .map(|t| t.eq_ignore_ascii_case("Series"))
        .unwrap_or(false);

    let eyebrow = if is_episode {
        let sn = item.season_number.unwrap_or(1);
        let en = item.episode_number.unwrap_or(1);
        let series = item.series_title.as_deref().unwrap_or("SERIES");
        Some(format!("{} • S{:02} E{:02}", series.to_uppercase(), sn, en))
    } else if is_series {
        Some("FEATURED SERIES".to_string())
    } else {
        Some("FEATURED FILM".to_string())
    };

    let mut meta_parts: Vec<String> = Vec::new();
    if is_series || is_episode {
        meta_parts.push("TV Series".to_string());
    } else {
        meta_parts.push("Movie".to_string());
    }
    if let Some(g) = item.genres.first() {
        meta_parts.push(g.clone());
    }
    let dur = format_runtime_hm(item.duration_minutes);
    if !dur.is_empty() {
        meta_parts.push(dur);
    }
    if item.year > 0 {
        meta_parts.push(item.year.to_string());
    }
    let meta_line = meta_parts.join("  •  ");

    let is_played = item.is_played.unwrap_or(false);
    let is_fav = item.is_favorite.unwrap_or(false);
    let total_slides = items.len();
    let st_hover_in = entity.clone();
    let st_prev = entity.clone();
    let st_next = entity.clone();
    let st_play = entity.clone();
    let st_details = entity.clone();
    let st_watch = entity.clone();
    let st_fav = entity.clone();

    div()
        .id("hero-spotlight")
        .relative()
        .w_full()
        .h(px(620.))
        .flex_shrink_0()
        .overflow_hidden()
        .on_hover(move |hovered, _, cx| {
            st_hover_in.update(cx, |s, _| s.hero_hovered = *hovered);
        })
        // Full-bleed Backdrop image
        .child({
            let bg_uri = if !item.backdrop_url.is_empty() {
                item.backdrop_url.clone()
            } else {
                item.poster_url.clone()
            };
            let bg_fallback = item.poster_url.clone();
            img(SharedUri::from(bg_uri))
                .id(SharedString::from(format!("hero-bg-{}", item.id)))
                .size_full()
                .object_fit(ObjectFit::Cover)
                .with_fallback(move || {
                    img(SharedUri::from(bg_fallback.clone()))
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .into_any_element()
                })
        })
        // Top dark scrim for top nav readability
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(140.))
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(gpui::rgba(0x0D0D0FB8), 0.0),
                    linear_color_stop(gpui::rgba(0x0D0D0F00), 1.0),
                )),
        )
        // Side vignette
        .child(
            div()
                .absolute()
                .inset_0()
                .bg(linear_gradient(
                    90.0,
                    linear_color_stop(gpui::rgba(0x0D0D0F66), 0.0),
                    linear_color_stop(gpui::rgba(0x0D0D0F00), 0.35),
                )),
        )
        // Bottom vignette melting into #0D0D0F
        .child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .h(px(420.))
                .bg(linear_gradient(
                    0.0,
                    linear_color_stop(gpui::rgba(0x0D0D0FFF), 0.0),
                    linear_color_stop(gpui::rgba(0x0D0D0F00), 1.0),
                )),
        )
        // Center backdrop darkening for ClearLogo & text contrast on bright artwork
        .child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .h(px(300.))
                .bg(linear_gradient(
                    0.0,
                    linear_color_stop(gpui::rgba(0x0D0D0FCC), 0.0),
                    linear_color_stop(gpui::rgba(0x0D0D0F00), 1.0),
                )),
        )
        // Left & Right carousel arrows
        .when(total_slides > 1, |d| {
            d.child(
                div()
                    .id("hero-prev-btn")
                    .cursor(CursorStyle::PointingHand)
                    .absolute()
                    .left(px(22.))
                    .top(px(290.))
                    .size(px(36.))
                    .rounded(radii::pill())
                    .bg(gpui::rgba(0x00000080))
                    .border_1()
                    .border_color(colors::border_medium())
                    .hover(|s| s.bg(gpui::rgba(0xFFFFFF22)).border_color(colors::border_strong()))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_click(move |_, _, cx| {
                        st_prev.update(cx, |s, cx| {
                            if !s.hero_items.is_empty() {
                                s.hero_index = if s.hero_index == 0 {
                                    s.hero_items.len() - 1
                                } else {
                                    s.hero_index - 1
                                };
                                cx.notify();
                            }
                        });
                    })
                    .child(icon(IconName::ChevronLeft, 16., colors::white())),
            )
            .child(
                div()
                    .id("hero-next-btn")
                    .cursor(CursorStyle::PointingHand)
                    .absolute()
                    .right(px(22.))
                    .top(px(290.))
                    .size(px(36.))
                    .rounded(radii::pill())
                    .bg(gpui::rgba(0x00000080))
                    .border_1()
                    .border_color(colors::border_medium())
                    .hover(|s| s.bg(gpui::rgba(0xFFFFFF22)).border_color(colors::border_strong()))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_click(move |_, _, cx| {
                        st_next.update(cx, |s, cx| {
                            if !s.hero_items.is_empty() {
                                s.hero_index = (s.hero_index + 1) % s.hero_items.len();
                                cx.notify();
                            }
                        });
                    })
                    .child(icon(IconName::ChevronRight, 16., colors::white())),
            )
        })
        // Centered metadata & action controls at bottom
        .child(
            div()
                .absolute()
                .bottom(px(36.))
                .left_0()
                .right_0()
                .px(px(64.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10.))
                // Eyebrow tag
                .when_some(eyebrow, |col, txt| {
                    col.child(
                        div()
                            .text_size(px(11.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(colors::text_secondary())
                            .child(txt),
                    )
                })
                // Logo or Display Title
                .child({
                    let title_upper = item.title.to_uppercase();
                    let title_elem = {
                        let t = title_upper.clone();
                        move || {
                            div()
                                .max_w(px(760.))
                                .text_center()
                                .text_size(px(40.))
                                .line_height(px(44.))
                                .font_weight(gpui::FontWeight::BLACK)
                                .text_color(colors::white())
                                .child(t.clone())
                                .into_any_element()
                        }
                    };
                    if let Some(logo) = item.logo_url.clone().filter(|u| !u.is_empty()) {
                        let loading_title = title_elem.clone();
                        let fallback_title = title_elem;
                        div()
                            .max_w(px(520.))
                            .h(px(108.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .child(
                                img(SharedUri::from(logo))
                                    .id(SharedString::from(format!("hero-logo-{}", item.id)))
                                    .h(px(106.))
                                    .max_w(px(500.))
                                    .object_fit(ObjectFit::Contain)
                                    .with_loading(loading_title)
                                    .with_fallback(fallback_title),
                            )
                            .into_any_element()
                    } else {
                        title_elem()
                    }
                })
                // Metadata bullet strip
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(colors::text_secondary())
                        .child(meta_line),
                )
                // Rating / Status / Quality micro badges
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(8.))
                        .when_some(item.official_rating.as_ref().filter(|r| !r.is_empty()), |row, r| {
                            row.child(hero_badge(r, None))
                        })
                        .child(hero_badge("RELEASED", None))
                        .when_some(item.community_rating, |row, score| {
                            row.child(
                                div()
                                    .px(px(8.))
                                    .py(px(2.))
                                    .rounded(px(4.))
                                    .bg(gpui::rgba(0x00000099))
                                    .border_1()
                                    .border_color(colors::amber_border())
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .text_size(px(10.))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(colors::amber_light())
                                    .child(icon(IconName::StarFilled, 10., colors::amber_light()))
                                    .child(format!("{:.1}", score)),
                            )
                        })
                        .when(!item.resolution.is_empty(), |row| {
                            row.child(hero_badge(&item.resolution, Some(crate::ui::theme::FONT_MONO)))
                        }),
                )
                // Clickable pagination dots
                .when(total_slides > 1, |col| {
                    col.child(
                        div()
                            .py(px(4.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(6.))
                            .children((0..total_slides).map(|i| {
                                let active = i == idx;
                                let st_dot = entity.clone();
                                div()
                                    .id(SharedString::from(format!("hero-dot-{}", i)))
                                    .cursor(CursorStyle::PointingHand)
                                    .w(if active { px(26.) } else { px(6.) })
                                    .h(px(5.))
                                    .rounded(radii::pill())
                                    .bg(if active {
                                        colors::white()
                                    } else {
                                        gpui::rgba(0xFFFFFF4D).into()
                                    })
                                    .on_click(move |_, _, cx| {
                                        st_dot.update(cx, |s, cx| {
                                            s.hero_index = i;
                                            cx.notify();
                                        });
                                    })
                            })),
                    )
                })
                // Primary Action Buttons
                .child(
                    div()
                        .pt(px(4.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(10.))
                        // PLAY
                        .child(
                            div()
                                .id("hero-play-btn")
                                .cursor(CursorStyle::PointingHand)
                                .h(px(40.))
                                .px(px(24.))
                                .rounded(radii::pill())
                                .bg(colors::white())
                                .hover(|s| s.bg(gpui::rgba(0xFFFFFFE0)))
                                .shadow_lg()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .text_size(px(12.))
                                .font_weight(gpui::FontWeight::EXTRA_BOLD)
                                .text_color(colors::black())
                                .on_click(move |_, _, cx| {
                                    st_play.update(cx, |s, cx| {
                                        s.play_item(item_clone_play.clone(), None, None, None, true, cx);
                                    });
                                })
                                .child(icon(IconName::PlayFilled, 13., colors::black()))
                                .child("PLAY"),
                        )
                        // Details & Versions
                        .child(
                            div()
                                .id("hero-details-btn")
                                .cursor(CursorStyle::PointingHand)
                                .h(px(40.))
                                .px(px(18.))
                                .rounded(radii::pill())
                                .bg(gpui::rgba(0x141418CC))
                                .border_1()
                                .border_color(colors::border_medium())
                                .hover(|s| s.bg(gpui::rgba(0xFFFFFF1E)).border_color(colors::border_strong()))
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .text_size(px(12.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(colors::white())
                                .on_click(move |_, _, cx| {
                                    st_details.update(cx, |s, cx| {
                                        s.open_details(item_clone_details.clone(), cx);
                                    });
                                })
                                .child(icon(IconName::Info, 14., colors::text_secondary()))
                                .child("Details & Versions"),
                        )
                        // Mark Watched
                        .child(
                            div()
                                .id("hero-watched-btn")
                                .cursor(CursorStyle::PointingHand)
                                .h(px(40.))
                                .px(px(18.))
                                .rounded(radii::pill())
                                .bg(if is_played {
                                    colors::emerald_tint()
                                } else {
                                    gpui::rgba(0x141418CC).into()
                                })
                                .border_1()
                                .border_color(if is_played {
                                    colors::emerald_border()
                                } else {
                                    colors::border_medium()
                                })
                                .hover(|s| s.bg(gpui::rgba(0xFFFFFF1E)).border_color(colors::border_strong()))
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .text_size(px(12.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(if is_played {
                                    colors::emerald_light()
                                } else {
                                    colors::white()
                                })
                                .on_click(move |_, _, cx| {
                                    st_watch.update(cx, |s, cx| {
                                        s.toggle_watched(item_clone_watch.clone(), cx);
                                    });
                                })
                                .child(icon(
                                    if is_played {
                                        IconName::CheckCircle2
                                    } else {
                                        IconName::Check
                                    },
                                    14.,
                                    if is_played {
                                        colors::emerald_light()
                                    } else {
                                        colors::text_secondary()
                                    },
                                ))
                                .child(if is_played { "Watched" } else { "Mark Watched" }),
                        )
                        // Favorite
                        .child(
                            div()
                                .id("hero-fav-btn")
                                .cursor(CursorStyle::PointingHand)
                                .h(px(40.))
                                .px(px(18.))
                                .rounded(radii::pill())
                                .bg(if is_fav {
                                    colors::rose_tint()
                                } else {
                                    gpui::rgba(0x141418CC).into()
                                })
                                .border_1()
                                .border_color(if is_fav {
                                    colors::rose_border()
                                } else {
                                    colors::border_medium()
                                })
                                .hover(|s| s.bg(gpui::rgba(0xFFFFFF1E)).border_color(colors::border_strong()))
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .text_size(px(12.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(if is_fav {
                                    colors::rose()
                                } else {
                                    colors::white()
                                })
                                .on_click(move |_, _, cx| {
                                    st_fav.update(cx, |s, cx| {
                                        s.toggle_favorite(item_clone_fav.clone(), cx);
                                    });
                                })
                                .child(icon(
                                    if is_fav {
                                        IconName::HeartFilled
                                    } else {
                                        IconName::Heart
                                    },
                                    14.,
                                    if is_fav {
                                        colors::rose()
                                    } else {
                                        colors::text_secondary()
                                    },
                                ))
                                .child("Favorite"),
                        ),
                ),
        )
        .into_any_element()
}

fn hero_badge(text: &str, font_family: Option<&'static str>) -> impl IntoElement {
    div()
        .px(px(8.))
        .py(px(2.))
        .rounded(px(4.))
        .bg(gpui::rgba(0x00000099))
        .border_1()
        .border_color(colors::border_medium())
        .when_some(font_family, |d, f| d.font_family(f))
        .text_size(px(10.))
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(colors::text_secondary())
        .child(text.to_string())
}

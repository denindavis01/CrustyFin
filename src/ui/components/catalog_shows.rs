use gpui::{
    CursorStyle, Entity, IntoElement, MouseButton, ObjectFit, SharedString, SharedUri, Window,
    div, img, linear_color_stop, linear_gradient, prelude::*, px,
};

use crate::ui::app_state::{
    CatalogFilterMode, ContextMenuState, CrustyFinState, collect_sorted_genres,
    filter_and_sort_catalog,
};
use crate::ui::components::catalog_movies::{filter_pill, genre_pill};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{colors, radii};
use crate::ui::widgets::media_card::render_poster_card;
use crate::ui::widgets::text_input::TextInput;

pub fn render_shows_catalog(
    state: &CrustyFinState,
    entity: Entity<CrustyFinState>,
    search_input: &Entity<TextInput>,
    window: &Window,
) -> impl IntoElement {
    let filtered = filter_and_sort_catalog(
        &state.shows_catalog,
        state.shows_filter,
        state.shows_sort,
        state.shows_genre.as_deref(),
        &state.shows_search,
    );
    let genres = collect_sorted_genres(&state.shows_catalog);
    let vw: f32 = window.viewport_size().width.into();
    let cols_poster = ((vw - 64.0) / 215.0).floor().clamp(3.0, 8.0) as u16;
    let cols_wide = ((vw - 64.0) / 340.0).floor().clamp(2.0, 5.0) as u16;
    let poster_h = ((vw - 64.0 - (cols_poster as f32 - 1.0) * 18.0) / cols_poster as f32).max(120.0) * 1.5;
    let wide_h = ((vw - 64.0 - (cols_wide as f32 - 1.0) * 16.0) / cols_wide as f32).max(200.0) * (9.0 / 16.0);

    let st_sort = entity.clone();
    let st_all = entity.clone();
    let st_unw = entity.clone();
    let st_fav = entity.clone();
    let st_gen_all = entity.clone();

    div()
        .w_full()
        .pt(px(84.))
        .pb(px(48.))
        .px(px(32.))
        .flex()
        .flex_col()
        .gap(px(26.))
        // Next Up 16:9 section
        .when(!state.next_up_shows.is_empty(), |col| {
            col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .text_size(px(20.))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(colors::white())
                                    .child("Next Up"),
                            )
                            .child(
                                div()
                                    .px(px(8.))
                                    .py(px(2.))
                                    .rounded(radii::pill())
                                    .bg(colors::pill_surface())
                                    .border_1()
                                    .border_color(colors::border_subtle())
                                    .text_size(px(11.))
                                    .text_color(colors::text_muted())
                                    .child(state.next_up_shows.len().to_string()),
                            ),
                    )
                    .child(
                        div()
                            .grid()
                            .grid_cols(cols_wide)
                            .gap(px(16.))
                            .children(state.next_up_shows.iter().take(10).map(|ep| {
                                let st_open = entity.clone();
                                let st_play = entity.clone();
                                let st_watch = entity.clone();
                                let st_ctx = entity.clone();
                                let ep_open = ep.clone();
                                let ep_play = ep.clone();
                                let ep_watch = ep.clone();
                                let ep_ctx = ep.clone();

                                let thumb = ep
                                    .thumb_url
                                    .clone()
                                    .filter(|u| !u.is_empty())
                                    .unwrap_or_else(|| ep.backdrop_url.clone());
                                let sn = ep.season_number.unwrap_or(1);
                                let en = ep.episode_number.unwrap_or(1);
                                let badge = format!("S{:02}E{:02}", sn, en);
                                let is_played = ep.is_played.unwrap_or(false);
                                let grp: SharedString = format!("nextup-grp-{}", ep.id).into();

                                div()
                                    .id(SharedString::from(format!("nextup-wrap-{}", ep.id)))
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("nextup-card-{}", ep.id)))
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
                                                st_open.update(cx, |s, cx| s.open_details(ep_open.clone(), cx));
                                            })
                                            .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                                                cx.stop_propagation();
                                                let pos = ev.position;
                                                st_ctx.update(cx, |s, cx| {
                                                    s.context_menu = Some(ContextMenuState {
                                                        item: ep_ctx.clone(),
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
                                            // SxxExx Cream pill
                                            .child(
                                                div()
                                                    .absolute()
                                                    .top(px(10.))
                                                    .left(px(10.))
                                                    .px(px(8.))
                                                    .py(px(3.))
                                                    .rounded(radii::pill())
                                                    .bg(colors::cream_badge())
                                                    .font_family(crate::ui::theme::FONT_MONO)
                                                    .text_size(px(10.))
                                                    .font_weight(gpui::FontWeight::EXTRA_BOLD)
                                                    .text_color(colors::black())
                                                    .child(badge),
                                            )
                                            // Check button top right
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("nextup-watch-{}", ep.id)))
                                                    .cursor(CursorStyle::PointingHand)
                                                    .absolute()
                                                    .top(px(10.))
                                                    .right(px(10.))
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
                                                            s.toggle_watched(ep_watch.clone(), cx);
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
                                            )
                                            // Hover Play circle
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
                                                            .id(SharedString::from(format!("nextup-play-{}", ep.id)))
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
                                                                    s.play_item(ep_play.clone(), None, None, None, true, cx);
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
                                                    .child(
                                                        ep.series_title
                                                            .clone()
                                                            .unwrap_or_else(|| ep.title.clone()),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.))
                                                    .text_color(colors::text_muted())
                                                    .truncate()
                                                    .child(ep.title.clone()),
                                            ),
                                    )
                            })),
                    )
                    .child(div().h(px(1.)).mt(px(8.)).bg(colors::border_subtle())),
            )
        })
        // TV Shows Header + Filters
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
                        .items_baseline()
                        .gap(px(10.))
                        .child(
                            div()
                                .text_size(px(26.))
                                .font_weight(gpui::FontWeight::BLACK)
                                .text_color(colors::white())
                                .child("TV Shows"),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(colors::text_muted())
                                .child(format!("{} series", filtered.len())),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            div()
                                .w(px(240.))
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
                        )
                        .child(
                            div()
                                .id("shows-sort-btn")
                                .cursor(CursorStyle::PointingHand)
                                .h(px(36.))
                                .px(px(14.))
                                .rounded(radii::pill())
                                .bg(colors::surface())
                                .border_1()
                                .border_color(colors::border_subtle())
                                .hover(|s| s.border_color(colors::border_medium()))
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .text_size(px(12.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(colors::text_secondary())
                                .on_click(move |_, _, cx| {
                                    st_sort.update(cx, |s, cx| {
                                        s.shows_sort = s.shows_sort.next();
                                        cx.notify();
                                    });
                                })
                                .child(icon(IconName::ArrowUpDown, 13., colors::text_muted()))
                                .child(state.shows_sort.label()),
                        )
                        .child(
                            div()
                                .p(px(3.))
                                .rounded(radii::pill())
                                .bg(colors::surface())
                                .border_1()
                                .border_color(colors::border_subtle())
                                .flex()
                                .items_center()
                                .gap(px(2.))
                                .child(filter_pill(
                                    "shw-f-all",
                                    "All",
                                    state.shows_filter == CatalogFilterMode::All,
                                    move |cx| {
                                        st_all.update(cx, |s, cx| {
                                            s.shows_filter = CatalogFilterMode::All;
                                            cx.notify();
                                        });
                                    },
                                ))
                                .child(filter_pill(
                                    "shw-f-unw",
                                    "Unwatched",
                                    state.shows_filter == CatalogFilterMode::Unwatched,
                                    move |cx| {
                                        st_unw.update(cx, |s, cx| {
                                            s.shows_filter = CatalogFilterMode::Unwatched;
                                            cx.notify();
                                        });
                                    },
                                ))
                                .child(filter_pill(
                                    "shw-f-fav",
                                    "Favorites",
                                    state.shows_filter == CatalogFilterMode::Favorites,
                                    move |cx| {
                                        st_fav.update(cx, |s, cx| {
                                            s.shows_filter = CatalogFilterMode::Favorites;
                                            cx.notify();
                                        });
                                    },
                                )),
                        ),
                ),
        )
        // Genre pill strip
        .when(!genres.is_empty(), |col| {
            col.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(genre_pill(
                        "shw-gen-all",
                        "All Genres",
                        state.shows_genre.is_none(),
                        move |cx| {
                            st_gen_all.update(cx, |s, cx| {
                                s.shows_genre = None;
                                cx.notify();
                            });
                        },
                    ))
                    .children(genres.into_iter().map(|g| {
                        let st_g = entity.clone();
                        let active = state
                            .shows_genre
                            .as_deref()
                            .map(|x| x.eq_ignore_ascii_case(&g))
                            .unwrap_or(false);
                        let g_clone = g.clone();
                        genre_pill(
                            SharedString::from(format!("shw-gen-{}", g)),
                            g,
                            active,
                            move |cx| {
                                st_g.update(cx, |s, cx| {
                                    s.shows_genre = if s.shows_genre.as_deref() == Some(&g_clone) {
                                        None
                                    } else {
                                        Some(g_clone.clone())
                                    };
                                    cx.notify();
                                });
                            },
                        )
                    })),
            )
        })
        // Series poster grid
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
                        .child(icon(IconName::Tv, 32., colors::text_subtle()))
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(colors::text_secondary())
                                .child("No matching TV shows found"),
                        ),
                )
            } else {
                let total_filtered = filtered.len();
                let visible_limit = state.shows_visible_limit.min(total_filtered);
                let st_more = entity.clone();

                col.child(
                    div()
                        .grid()
                        .grid_cols(cols_poster)
                        .gap(px(18.))
                        .children(
                            filtered
                                .iter()
                                .take(visible_limit)
                                .map(|m| render_poster_card(m, "shw", None, poster_h, entity.clone())),
                        ),
                )
                .when(visible_limit < total_filtered, |c| {
                    c.child(
                        div()
                            .pt(px(12.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(12.))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(colors::text_muted())
                                    .child(format!(
                                        "Showing {} of {} series",
                                        visible_limit, total_filtered
                                    )),
                            )
                            .child(
                                div()
                                    .id("shows-load-more-btn")
                                    .cursor(CursorStyle::PointingHand)
                                    .px(px(16.))
                                    .py(px(7.))
                                    .rounded(radii::pill())
                                    .bg(colors::surface())
                                    .border_1()
                                    .border_color(colors::border_medium())
                                    .hover(|s| s.border_color(colors::white()))
                                    .text_size(px(12.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(colors::white())
                                    .on_click(move |_, _, cx| {
                                        st_more.update(cx, |s, cx| {
                                            s.shows_visible_limit += 80;
                                            cx.notify();
                                        });
                                    })
                                    .child("Load More"),
                            ),
                    )
                })
            }
        })
}

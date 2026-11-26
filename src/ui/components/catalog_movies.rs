use gpui::{CursorStyle, Entity, IntoElement, SharedString, Window, div, prelude::*, px};

use crate::ui::app_state::{
    CatalogFilterMode, CrustyFinState, collect_sorted_genres, filter_and_sort_catalog,
};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{colors, radii};
use crate::ui::widgets::media_card::render_poster_card;
use crate::ui::widgets::text_input::TextInput;

pub fn render_movies_catalog(
    state: &CrustyFinState,
    entity: Entity<CrustyFinState>,
    search_input: &Entity<TextInput>,
    window: &Window,
) -> impl IntoElement {
    let filtered = filter_and_sort_catalog(
        &state.movies_catalog,
        state.movies_filter,
        state.movies_sort,
        state.movies_genre.as_deref(),
        &state.movies_search,
    );
    let genres = collect_sorted_genres(&state.movies_catalog);
    let vw: f32 = window.viewport_size().width.into();
    let cols = ((vw - 64.0) / 215.0).floor().clamp(3.0, 8.0) as u16;
    let col_h = ((vw - 64.0 - (cols as f32 - 1.0) * 18.0) / cols as f32).max(120.0) * 1.5;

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
        .gap(px(20.))
        // Header + Search & Sort & Filter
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
                                .child("Movies"),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(colors::text_muted())
                                .child(format!("{} titles", filtered.len())),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        // Search box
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
                        // Sort cycle button
                        .child(
                            div()
                                .id("movies-sort-btn")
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
                                        s.movies_sort = s.movies_sort.next();
                                        cx.notify();
                                    });
                                })
                                .child(icon(IconName::ArrowUpDown, 13., colors::text_muted()))
                                .child(state.movies_sort.label()),
                        )
                        // Filter pill switch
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
                                    "mov-f-all",
                                    "All",
                                    state.movies_filter == CatalogFilterMode::All,
                                    move |cx| {
                                        st_all.update(cx, |s, cx| {
                                            s.movies_filter = CatalogFilterMode::All;
                                            cx.notify();
                                        });
                                    },
                                ))
                                .child(filter_pill(
                                    "mov-f-unw",
                                    "Unwatched",
                                    state.movies_filter == CatalogFilterMode::Unwatched,
                                    move |cx| {
                                        st_unw.update(cx, |s, cx| {
                                            s.movies_filter = CatalogFilterMode::Unwatched;
                                            cx.notify();
                                        });
                                    },
                                ))
                                .child(filter_pill(
                                    "mov-f-fav",
                                    "Favorites",
                                    state.movies_filter == CatalogFilterMode::Favorites,
                                    move |cx| {
                                        st_fav.update(cx, |s, cx| {
                                            s.movies_filter = CatalogFilterMode::Favorites;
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
                        "mov-gen-all",
                        "All Genres",
                        state.movies_genre.is_none(),
                        move |cx| {
                            st_gen_all.update(cx, |s, cx| {
                                s.movies_genre = None;
                                cx.notify();
                            });
                        },
                    ))
                    .children(genres.into_iter().map(|g| {
                        let st_g = entity.clone();
                        let active = state
                            .movies_genre
                            .as_deref()
                            .map(|x| x.eq_ignore_ascii_case(&g))
                            .unwrap_or(false);
                        let g_clone = g.clone();
                        genre_pill(
                            SharedString::from(format!("mov-gen-{}", g)),
                            g,
                            active,
                            move |cx| {
                                st_g.update(cx, |s, cx| {
                                    s.movies_genre = if s.movies_genre.as_deref() == Some(&g_clone) {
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
        // Responsive Grid or Empty state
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
                        .child(icon(IconName::Film, 32., colors::text_subtle()))
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(colors::text_secondary())
                                .child("No matching movies found"),
                        ),
                )
            } else {
                let total_filtered = filtered.len();
                let visible_limit = state.movies_visible_limit.min(total_filtered);
                let st_more = entity.clone();
                let st_all_btn = entity.clone();

                col.child(
                    div()
                        .grid()
                        .grid_cols(cols)
                        .gap(px(18.))
                        .children(
                            filtered
                                .iter()
                                .take(visible_limit)
                                .map(|m| render_poster_card(m, "mov", None, col_h, entity.clone())),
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
                                        "Showing {} of {} movies",
                                        visible_limit, total_filtered
                                    )),
                            )
                            .child(
                                div()
                                    .id("movies-load-more-btn")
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
                                            s.movies_visible_limit += 80;
                                            cx.notify();
                                        });
                                    })
                                    .child("Load More"),
                            )
                            .child(
                                div()
                                    .id("movies-show-all-btn")
                                    .cursor(CursorStyle::PointingHand)
                                    .px(px(14.))
                                    .py(px(7.))
                                    .rounded(radii::pill())
                                    .bg(colors::pill_surface())
                                    .border_1()
                                    .border_color(colors::border_subtle())
                                    .hover(|s| s.border_color(colors::border_medium()))
                                    .text_size(px(12.))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(colors::text_secondary())
                                    .on_click(move |_, _, cx| {
                                        st_all_btn.update(cx, |s, cx| {
                                            s.movies_visible_limit = total_filtered.max(80);
                                            cx.notify();
                                        });
                                    })
                                    .child("Show All"),
                            ),
                    )
                })
            }
        })
}

pub fn filter_pill(
    id: impl Into<gpui::ElementId>,
    label: &str,
    active: bool,
    on_click: impl Fn(&mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .cursor(CursorStyle::PointingHand)
        .px(px(12.))
        .py(px(5.))
        .rounded(radii::pill())
        .bg(if active {
            colors::white()
        } else {
            gpui::rgba(0x00000000).into()
        })
        .text_size(px(12.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(if active {
            colors::black()
        } else {
            colors::text_muted()
        })
        .hover(|s| {
            if active {
                s
            } else {
                s.text_color(colors::white())
            }
        })
        .on_click(move |_, _, cx| on_click(cx))
        .child(label.to_string())
}

pub fn genre_pill(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    on_click: impl Fn(&mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .cursor(CursorStyle::PointingHand)
        .px(px(13.))
        .py(px(5.))
        .rounded(radii::pill())
        .bg(if active {
            colors::white()
        } else {
            colors::pill_surface()
        })
        .border_1()
        .border_color(if active {
            colors::white()
        } else {
            colors::border_subtle()
        })
        .hover(|s| {
            if active {
                s
            } else {
                s.bg(colors::pill_hover()).border_color(colors::border_medium())
            }
        })
        .text_size(px(12.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(if active {
            colors::black()
        } else {
            colors::text_secondary()
        })
        .on_click(move |_, _, cx| on_click(cx))
        .child(label.into())
}

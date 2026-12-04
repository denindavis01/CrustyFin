use gpui::{
    CursorStyle, Entity, IntoElement, MouseButton, SharedString, div, prelude::*, px,
};

use crate::backend::metadata::artist_to_media_item;
use crate::backend::models::{MediaItem, MusicArtist};
use crate::ui::app_state::{ContextMenuState, CrustyFinState, MusicSubView};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{
    DisplayMetrics, colors, format_duration_colon, hover_glow, hover_pill_layer, lerp_hsla, radii,
};
use crate::ui::transitions;
use crate::ui::widgets::cover_image::{circle_avatar_img, cover_img};
use crate::ui::widgets::text_input::TextInput;

pub fn render_music_catalog(
    state: &CrustyFinState,
    entity: Entity<CrustyFinState>,
    search_input: &Entity<TextInput>,
    metrics: &DisplayMetrics,
) -> impl IntoElement {
    let pad_x = metrics.page_pad_x;
    let top_pad = metrics.nav_height + 16.0;
    let title_px = metrics.section_title_px + 4.0;
    let cols_square = metrics.poster_cols;
    let gap = metrics.s(18.0);
    let usable_w = (metrics.vw - pad_x * 2.0).max(720.0);
    let sq_h = ((usable_w - (cols_square as f32 - 1.0) * gap) / cols_square as f32)
        .max(140.0)
        .round();
    let q = state.music_search.trim().to_lowercase();

    let st_refresh = entity.clone();
    let st_popover = entity.clone();
    let st_back = entity.clone();

    div()
        .w_full()
        .pt(px(top_pad))
        .pb(px(48.))
        .px(px(pad_x))
        .flex()
        .flex_col()
        .gap(px(20.))
        // Header row: Music title + View ▾ popover + Refresh + Search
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
                        .gap(px(12.))
                        .child(icon(IconName::Music, 24., colors::indigo_pill()))
                        .child(
                            div()
                                .text_size(px(title_px))
                                .font_weight(gpui::FontWeight::BLACK)
                                .text_color(colors::white())
                                .child("Music"),
                        )
                        // View ▾ popover trigger
                        .child(
                            div()
                                .relative()
                                .child({
                                    let pop_t =
                                        transitions::is_hover_animated("music-view-popover-btn");
                                    div()
                                        .id("music-view-popover-btn")
                                        .relative()
                                        .cursor(CursorStyle::PointingHand)
                                        .px(px(12.))
                                        .py(px(6.))
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .text_size(px(12.))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(lerp_hsla(
                                            colors::text_secondary(),
                                            colors::white(),
                                            pop_t,
                                        ))
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation();
                                        })
                                        .on_hover(move |hovered, window, cx| {
                                            transitions::set_target(
                                                "music-view-popover-btn",
                                                if *hovered { 1.0 } else { 0.0 },
                                                175,
                                                window,
                                                cx,
                                            );
                                        })
                                        .on_click(move |_, _, cx| {
                                            st_popover.update(cx, |s, cx| {
                                                s.music_view_popover_open =
                                                    !s.music_view_popover_open;
                                                cx.notify();
                                            });
                                        })
                                        .child(hover_pill_layer(
                                            pop_t,
                                            1.5,
                                            radii::pill(),
                                            lerp_hsla(colors::surface(), colors::pill_hover(), pop_t),
                                            lerp_hsla(
                                                colors::border_subtle(),
                                                colors::border_strong(),
                                                pop_t,
                                            ),
                                            colors::white(),
                                            0.22,
                                        ))
                                        .child(format!("View: {}", state.music_sub_view.label()))
                                        .child(icon(
                                            IconName::ChevronDown,
                                            13.,
                                            lerp_hsla(colors::text_muted(), colors::white(), pop_t),
                                        ))
                                })
                                .when(state.music_view_popover_open, |wrap| {
                                    wrap.child(
                                        gpui::deferred(
                                            div()
                                                .id("music-view-popover")
                                                .occlude()
                                                .absolute()
                                                .top(px(38.))
                                                .left_0()
                                                .w(px(190.))
                                                .p(px(6.))
                                                .rounded(radii::control())
                                                .bg(gpui::rgb(0x16161B))
                                                .border_1()
                                                .border_color(colors::border_medium())
                                                .shadow_lg()
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                    cx.stop_propagation();
                                                })
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.))
                                                .children(MusicSubView::all().into_iter().map(|sv| {
                                                    let active = state.music_sub_view == sv;
                                                    let st_sv = entity.clone();
                                                    let pop_key = format!("mpop-{}", sv.label());
                                                    let pop_key_h = pop_key.clone();
                                                    let row_t = transitions::is_hover_animated(&pop_key);
                                                    div()
                                                        .id(SharedString::from(pop_key))
                                                        .relative()
                                                        .cursor(CursorStyle::PointingHand)
                                                        .px(px(10.))
                                                        .py(px(7.))
                                                        .text_size(px(12.))
                                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                                        .text_color(colors::white())
                                                        .on_hover(move |hovered, window, cx| {
                                                            transitions::set_target(
                                                                &pop_key_h,
                                                                if *hovered { 1.0 } else { 0.0 },
                                                                160,
                                                                window,
                                                                cx,
                                                            );
                                                        })
                                                        .on_click(move |_, _, cx| {
                                                            st_sv.update(cx, |s, cx| {
                                                                s.music_sub_view = sv;
                                                                s.music_drill_title = None;
                                                                s.music_view_popover_open = false;
                                                                cx.notify();
                                                            });
                                                        })
                                                        .child(hover_pill_layer(
                                                            row_t,
                                                            1.0,
                                                            px(8.),
                                                            if active {
                                                                colors::indigo_pill()
                                                            } else {
                                                                lerp_hsla(
                                                                    gpui::rgba(0x00000000).into(),
                                                                    colors::pill_hover(),
                                                                    row_t,
                                                                )
                                                            },
                                                            if active {
                                                                colors::indigo_pill()
                                                            } else {
                                                                lerp_hsla(
                                                                    gpui::rgba(0x00000000).into(),
                                                                    colors::border_subtle(),
                                                                    row_t,
                                                                )
                                                            },
                                                            colors::indigo_pill(),
                                                            if active { 0.30 } else { 0.16 },
                                                        ))
                                                        .child(sv.label())
                                                })),
                                        )
                                        .with_priority(3),
                                    )
                                }),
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
                                .child(div().flex_1().h_full().flex().items_center().child(search_input.clone())),
                        )
                        .child({
                            let ref_t = transitions::is_hover_animated("music-refresh-btn");
                            div()
                                .id("music-refresh-btn")
                                .relative()
                                .cursor(CursorStyle::PointingHand)
                                .size(px(36.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .on_hover(move |hovered, window, cx| {
                                    transitions::set_target(
                                        "music-refresh-btn",
                                        if *hovered { 1.0 } else { 0.0 },
                                        175,
                                        window,
                                        cx,
                                    );
                                })
                                .on_click(move |_, _, cx| {
                                    st_refresh.update(cx, |s, cx| s.load_music_catalog(cx));
                                })
                                .child(hover_pill_layer(
                                    ref_t,
                                    1.5,
                                    radii::pill(),
                                    lerp_hsla(colors::surface(), colors::pill_hover(), ref_t),
                                    lerp_hsla(colors::border_subtle(), colors::border_strong(), ref_t),
                                    colors::white(),
                                    0.24,
                                ))
                                .child(icon(
                                    IconName::RefreshCw,
                                    14.,
                                    lerp_hsla(colors::text_secondary(), colors::white(), ref_t),
                                ))
                        }),
                ),
        )
        // Horizontal 8-tab strip with #5c5bf5 active pill
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .children(MusicSubView::all().into_iter().map(|sv| {
                    let active = state.music_sub_view == sv && state.music_drill_title.is_none();
                    let st_tab = entity.clone();
                    let tab_id = format!("mtab-{}", sv.label());
                    let tab_id_h = tab_id.clone();
                    let tab_t = transitions::is_hover_animated(&tab_id);
                    div()
                        .id(SharedString::from(tab_id))
                        .relative()
                        .cursor(CursorStyle::PointingHand)
                        .px(px(14.))
                        .py(px(7.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(if active {
                            colors::white()
                        } else {
                            lerp_hsla(colors::text_secondary(), colors::white(), tab_t)
                        })
                        .on_hover(move |hovered, window, cx| {
                            transitions::set_target(
                                &tab_id_h,
                                if *hovered { 1.0 } else { 0.0 },
                                170,
                                window,
                                cx,
                            );
                        })
                        .on_click(move |_, _, cx| {
                            st_tab.update(cx, |s, cx| {
                                s.music_sub_view = sv;
                                s.music_drill_title = None;
                                s.music_view_popover_open = false;
                                cx.notify();
                            });
                        })
                        .child(hover_pill_layer(
                            tab_t,
                            1.5,
                            radii::pill(),
                            if active {
                                colors::indigo_pill()
                            } else {
                                lerp_hsla(colors::surface(), colors::pill_hover(), tab_t)
                            },
                            if active {
                                colors::indigo_pill()
                            } else {
                                lerp_hsla(colors::border_subtle(), colors::border_medium(), tab_t)
                            },
                            if active {
                                colors::indigo_pill()
                            } else {
                                colors::white()
                            },
                            if active { 0.34 } else { 0.22 },
                        ))
                        .child(sv.label())
                })),
        )
        // Active content or Drilldown
        .map(|col| {
            if state.music_loading {
                return col.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(16.0 * metrics.scale))
                        .child(
                            div().flex().items_center().child(
                                crate::ui::components::loading_skeleton::status_loading_pill(
                                    "music-sync-pill",
                                    "Loading Music Library...".to_string(),
                                    metrics.scale,
                                ),
                            ),
                        )
                        .child(
                            crate::ui::components::loading_skeleton::render_poster_grid_skeleton(
                                "mus-skel", metrics, 2,
                            ),
                        ),
                );
            }

            if let Some(drill_title) = state.music_drill_title.clone() {
                return col.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(16.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(12.))
                                .child({
                                    let back_t = transitions::is_hover_animated("music-drill-back");
                                    div()
                                        .id("music-drill-back")
                                        .relative()
                                        .cursor(CursorStyle::PointingHand)
                                        .px(px(12.))
                                        .py(px(6.))
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .text_size(px(12.))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(colors::white())
                                        .on_hover(move |hovered, window, cx| {
                                            transitions::set_target(
                                                "music-drill-back",
                                                if *hovered { 1.0 } else { 0.0 },
                                                170,
                                                window,
                                                cx,
                                            );
                                        })
                                        .on_click(move |_, _, cx| {
                                            st_back.update(cx, |s, cx| {
                                                s.music_drill_title = None;
                                                s.music_drill_subtitle = None;
                                                s.music_drill_items.clear();
                                                cx.notify();
                                            });
                                        })
                                        .child(hover_pill_layer(
                                            back_t,
                                            1.5,
                                            radii::pill(),
                                            lerp_hsla(
                                                colors::pill_surface(),
                                                colors::pill_hover(),
                                                back_t,
                                            ),
                                            lerp_hsla(
                                                colors::border_subtle(),
                                                colors::border_strong(),
                                                back_t,
                                            ),
                                            colors::white(),
                                            0.22,
                                        ))
                                        .child(icon(IconName::ArrowLeft, 13., colors::white()))
                                        .child("Back")
                                })
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_size(px(20.))
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(colors::white())
                                                .child(drill_title),
                                        )
                                        .when_some(state.music_drill_subtitle.clone(), |d, sub| {
                                            d.child(
                                                div()
                                                    .text_size(px(12.))
                                                    .text_color(colors::text_muted())
                                                    .child(sub),
                                            )
                                        }),
                                ),
                        )
                        .child(render_songs_table(&state.music_drill_items, entity.clone())),
                );
            }

            match state.music_sub_view {
                MusicSubView::Albums => {
                    let list: Vec<_> = state
                        .music_albums
                        .iter()
                        .filter(|m| {
                            q.is_empty()
                                || m.title.to_lowercase().contains(&q)
                                || m.album_artist
                                    .as_deref()
                                    .map(|a| a.to_lowercase().contains(&q))
                                    .unwrap_or(false)
                        })
                        .cloned()
                        .collect();
                    col.child(render_album_grid(&list, cols_square, sq_h, "alb", entity))
                }
                MusicSubView::Suggestions => {
                    let list: Vec<_> = state
                        .music_suggestions
                        .iter()
                        .filter(|m| q.is_empty() || m.title.to_lowercase().contains(&q))
                        .cloned()
                        .collect();
                    col.child(render_album_grid(&list, cols_square, sq_h, "sug", entity))
                }
                MusicSubView::AlbumArtists => {
                    let list: Vec<_> = state
                        .music_album_artists
                        .iter()
                        .filter(|a| q.is_empty() || a.name.to_lowercase().contains(&q))
                        .cloned()
                        .collect();
                    col.child(render_artist_grid(&list, cols_square, "aart", entity))
                }
                MusicSubView::Artists => {
                    let list: Vec<_> = state
                        .music_artists
                        .iter()
                        .filter(|a| q.is_empty() || a.name.to_lowercase().contains(&q))
                        .cloned()
                        .collect();
                    col.child(render_artist_grid(&list, cols_square, "art", entity))
                }
                MusicSubView::Playlists => {
                    let list: Vec<_> = state
                        .music_playlists
                        .iter()
                        .filter(|m| q.is_empty() || m.title.to_lowercase().contains(&q))
                        .cloned()
                        .collect();
                    col.child(render_album_grid(&list, cols_square, sq_h, "pl", entity))
                }
                MusicSubView::Songs => {
                    let list: Vec<_> = state
                        .music_songs
                        .iter()
                        .filter(|m| {
                            q.is_empty()
                                || m.title.to_lowercase().contains(&q)
                                || m.album
                                    .as_deref()
                                    .map(|a| a.to_lowercase().contains(&q))
                                    .unwrap_or(false)
                                || m.album_artist
                                    .as_deref()
                                    .map(|a| a.to_lowercase().contains(&q))
                                    .unwrap_or(false)
                        })
                        .cloned()
                        .collect();
                    col.child(render_songs_table(&list, entity))
                }
                MusicSubView::Genres => {
                    let list: Vec<_> = state
                        .music_genres
                        .iter()
                        .filter(|g| q.is_empty() || g.name.to_lowercase().contains(&q))
                        .cloned()
                        .collect();
                    col.child(render_genres_grid(&list, cols_square, entity))
                }
                MusicSubView::Collections => {
                    let list: Vec<_> = state
                        .music_collections
                        .iter()
                        .filter(|m| q.is_empty() || m.title.to_lowercase().contains(&q))
                        .cloned()
                        .collect();
                    col.child(render_album_grid(&list, cols_square, sq_h, "col", entity))
                }
            }
        })
}

fn render_album_grid(
    items: &[MediaItem],
    cols: u16,
    sq_h: f32,
    prefix: &str,
    entity: Entity<CrustyFinState>,
) -> impl IntoElement {
    if items.is_empty() {
        return empty_music_box("No items in this music view").into_any_element();
    }

    div()
        .grid()
        .grid_cols(cols)
        .gap(px(18.))
        .children(items.iter().map(|item| {
            let st_click = entity.clone();
            let st_play = entity.clone();
            let st_ctx = entity.clone();
            let item_click = item.clone();
            let item_play = item.clone();
            let item_ctx = item.clone();
            let card_id_str = format!("mus-card-{}-{}", prefix, item.id);
            let card_key_h = card_id_str.clone();
            let play_key = format!("mus-play-{}-{}", prefix, item.id);
            let play_key_h = play_key.clone();
            let card_hover_t = transitions::is_hover_animated(&card_id_str);
            let play_hover_t = transitions::is_hover_animated(&play_key);
            let grow = 3.5 * card_hover_t;
            let border_col = lerp_hsla(
                gpui::rgba(0xFFFFFF0D).into(),
                colors::border_strong(),
                card_hover_t,
            );
            let subtitle = item
                .album_artist
                .clone()
                .or_else(|| item.artists.as_ref().and_then(|a| a.first().cloned()))
                .unwrap_or_else(|| {
                    if item.year > 0 {
                        item.year.to_string()
                    } else {
                        item.media_type.clone().unwrap_or_default()
                    }
                });

            div()
                .id(SharedString::from(format!("mus-wrap-{}-{}", prefix, item.id)))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .id(SharedString::from(card_id_str))
                        .cursor(CursorStyle::PointingHand)
                        .relative()
                        .w_full()
                        .h(px(sq_h))
                        .on_hover(move |hovered, window, cx| {
                            transitions::set_target(
                                &card_key_h,
                                if *hovered { 1.0 } else { 0.0 },
                                175,
                                window,
                                cx,
                            );
                        })
                        .on_click(move |_, _, cx| {
                            drill_into_container(st_click.clone(), item_click.clone(), cx);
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
                            div()
                                .absolute()
                                .top(px(-grow))
                                .bottom(px(-grow))
                                .left(px(-grow))
                                .right(px(-grow))
                                .rounded(radii::modal())
                                .bg(colors::card_placeholder())
                                .shadow(hover_glow(colors::white(), card_hover_t, 0.34))
                                .child(
                                    div()
                                        .relative()
                                        .size_full()
                                        .rounded(radii::modal())
                                        .overflow_hidden()
                                        .child(
                                            cover_img(
                                                SharedString::from(format!(
                                                    "mus-img-{}-{}",
                                                    prefix, item.id
                                                )),
                                                item.poster_url.clone(),
                                            )
                                            .rounded(radii::modal())
                                            .with_fallback_uri(item.backdrop_url.clone()),
                                        )
                                        .child(
                                            div()
                                                .absolute()
                                                .inset_0()
                                                .rounded(radii::modal())
                                                .border_1()
                                                .border_color(border_col),
                                        )
                                        .when(card_hover_t > 0.02, |ov| {
                                            ov.child(
                                                div()
                                                    .id(SharedString::from(play_key))
                                                    .relative()
                                                    .cursor(CursorStyle::PointingHand)
                                                    .absolute()
                                                    .bottom(px(10.))
                                                    .right(px(10.))
                                                    .size(px(38.))
                                                    .opacity(card_hover_t)
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .on_hover(move |hovered, window, cx| {
                                                        transitions::set_target(
                                                            &play_key_h,
                                                            if *hovered { 1.0 } else { 0.0 },
                                                            165,
                                                            window,
                                                            cx,
                                                        );
                                                    })
                                                    .on_click(move |_, _, cx| {
                                                        cx.stop_propagation();
                                                        play_container_first_track(
                                                            st_play.clone(),
                                                            item_play.clone(),
                                                            cx,
                                                        );
                                                    })
                                                    .child(hover_pill_layer(
                                                        (card_hover_t * 0.25 + play_hover_t * 0.75)
                                                            .clamp(0.0, 1.0),
                                                        2.5,
                                                        radii::pill(),
                                                        colors::indigo_pill(),
                                                        colors::indigo_pill(),
                                                        colors::indigo_pill(),
                                                        0.42,
                                                    ))
                                                    .child(icon(
                                                        IconName::PlayFilled,
                                                        14.,
                                                        colors::white(),
                                                    )),
                                            )
                                        }),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(colors::white())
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
        }))
        .into_any_element()
}

fn render_artist_grid(
    artists: &[MusicArtist],
    cols: u16,
    prefix: &str,
    entity: Entity<CrustyFinState>,
) -> impl IntoElement {
    if artists.is_empty() {
        return empty_music_box("No artists found").into_any_element();
    }

    div()
        .grid()
        .grid_cols(cols)
        .gap(px(18.))
        .children(artists.iter().map(|artist| {
            let st_click = entity.clone();
            let st_ctx = entity.clone();
            let art_ctx = artist_to_media_item(artist);
            let art_id = artist.id.clone();
            let art_name = artist.name.clone();
            let poster = artist.poster_url.clone().unwrap_or_default();
            let init = artist
                .name
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_else(|| "A".to_string());

            let art_key = format!("mart-{}-{}", prefix, artist.id);
            let art_key_h = art_key.clone();
            let art_t = transitions::is_hover_animated(&art_key);
            div()
                .id(SharedString::from(art_key))
                .relative()
                .cursor(CursorStyle::PointingHand)
                .p(px(14.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10.))
                .on_hover(move |hovered, window, cx| {
                    transitions::set_target(
                        &art_key_h,
                        if *hovered { 1.0 } else { 0.0 },
                        175,
                        window,
                        cx,
                    );
                })
                .on_click(move |_, _, cx| {
                    drill_into_artist(st_click.clone(), art_id.clone(), art_name.clone(), cx);
                })
                .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                    cx.stop_propagation();
                    let pos = ev.position;
                    st_ctx.update(cx, |s, cx| {
                        s.context_menu = Some(ContextMenuState {
                            item: art_ctx.clone(),
                            position: pos,
                        });
                        cx.notify();
                    });
                })
                .child(hover_pill_layer(
                    art_t,
                    3.0,
                    radii::modal(),
                    lerp_hsla(colors::surface(), colors::pill_surface(), art_t),
                    lerp_hsla(colors::border_subtle(), colors::border_strong(), art_t),
                    colors::white(),
                    0.26,
                ))
                .child(
                    div()
                        .size(px(116.))
                        .rounded(radii::pill())
                        .bg(colors::card_placeholder())
                        .border_1()
                        .border_color(colors::border_subtle())
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            circle_avatar_img(
                                SharedString::from(format!("mart-av-{}-{}", prefix, artist.id)),
                                poster,
                            )
                            .with_fallback(move || {
                                div()
                                    .size_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(28.))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(colors::text_muted())
                                    .child(init.clone())
                                    .into_any_element()
                            }),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .text_center()
                        .text_size(px(13.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(colors::white())
                        .truncate()
                        .child(artist.name.clone()),
                )
        }))
        .into_any_element()
}

fn render_genres_grid(
    genres: &[crate::backend::models::MusicGenreItem],
    cols: u16,
    entity: Entity<CrustyFinState>,
) -> impl IntoElement {
    if genres.is_empty() {
        return empty_music_box("No music genres found").into_any_element();
    }

    div()
        .grid()
        .grid_cols(cols)
        .gap(px(14.))
        .children(genres.iter().map(|g| {
            let st_click = entity.clone();
            let name = g.name.clone();
            let sub = format!(
                "{} albums • {} songs",
                g.album_count.unwrap_or(0),
                g.song_count.unwrap_or(0)
            );
            let gen_key = format!("mgen-{}", g.id);
            let gen_key_h = gen_key.clone();
            let gen_t = transitions::is_hover_animated(&gen_key);
            div()
                .id(SharedString::from(gen_key))
                .relative()
                .cursor(CursorStyle::PointingHand)
                .p(px(18.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .on_hover(move |hovered, window, cx| {
                    transitions::set_target(
                        &gen_key_h,
                        if *hovered { 1.0 } else { 0.0 },
                        175,
                        window,
                        cx,
                    );
                })
                .on_click(move |_, _, cx| {
                    drill_into_genre(st_click.clone(), name.clone(), cx);
                })
                .child(hover_pill_layer(
                    gen_t,
                    3.0,
                    radii::modal(),
                    lerp_hsla(colors::surface(), colors::pill_surface(), gen_t),
                    lerp_hsla(colors::border_subtle(), colors::indigo_pill(), gen_t),
                    colors::indigo_pill(),
                    0.28,
                ))
                .child(icon(IconName::Disc3, 20., colors::indigo_pill()))
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(colors::white())
                        .truncate()
                        .child(g.name.clone()),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(colors::text_muted())
                        .child(sub),
                )
        }))
        .into_any_element()
}

fn render_songs_table(songs: &[MediaItem], entity: Entity<CrustyFinState>) -> impl IntoElement {
    if songs.is_empty() {
        return empty_music_box("No songs found").into_any_element();
    }

    div()
        .w_full()
        .rounded(radii::modal())
        .bg(colors::surface())
        .border_1()
        .border_color(colors::border_subtle())
        .overflow_hidden()
        .flex()
        .flex_col()
        // Table Header
        .child(
            div()
                .px(px(16.))
                .py(px(10.))
                .border_b_1()
                .border_color(colors::border_subtle())
                .flex()
                .items_center()
                .gap(px(12.))
                .text_size(px(11.))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(colors::text_muted())
                .child(div().w(px(34.)).child("#"))
                .child(div().flex_1().child("TITLE"))
                .child(div().w(px(220.)).child("ALBUM"))
                .child(div().w(px(180.)).child("ARTIST"))
                .child(div().w(px(64.)).text_right().child("TIME")),
        )
        .children(songs.iter().enumerate().map(|(i, track)| {
            let st_play = entity.clone();
            let st_ctx = entity.clone();
            let tr = track.clone();
            let tr_ctx = track.clone();
            let artist_txt = track
                .album_artist
                .clone()
                .or_else(|| track.artists.as_ref().map(|a| a.join(", ")))
                .unwrap_or_else(|| "—".to_string());
            let album_txt = track.album.clone().unwrap_or_else(|| "—".to_string());
            let time_txt = format_duration_colon(
                track
                    .total_duration_seconds
                    .filter(|&s| s > 0)
                    .unwrap_or_else(|| track.duration_minutes.max(0).saturating_mul(60)),
            );

            let row_key = format!("song-row-{}-{}", i, track.id);
            let row_key_h = row_key.clone();
            let row_t = transitions::is_hover_animated(&row_key);
            div()
                .id(SharedString::from(row_key))
                .cursor(CursorStyle::PointingHand)
                .px(px(16.))
                .py(px(10.))
                .border_b_1()
                .border_color(colors::border_faint())
                .bg(lerp_hsla(
                    gpui::rgba(0x00000000).into(),
                    colors::pill_surface(),
                    row_t,
                ))
                .on_hover(move |hovered, window, cx| {
                    transitions::set_target(
                        &row_key_h,
                        if *hovered { 1.0 } else { 0.0 },
                        160,
                        window,
                        cx,
                    );
                })
                .flex()
                .items_center()
                .gap(px(12.))
                .on_click(move |_, _, cx| {
                    st_play.update(cx, |s, cx| {
                        s.play_item(tr.clone(), None, None, None, false, cx);
                    });
                })
                .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                    cx.stop_propagation();
                    let pos = ev.position;
                    st_ctx.update(cx, |s, cx| {
                        s.context_menu = Some(ContextMenuState {
                            item: tr_ctx.clone(),
                            position: pos,
                        });
                        cx.notify();
                    });
                })
                .child(
                    div()
                        .w(px(34.))
                        .font_family(crate::ui::theme::FONT_MONO)
                        .text_size(px(12.))
                        .text_color(colors::text_muted())
                        .child(format!("{}", i + 1)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(icon(IconName::PlayFilled, 11., colors::indigo_pill()))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(colors::white())
                                .truncate()
                                .child(track.title.clone()),
                        ),
                )
                .child(
                    div()
                        .w(px(220.))
                        .text_size(px(12.))
                        .text_color(colors::text_secondary())
                        .truncate()
                        .child(album_txt),
                )
                .child(
                    div()
                        .w(px(180.))
                        .text_size(px(12.))
                        .text_color(colors::text_muted())
                        .truncate()
                        .child(artist_txt),
                )
                .child(
                    div()
                        .w(px(64.))
                        .text_right()
                        .font_family(crate::ui::theme::FONT_MONO)
                        .text_size(px(12.))
                        .text_color(colors::text_muted())
                        .child(time_txt),
                )
        }))
        .into_any_element()
}

fn empty_music_box(msg: &str) -> impl IntoElement {
    div()
        .py(px(72.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .child(icon(IconName::ListMusic, 32., colors::text_subtle()))
        .child(
            div()
                .text_size(px(14.))
                .text_color(colors::text_muted())
                .child(msg.to_string()),
        )
}

fn drill_into_container(entity: Entity<CrustyFinState>, item: MediaItem, cx: &mut gpui::App) {
    let Some(sess) = entity.read(cx).active_session.clone() else {
        return;
    };
    let jf = entity.read(cx).jellyfin.clone();
    let title = item.title.clone();
    let sub = item.album_artist.clone();
    let pid = item.id.clone();

    entity.update(cx, |s, cx| {
        s.music_loading = true;
        cx.notify();
    });

    cx.spawn(async move |cx| {
        let items = crate::tokio_rt::run_tokio(async move {
            jf.fetch_child_items(
                &sess.server_url,
                &sess.user_id,
                &sess.token,
                Some(&pid),
                None,
                None,
                Some("Audio"),
                300,
            )
            .await
            .unwrap_or_default()
        })
        .await;

        let _ = entity.update(cx, |s, cx| {
            s.music_loading = false;
            s.music_drill_title = Some(title);
            s.music_drill_subtitle = sub;
            s.music_drill_items = items;
            cx.notify();
        });
    })
    .detach();
}

fn drill_into_artist(
    entity: Entity<CrustyFinState>,
    artist_id: String,
    artist_name: String,
    cx: &mut gpui::App,
) {
    let Some(sess) = entity.read(cx).active_session.clone() else {
        return;
    };
    let jf = entity.read(cx).jellyfin.clone();
    entity.update(cx, |s, cx| {
        s.music_loading = true;
        cx.notify();
    });

    cx.spawn(async move |cx| {
        let items = crate::tokio_rt::run_tokio(async move {
            jf.fetch_child_items(
                &sess.server_url,
                &sess.user_id,
                &sess.token,
                None,
                Some(&artist_id),
                None,
                Some("Audio"),
                300,
            )
            .await
            .unwrap_or_default()
        })
        .await;

        let _ = entity.update(cx, |s, cx| {
            s.music_loading = false;
            s.music_drill_title = Some(artist_name);
            s.music_drill_subtitle = Some(format!("{} tracks", items.len()));
            s.music_drill_items = items;
            cx.notify();
        });
    })
    .detach();
}

fn drill_into_genre(entity: Entity<CrustyFinState>, genre_name: String, cx: &mut gpui::App) {
    let Some(sess) = entity.read(cx).active_session.clone() else {
        return;
    };
    let jf = entity.read(cx).jellyfin.clone();
    entity.update(cx, |s, cx| {
        s.music_loading = true;
        cx.notify();
    });

    let g_clone = genre_name.clone();
    cx.spawn(async move |cx| {
        let items = crate::tokio_rt::run_tokio(async move {
            jf.fetch_child_items(
                &sess.server_url,
                &sess.user_id,
                &sess.token,
                None,
                None,
                Some(&g_clone),
                Some("Audio"),
                300,
            )
            .await
            .unwrap_or_default()
        })
        .await;

        let _ = entity.update(cx, |s, cx| {
            s.music_loading = false;
            s.music_drill_title = Some(genre_name);
            s.music_drill_subtitle = Some(format!("{} tracks", items.len()));
            s.music_drill_items = items;
            cx.notify();
        });
    })
    .detach();
}

fn play_container_first_track(entity: Entity<CrustyFinState>, item: MediaItem, cx: &mut gpui::App) {
    let Some(sess) = entity.read(cx).active_session.clone() else {
        return;
    };
    let jf = entity.read(cx).jellyfin.clone();
    let pid = item.id.clone();

    cx.spawn(async move |cx| {
        let first = crate::tokio_rt::run_tokio(async move {
            jf.fetch_child_items(
                &sess.server_url,
                &sess.user_id,
                &sess.token,
                Some(&pid),
                None,
                None,
                Some("Audio"),
                20,
            )
            .await
            .ok()
            .and_then(|v| v.into_iter().next())
        })
        .await;

        if let Some(track) = first {
            let _ = entity.update(cx, |s, cx| {
                s.play_item(track, None, None, None, false, cx);
            });
        }
    })
    .detach();
}

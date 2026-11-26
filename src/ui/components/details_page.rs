use gpui::{
    CursorStyle, Entity, IntoElement, MouseButton, ObjectFit, SharedString, SharedUri, Window,
    div, img, linear_color_stop, linear_gradient, prelude::*, px,
};

use crate::backend::audio_ranker;
use crate::ui::app_state::{ActiveModal, ContextMenuState, CrustyFinState};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{
    self, colors, format_duration_colon, format_end_time, format_runtime_hm, radii,
};

pub fn render_details_page(
    state: &CrustyFinState,
    entity: Entity<CrustyFinState>,
    window: &Window,
) -> impl IntoElement {
    let Some(item) = state.selected_media_for_details.as_ref() else {
        return div().into_any_element();
    };

    let item_play = item.clone();
    let item_watch = item.clone();
    let item_fav = item.clone();
    let item_meta = item.clone();
    let item_edit_id = item.id.clone();
    let item_edit_name = item.title.clone();
    let item_edit_type = item.media_type.clone();
    let item_info_id = item.id.clone();

    let is_series = item
        .media_type
        .as_deref()
        .map(|t| t.eq_ignore_ascii_case("Series"))
        .unwrap_or(false);
    let is_episode = item
        .media_type
        .as_deref()
        .map(|t| t.eq_ignore_ascii_case("Episode"))
        .unwrap_or(false);

    let sources = item.media_sources.as_deref().unwrap_or(&[]);
    let active_source = state
        .selected_media_source_id
        .as_deref()
        .and_then(|sid| sources.iter().find(|s| s.id == sid))
        .or_else(|| sources.first());

    let tracks = active_source
        .map(|s| s.media_streams.as_slice())
        .or(item.media_streams.as_deref())
        .unwrap_or(&[]);

    let ranked_audio = audio_ranker::score_and_rank_audio_tracks(
        item,
        tracks,
        &state.media_prefs.preferred_audio_language,
    );
    let sub_tracks: Vec<_> = tracks
        .iter()
        .filter(|t| t.stream_type.eq_ignore_ascii_case("Subtitle"))
        .collect();

    let active_audio_idx = state
        .selected_audio_stream_index
        .or_else(|| ranked_audio.first().map(|r| r.track.index));
    let active_sub_idx: Option<i32> = match state.selected_subtitle_stream_index {
        Some(explicit) => explicit,
        None => {
            let aud_lang = active_audio_idx.and_then(|idx| {
                tracks
                    .iter()
                    .find(|t| t.index == idx)
                    .and_then(|t| t.language.as_deref())
            });
            audio_ranker::select_preferred_subtitle_track(
                tracks,
                &state.media_prefs.default_subtitle_mode,
                &state.media_prefs.preferred_subtitle_language,
                aud_lang,
            )
        }
    };

    let total_secs = item
        .total_duration_seconds
        .unwrap_or(item.duration_minutes * 60);
    let pos_secs = item.playback_position_seconds.unwrap_or(0);
    let remaining_secs = (total_secs - pos_secs).max(0);
    let ends_at = if !is_series && remaining_secs > 60 {
        format_end_time(remaining_secs)
    } else {
        String::new()
    };

    let is_played = item.is_played.unwrap_or(false);
    let is_fav = item.is_favorite.unwrap_or(false);

    let vw: f32 = window.viewport_size().width.into();
    let vh: f32 = window.viewport_size().height.into();
    let hero_h = (vh * 0.72).clamp(580.0, 700.0);
    let cols_seasons = ((vw - 96.0) / 185.0).floor().clamp(3.0, 7.0) as u16;
    let cols_episodes = ((vw - 96.0) / 330.0).floor().clamp(2.0, 4.0) as u16;
    let season_h = ((vw - 88.0 - (cols_seasons as f32 - 1.0) * 16.0) / cols_seasons as f32).max(120.0) * 1.5;
    let ep_h = ((vw - 88.0 - (cols_episodes as f32 - 1.0) * 16.0) / cols_episodes as f32).max(200.0) * (9.0 / 16.0);
    let backdrop_fallback = item.poster_url.clone();
    let bg_img_uri = if !item.backdrop_url.is_empty() {
        item.backdrop_url.clone()
    } else {
        item.poster_url.clone()
    };

    let st_play = entity.clone();
    let st_watch = entity.clone();
    let st_fav = entity.clone();
    let st_edit = entity.clone();
    let st_info = entity.clone();
    let st_refresh = entity.clone();
    let st_more = entity.clone();
    let st_more_edit = entity.clone();
    let st_more_info = entity.clone();
    let st_more_ref = entity.clone();
    let st_hero_ctx = entity.clone();
    let item_hero_ctx = item.clone();

    let play_source_id = active_source.map(|s| s.id.clone());
    let play_audio = active_audio_idx;
    let play_sub = Some(active_sub_idx);

    div()
        .w_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .pb(px(64.))
        // HERO SECTION
        .child(
            div()
                .id("details-hero-section")
                .relative()
                .w_full()
                .min_h(px(hero_h))
                .flex_shrink_0()
                .overflow_hidden()
                .flex()
                .flex_col()
                .justify_end()
                .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                    cx.stop_propagation();
                    let pos = ev.position;
                    st_hero_ctx.update(cx, |s, cx| {
                        s.context_menu = Some(ContextMenuState {
                            item: item_hero_ctx.clone(),
                            position: pos,
                        });
                        cx.notify();
                    });
                })
                // Explicit-height backdrop container so Taffy resolves cover bounds reliably
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(hero_h))
                        .overflow_hidden()
                        .child(
                            img(SharedUri::from(bg_img_uri))
                                .id(SharedString::from(format!("det-bg-{}", item.id)))
                                .w_full()
                                .h(px(hero_h))
                                .object_fit(ObjectFit::Cover)
                                .with_fallback(move || {
                                    img(SharedUri::from(backdrop_fallback.clone()))
                                        .w_full()
                                        .h(px(hero_h))
                                        .object_fit(ObjectFit::Cover)
                                        .into_any_element()
                                }),
                        ),
                )
                // Top scrim for nav legibility
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(160.))
                        .bg(linear_gradient(
                            180.0,
                            linear_color_stop(gpui::rgba(0x0D0D0FB8), 0.0),
                            linear_color_stop(gpui::rgba(0x0D0D0F00), 1.0),
                        )),
                )
                // Left scrim for text readability
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(hero_h))
                        .bg(linear_gradient(
                            90.0,
                            linear_color_stop(gpui::rgba(0x0D0D0FD9), 0.0),
                            linear_color_stop(gpui::rgba(0x0D0D0F00), 0.72),
                        )),
                )
                // Bottom gradient blending cleanly into #0D0D0F
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(440.))
                        .bg(linear_gradient(
                            0.0,
                            linear_color_stop(gpui::rgba(0x0D0D0FFF), 0.0),
                            linear_color_stop(gpui::rgba(0x0D0D0F00), 1.0),
                        )),
                )
                // Foreground Hero Metadata Stack
                .child(
                    div()
                        .relative()
                        .w_full()
                        .px(px(44.))
                        .pt(px(110.))
                        .pb(px(36.))
                        .flex()
                        .flex_col()
                        .gap(px(14.))
                        .when(is_episode, |col| {
                            let sn = item.season_number.unwrap_or(1);
                            let en = item.episode_number.unwrap_or(1);
                            let sname = item.series_title.as_deref().unwrap_or("SERIES");
                            col.child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(colors::emerald_light())
                                    .child(format!("{} • SEASON {} EPISODE {}", sname.to_uppercase(), sn, en)),
                            )
                        })
                        // Logo PNG or Massive Title
                        .child({
                            let upper = item.title.to_uppercase();
                            let title_elem = {
                                let t = upper.clone();
                                move || {
                                    div()
                                        .max_w(px(820.))
                                        .text_size(px(44.))
                                        .line_height(px(48.))
                                        .font_weight(gpui::FontWeight::BLACK)
                                        .text_color(colors::white())
                                        .child(t.clone())
                                        .into_any_element()
                                }
                            };
                            if let Some(logo) = item.logo_url.clone().filter(|u| !u.is_empty()) {
                                let loading_t = title_elem.clone();
                                let fallback_t = title_elem;
                                div()
                                    .max_w(px(520.))
                                    .h(px(110.))
                                    .flex()
                                    .items_end()
                                    .justify_start()
                                    .overflow_hidden()
                                    .child(
                                        img(SharedUri::from(logo))
                                            .id(SharedString::from(format!("det-logo-{}", item.id)))
                                            .h(px(108.))
                                            .max_w(px(500.))
                                            .object_fit(ObjectFit::Contain)
                                            .with_loading(loading_t)
                                            .with_fallback(fallback_t),
                                    )
                                    .into_any_element()
                            } else {
                                title_elem()
                            }
                        })
                        // Metadata Bar: Year • Duration • Rating badge • ★ Community • Mono Resolution • Ends at
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(12.))
                                .when(item.year > 0, |r| {
                                    r.child(
                                        div()
                                            .text_size(px(13.))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(colors::text_secondary())
                                            .child(item.year.to_string()),
                                    )
                                })
                                .when(item.duration_minutes > 0, |r| {
                                    r.child(
                                        div()
                                            .text_size(px(13.))
                                            .text_color(colors::text_secondary())
                                            .child(format_runtime_hm(item.duration_minutes)),
                                    )
                                })
                                .when_some(item.official_rating.as_ref().filter(|r| !r.is_empty()), |r, off| {
                                    r.child(
                                        div()
                                            .px(px(8.))
                                            .py(px(2.))
                                            .rounded(px(5.))
                                            .bg(gpui::rgba(0xFFFFFF12))
                                            .border_1()
                                            .border_color(colors::border_medium())
                                            .text_size(px(11.))
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(colors::text_secondary())
                                            .child(off.clone()),
                                    )
                                })
                                .when_some(item.community_rating, |r, score| {
                                    r.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(4.))
                                            .text_size(px(13.))
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(colors::amber_light())
                                            .child(icon(IconName::StarFilled, 13., colors::amber_light()))
                                            .child(format!("{:.1}", score)),
                                    )
                                })
                                .when(!item.resolution.is_empty(), |r| {
                                    r.child(
                                        div()
                                            .px(px(8.))
                                            .py(px(2.))
                                            .rounded(px(5.))
                                            .bg(gpui::rgba(0xFFFFFF12))
                                            .border_1()
                                            .border_color(colors::border_subtle())
                                            .font_family(theme::FONT_MONO)
                                            .text_size(px(11.))
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(colors::white())
                                            .child(item.resolution.clone()),
                                    )
                                })
                                .when(!ends_at.is_empty(), |r| {
                                    r.child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(colors::text_muted())
                                            .child(ends_at),
                                    )
                                }),
                        )
                        // Primary Action Row: Play pill + 44x44 circles + 3-dots popover
                        .child(
                            div()
                                .relative()
                                .pt(px(4.))
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(
                                    div()
                                        .id("details-play-btn")
                                        .cursor(CursorStyle::PointingHand)
                                        .h(px(44.))
                                        .px(px(28.))
                                        .rounded(radii::pill())
                                        .bg(colors::white())
                                        .hover(|s| s.bg(gpui::rgba(0xFFFFFFE0)))
                                        .shadow_lg()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.))
                                        .text_size(px(14.))
                                        .font_weight(gpui::FontWeight::EXTRA_BOLD)
                                        .text_color(colors::black())
                                        .on_click(move |_, _, cx| {
                                            st_play.update(cx, |s, cx| {
                                                s.play_item(
                                                    item_play.clone(),
                                                    play_source_id.clone(),
                                                    play_audio,
                                                    play_sub,
                                                    true,
                                                    cx,
                                                );
                                            });
                                        })
                                        .child(icon(IconName::PlayFilled, 15., colors::black()))
                                        .child(if pos_secs > 15 { "Resume" } else { "Play" }),
                                )
                                // Mark Watched circle 44x44
                                .child(circle_action_btn(
                                    "det-watched-btn",
                                    if is_played {
                                        IconName::CheckCircle2
                                    } else {
                                        IconName::Check
                                    },
                                    if is_played {
                                        colors::emerald_light()
                                    } else {
                                        colors::white()
                                    },
                                    if is_played {
                                        colors::emerald_tint()
                                    } else {
                                        gpui::rgba(0xFFFFFF12).into()
                                    },
                                    if is_played {
                                        colors::emerald_border()
                                    } else {
                                        colors::border_medium()
                                    },
                                    move |cx| {
                                        st_watch.update(cx, |s, cx| {
                                            s.toggle_watched(item_watch.clone(), cx);
                                        });
                                    },
                                ))
                                // Favorite circle 44x44
                                .child(circle_action_btn(
                                    "det-fav-btn",
                                    if is_fav {
                                        IconName::HeartFilled
                                    } else {
                                        IconName::Heart
                                    },
                                    if is_fav { colors::rose() } else { colors::white() },
                                    if is_fav {
                                        colors::rose_tint()
                                    } else {
                                        gpui::rgba(0xFFFFFF12).into()
                                    },
                                    if is_fav {
                                        colors::rose_border()
                                    } else {
                                        colors::border_medium()
                                    },
                                    move |cx| {
                                        st_fav.update(cx, |s, cx| {
                                            s.toggle_favorite(item_fav.clone(), cx);
                                        });
                                    },
                                ))
                                // Edit images circle 44x44
                                .child(circle_action_btn(
                                    "det-edit-img-btn",
                                    IconName::Image,
                                    colors::white(),
                                    gpui::rgba(0xFFFFFF12).into(),
                                    colors::border_medium(),
                                    move |cx| {
                                        st_edit.update(cx, |s, cx| {
                                            s.active_modal = Some(ActiveModal::EditImages {
                                                item_id: item_edit_id.clone(),
                                                item_name: item_edit_name.clone(),
                                                item_type: item_edit_type.clone(),
                                            });
                                            cx.notify();
                                        });
                                    },
                                ))
                                // Media Info circle 44x44
                                .child(circle_action_btn(
                                    "det-info-btn",
                                    IconName::Info,
                                    colors::white(),
                                    gpui::rgba(0xFFFFFF12).into(),
                                    colors::border_medium(),
                                    move |cx| {
                                        st_info.update(cx, |s, cx| {
                                            s.active_modal =
                                                Some(ActiveModal::MediaInfo(item_info_id.clone()));
                                            cx.notify();
                                        });
                                    },
                                ))
                                // Refresh Metadata circle 44x44
                                .child(circle_action_btn(
                                    "det-refresh-btn",
                                    IconName::RefreshCw,
                                    colors::white(),
                                    gpui::rgba(0xFFFFFF12).into(),
                                    colors::border_medium(),
                                    move |cx| {
                                        st_refresh.update(cx, |s, cx| {
                                            s.refresh_metadata_for(item_meta.clone(), cx);
                                        });
                                    },
                                ))
                                // 3-dots More button
                                .child(
                                    div()
                                        .relative()
                                        .child(circle_action_btn(
                                            "det-more-btn",
                                            IconName::MoreVertical,
                                            colors::white(),
                                            gpui::rgba(0xFFFFFF12).into(),
                                            colors::border_medium(),
                                            move |cx| {
                                                st_more.update(cx, |s, cx| {
                                                    s.details_more_menu_open =
                                                        !s.details_more_menu_open;
                                                    cx.notify();
                                                });
                                            },
                                        ))
                                        .when(state.details_more_menu_open, |wrap| {
                                            let eid = item.id.clone();
                                            let ename = item.title.clone();
                                            let etype = item.media_type.clone();
                                            let iid = item.id.clone();
                                            let ritem = item.clone();
                                            wrap.child(
                                                div()
                                                    .id("det-more-popover")
                                                    .absolute()
                                                    .top(px(50.))
                                                    .left_0()
                                                    .w(px(200.))
                                                    .p(px(6.))
                                                    .rounded(radii::control())
                                                    .bg(gpui::rgb(0x16161B))
                                                    .border_1()
                                                    .border_color(colors::border_medium())
                                                    .shadow_lg()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(2.))
                                                    .child(more_menu_row(
                                                        "more-edit",
                                                        IconName::Image,
                                                        "Edit images",
                                                        move |cx| {
                                                            st_more_edit.update(cx, |s, cx| {
                                                                s.details_more_menu_open = false;
                                                                s.active_modal =
                                                                    Some(ActiveModal::EditImages {
                                                                        item_id: eid.clone(),
                                                                        item_name: ename.clone(),
                                                                        item_type: etype.clone(),
                                                                    });
                                                                cx.notify();
                                                            });
                                                        },
                                                    ))
                                                    .child(more_menu_row(
                                                        "more-info",
                                                        IconName::Info,
                                                        "Media Info",
                                                        move |cx| {
                                                            st_more_info.update(cx, |s, cx| {
                                                                s.details_more_menu_open = false;
                                                                s.active_modal = Some(
                                                                    ActiveModal::MediaInfo(
                                                                        iid.clone(),
                                                                    ),
                                                                );
                                                                cx.notify();
                                                            });
                                                        },
                                                    ))
                                                    .child(more_menu_row(
                                                        "more-refresh",
                                                        IconName::RefreshCw,
                                                        "Refresh metadata",
                                                        move |cx| {
                                                            st_more_ref.update(cx, |s, cx| {
                                                                s.details_more_menu_open = false;
                                                                s.refresh_metadata_for(
                                                                    ritem.clone(),
                                                                    cx,
                                                                );
                                                            });
                                                        },
                                                    )),
                                            )
                                        }),
                                ),
                        )
                        // Tagline & Overview & Genre pills
                        .when_some(item.tagline.clone().filter(|t| !t.is_empty()), |col, tag| {
                            col.child(
                                div()
                                    .max_w(px(760.))
                                    .text_size(px(14.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(colors::emerald_light())
                                    .child(tag),
                            )
                        })
                        .when(!item.overview.is_empty(), |col| {
                            col.child(
                                div()
                                    .max_w(px(780.))
                                    .text_size(px(14.))
                                    .line_height(px(22.))
                                    .text_color(colors::text_secondary())
                                    .child(item.overview.clone()),
                            )
                        })
                        .when(!item.genres.is_empty(), |col| {
                            col.child(
                                div()
                                    .pt(px(2.))
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(8.))
                                    .children(item.genres.iter().map(|g| {
                                        div()
                                            .px(px(12.))
                                            .py(px(4.))
                                            .rounded(radii::pill())
                                            .bg(colors::pill_surface())
                                            .border_1()
                                            .border_color(colors::border_subtle())
                                            .text_size(px(11.))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(colors::text_secondary())
                                            .child(g.clone())
                                    })),
                            )
                        }),
                ),
        )
        // VERSION / AUDIO / SUBTITLE TRACK PANEL
        .when(
            !sources.is_empty() || !ranked_audio.is_empty() || !sub_tracks.is_empty(),
            |col| {
                col.child(
                    div()
                        .px(px(44.))
                        .mt(px(8.))
                        .child(
                            div()
                                .p(px(22.))
                                .rounded(radii::details_card())
                                .bg(colors::details_card_bg())
                                .border_1()
                                .border_color(colors::border_subtle())
                                .grid()
                                .grid_cols(3)
                                .gap(px(20.))
                                // Column 1: Video Versions
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(10.))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(8.))
                                                .text_size(px(12.))
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(colors::text_muted())
                                                .child(icon(IconName::FileVideo, 14., colors::text_muted()))
                                                .child("VIDEO VERSIONS"),
                                        )
                                        .children(sources.iter().map(|src| {
                                            let active = active_source
                                                .map(|a| a.id == src.id)
                                                .unwrap_or(false);
                                            let sid = src.id.clone();
                                            let st_src = entity.clone();
                                            let label = if src.name.is_empty() {
                                                src.container
                                                    .clone()
                                                    .unwrap_or_else(|| "Primary".into())
                                            } else {
                                                src.name.clone()
                                            };
                                            track_select_row(
                                                SharedString::from(format!("vsrc-{}", src.id)),
                                                label,
                                                None,
                                                active,
                                                move |cx| {
                                                    st_src.update(cx, |s, cx| {
                                                        s.selected_media_source_id = Some(sid.clone());
                                                        s.selected_audio_stream_index = None;
                                                        s.selected_subtitle_stream_index = None;
                                                        cx.notify();
                                                    });
                                                },
                                            )
                                        }))
                                        .when(sources.is_empty(), |c| {
                                            c.child(
                                                div()
                                                    .text_size(px(12.))
                                                    .text_color(colors::text_subtle())
                                                    .child("Default Direct Stream"),
                                            )
                                        }),
                                )
                                // Column 2: Preferred Audio Track
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(10.))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(8.))
                                                .text_size(px(12.))
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(colors::text_muted())
                                                .child(icon(IconName::Volume2, 14., colors::text_muted()))
                                                .child("PREFERRED AUDIO TRACK"),
                                        )
                                        .children(ranked_audio.iter().take(6).map(|rt| {
                                            let idx = rt.track.index;
                                            let active = active_audio_idx == Some(idx);
                                            let st_aud = entity.clone();
                                            let badge = if rt.is_original {
                                                Some(("Native", true))
                                            } else if rt.is_dub {
                                                Some(("Dub", false))
                                            } else {
                                                None
                                            };
                                            let label = rt
                                                .track
                                                .display_title
                                                .clone()
                                                .unwrap_or_else(|| rt.track.codec.to_uppercase());
                                            track_select_row(
                                                SharedString::from(format!("aud-{}", idx)),
                                                label,
                                                badge,
                                                active,
                                                move |cx| {
                                                    st_aud.update(cx, |s, cx| {
                                                        s.selected_audio_stream_index = Some(idx);
                                                        cx.notify();
                                                    });
                                                },
                                            )
                                        }))
                                        .when(ranked_audio.is_empty(), |c| {
                                            c.child(
                                                div()
                                                    .text_size(px(12.))
                                                    .text_color(colors::text_subtle())
                                                    .child("No audio track list"),
                                            )
                                        }),
                                )
                                // Column 3: Preferred Subtitles
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(10.))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(8.))
                                                .text_size(px(12.))
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(colors::text_muted())
                                                .child(icon(IconName::Subtitles, 14., colors::text_muted()))
                                                .child("PREFERRED SUBTITLES"),
                                        )
                                        .child({
                                            let active = active_sub_idx.is_none();
                                            let st_sub_off = entity.clone();
                                            track_select_row(
                                                "sub-off".into(),
                                                "Off / No Subtitles".to_string(),
                                                None,
                                                active,
                                                move |cx| {
                                                    st_sub_off.update(cx, |s, cx| {
                                                        s.selected_subtitle_stream_index =
                                                            Some(None);
                                                        cx.notify();
                                                    });
                                                },
                                            )
                                        })
                                        .children(sub_tracks.iter().take(5).map(|st_tr| {
                                            let idx = st_tr.index;
                                            let active = active_sub_idx == Some(idx);
                                            let st_sub = entity.clone();
                                            let badge = if st_tr.is_forced.unwrap_or(false) {
                                                Some(("Forced", false))
                                            } else {
                                                None
                                            };
                                            let label = st_tr
                                                .display_title
                                                .clone()
                                                .unwrap_or_else(|| {
                                                    st_tr
                                                        .language
                                                        .clone()
                                                        .unwrap_or_else(|| "Subtitles".into())
                                                });
                                            track_select_row(
                                                SharedString::from(format!("sub-{}", idx)),
                                                label,
                                                badge,
                                                active,
                                                move |cx| {
                                                    st_sub.update(cx, |s, cx| {
                                                        s.selected_subtitle_stream_index =
                                                            Some(Some(idx));
                                                        cx.notify();
                                                    });
                                                },
                                            )
                                        })),
                                ),
                        ),
                )
            },
        )
        // SEASONS GRID (for Series)
        .when(!state.details_seasons.is_empty(), |col| {
            col.child(
                div()
                    .px(px(44.))
                    .mt(px(32.))
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(gpui::FontWeight::EXTRA_BOLD)
                            .text_color(colors::text_muted())
                            .child("SEASONS"),
                    )
                    .child(
                        div()
                            .grid()
                            .grid_cols(cols_seasons)
                            .gap(px(16.))
                            .children(state.details_seasons.iter().map(|season| {
                                let selected = state
                                    .selected_season_id
                                    .as_deref()
                                    .map(|s| s == season.id)
                                    .unwrap_or(false);
                                let sid = season.id.clone();
                                let ser_id = season.series_id.clone();
                                let sname = season.name.clone();
                                let is_s_played = season.is_played.unwrap_or(false);
                                let st_sel = entity.clone();
                                let st_edit_s = entity.clone();

                                div()
                                    .id(SharedString::from(format!("season-card-{}", season.id)))
                                    .cursor(CursorStyle::PointingHand)
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.))
                                    .on_click(move |_, _, cx| {
                                        st_sel.update(cx, |s, cx| {
                                            s.select_season(ser_id.clone(), sid.clone(), cx);
                                        });
                                    })
                                    .child(
                                        div()
                                            .relative()
                                            .w_full()
                                            .h(px(season_h))
                                            .rounded(radii::media_card())
                                            .bg(colors::card_placeholder())
                                            .border_2()
                                            .border_color(if selected {
                                                colors::white()
                                            } else {
                                                colors::border_subtle()
                                            })
                                            .overflow_hidden()
                                            .child(
                                                img(SharedUri::from(
                                                    season.poster_url.clone().unwrap_or_default(),
                                                ))
                                                .size_full()
                                                .rounded(radii::media_card())
                                                .object_fit(ObjectFit::Cover),
                                            )
                                            .when(selected, |d| {
                                                d.child(
                                                    div()
                                                        .absolute()
                                                        .top(px(10.))
                                                        .left(px(10.))
                                                        .px(px(9.))
                                                        .py(px(3.))
                                                        .rounded(radii::pill())
                                                        .bg(colors::white())
                                                        .text_size(px(10.))
                                                        .font_weight(gpui::FontWeight::EXTRA_BOLD)
                                                        .text_color(colors::black())
                                                        .child("Selected"),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .absolute()
                                                    .top(px(10.))
                                                    .right(px(10.))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(5.))
                                                    .child({
                                                        let sid2 = season.id.clone();
                                                        let sname2 = sname.clone();
                                                        div()
                                                            .id(SharedString::from(format!("s-ed-{}", sid2)))
                                                            .cursor(CursorStyle::PointingHand)
                                                            .size(px(26.))
                                                            .rounded(radii::pill())
                                                            .bg(gpui::rgba(0x00000090))
                                                            .border_1()
                                                            .border_color(colors::border_medium())
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .on_click(move |_, _, cx| {
                                                                cx.stop_propagation();
                                                                st_edit_s.update(cx, |s, cx| {
                                                                    s.active_modal = Some(
                                                                        ActiveModal::EditImages {
                                                                            item_id: sid2.clone(),
                                                                            item_name: sname2.clone(),
                                                                            item_type: Some("Season".into()),
                                                                        },
                                                                    );
                                                                    cx.notify();
                                                                });
                                                            })
                                                            .child(icon(IconName::Image, 11., colors::white()))
                                                    })
                                                    .when(is_s_played, |d| {
                                                        d.child(
                                                            div()
                                                                .size(px(26.))
                                                                .rounded(radii::pill())
                                                                .bg(colors::emerald_tint())
                                                                .border_1()
                                                                .border_color(colors::emerald_border())
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .child(icon(IconName::Check, 12., colors::emerald_light())),
                                                        )
                                                    }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(colors::white())
                                            .truncate()
                                            .child(sname),
                                    )
                            })),
                    ),
            )
        })
        // EPISODES GRID
        .when(!state.details_episodes.is_empty(), |col| {
            col.child(
                div()
                    .px(px(44.))
                    .mt(px(28.))
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(colors::white())
                            .child("Episodes"),
                    )
                    .child(
                        div()
                            .grid()
                            .grid_cols(cols_episodes)
                            .gap(px(16.))
                            .children(state.details_episodes.iter().map(|ep| {
                                let ep_play = ep.clone();
                                let ep_watch = ep.clone();
                                let ep_ctx = ep.clone();
                                let st_ep_play = entity.clone();
                                let st_ep_watch = entity.clone();
                                let st_ep_edit = entity.clone();
                                let st_ep_ctx = entity.clone();
                                let thumb = ep
                                    .thumb_url
                                    .clone()
                                    .filter(|u| !u.is_empty())
                                    .unwrap_or_else(|| ep.backdrop_url.clone());
                                let ep_badge = format!("EP {}", ep.episode_number.unwrap_or(1));
                                let dur = format_duration_colon(
                                    ep.total_duration_seconds
                                        .unwrap_or(ep.duration_minutes * 60),
                                );
                                let is_ep_played = ep.is_played.unwrap_or(false);
                                let ep_id = ep.id.clone();
                                let ep_name = ep.title.clone();
                                let grp: SharedString = format!("ep-grp-{}", ep.id).into();

                                div()
                                    .id(SharedString::from(format!("ep-wrap-{}", ep.id)))
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("ep-card-{}", ep.id)))
                                            .group(grp.clone())
                                            .cursor(CursorStyle::PointingHand)
                                            .relative()
                                            .w_full()
                                            .h(px(ep_h))
                                            .rounded(radii::media_card())
                                            .bg(colors::card_placeholder())
                                            .border_1()
                                            .border_color(colors::border_subtle())
                                            .hover(|s| s.border_color(colors::border_strong()))
                                            .overflow_hidden()
                                            .on_click(move |_, _, cx| {
                                                st_ep_play.update(cx, |s, cx| {
                                                    s.play_item(ep_play.clone(), None, None, None, true, cx);
                                                });
                                            })
                                            .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                                                cx.stop_propagation();
                                                let pos = ev.position;
                                                st_ep_ctx.update(cx, |s, cx| {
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
                                                    .top(px(10.))
                                                    .left(px(10.))
                                                    .px(px(8.))
                                                    .py(px(3.))
                                                    .rounded(radii::pill())
                                                    .bg(colors::cream_badge())
                                                    .font_family(theme::FONT_MONO)
                                                    .text_size(px(10.))
                                                    .font_weight(gpui::FontWeight::EXTRA_BOLD)
                                                    .text_color(colors::black())
                                                    .child(ep_badge),
                                            )
                                            .child(
                                                div()
                                                    .absolute()
                                                    .top(px(10.))
                                                    .right(px(10.))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(5.))
                                                    .child(
                                                        div()
                                                            .id(SharedString::from(format!("ep-ed-{}", ep_id)))
                                                            .cursor(CursorStyle::PointingHand)
                                                            .size(px(26.))
                                                            .rounded(radii::pill())
                                                            .bg(gpui::rgba(0x00000090))
                                                            .border_1()
                                                            .border_color(colors::border_medium())
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .on_click(move |_, _, cx| {
                                                                cx.stop_propagation();
                                                                st_ep_edit.update(cx, |s, cx| {
                                                                    s.active_modal = Some(
                                                                        ActiveModal::EditImages {
                                                                            item_id: ep_id.clone(),
                                                                            item_name: ep_name.clone(),
                                                                            item_type: Some("Episode".into()),
                                                                        },
                                                                    );
                                                                    cx.notify();
                                                                });
                                                            })
                                                            .child(icon(IconName::Image, 11., colors::white())),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(SharedString::from(format!("ep-watch-{}", ep.id)))
                                                            .cursor(CursorStyle::PointingHand)
                                                            .size(px(26.))
                                                            .rounded(radii::pill())
                                                            .bg(if is_ep_played {
                                                                colors::emerald_tint()
                                                            } else {
                                                                gpui::rgba(0x00000090).into()
                                                            })
                                                            .border_1()
                                                            .border_color(if is_ep_played {
                                                                colors::emerald_border()
                                                            } else {
                                                                colors::border_medium()
                                                            })
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .on_click(move |_, _, cx| {
                                                                cx.stop_propagation();
                                                                st_ep_watch.update(cx, |s, cx| {
                                                                    s.toggle_watched(ep_watch.clone(), cx);
                                                                });
                                                            })
                                                            .child(icon(
                                                                IconName::Check,
                                                                12.,
                                                                if is_ep_played {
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
                                                    .bg(gpui::rgba(0x000000B8))
                                                    .font_family(theme::FONT_MONO)
                                                    .text_size(px(10.))
                                                    .text_color(colors::white())
                                                    .child(dur),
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
                                                            .size(px(44.))
                                                            .rounded(radii::pill())
                                                            .bg(colors::white())
                                                            .shadow_lg()
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .child(icon(IconName::PlayFilled, 16., colors::black())),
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
                                                    .child(ep.title.clone()),
                                            )
                                            .when(!ep.overview.is_empty(), |d| {
                                                d.child(
                                                    div()
                                                        .text_size(px(11.))
                                                        .text_color(colors::text_muted())
                                                        .max_h(px(32.))
                                                        .overflow_hidden()
                                                        .child(ep.overview.clone()),
                                                )
                                            }),
                                    )
                            })),
                    ),
            )
        })
        // CAST & CREW HORIZONTAL SCROLLER
        .when_some(item.people.as_ref().filter(|p| !p.is_empty()), |col, people| {
            col.child(
                div()
                    .px(px(44.))
                    .mt(px(32.))
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(colors::white())
                            .child("Cast & Crew"),
                    )
                    .child(
                        div()
                            .id("det-cast-scroll")
                            .w_full()
                            .overflow_x_scroll()
                            .pb(px(6.))
                            .flex()
                            .flex_row()
                            .gap(px(14.))
                            .children(people.iter().take(20).map(|person| {
                                let primary = person.image_url.clone().unwrap_or_default();
                                let fallback = person.fallback_image_url.clone().unwrap_or_default();
                                let initials = person
                                    .name
                                    .split_whitespace()
                                    .filter_map(|w| w.chars().next())
                                    .take(2)
                                    .collect::<String>()
                                    .to_uppercase();
                                let role = person
                                    .role
                                    .clone()
                                    .or_else(|| person.member_type.clone())
                                    .unwrap_or_default();

                                div()
                                    .w(px(150.))
                                    .flex_shrink_0()
                                    .p(px(14.))
                                    .rounded(radii::details_card())
                                    .bg(colors::cast_card_bg())
                                    .border_1()
                                    .border_color(colors::border_subtle())
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap(px(10.))
                                    .child(
                                        div()
                                            .size(px(96.))
                                            .rounded(radii::pill())
                                            .bg(colors::card_placeholder())
                                            .border_1()
                                            .border_color(colors::border_subtle())
                                            .overflow_hidden()
                                            .child(
                                                img(SharedUri::from(primary))
                                                    .size_full()
                                                    .rounded(radii::pill())
                                                    .object_fit(ObjectFit::Cover)
                                                    .with_fallback(move || {
                                                        if !fallback.is_empty() {
                                                            let init2 = initials.clone();
                                                            img(SharedUri::from(fallback.clone()))
                                                                .size_full()
                                                                .rounded(radii::pill())
                                                                .object_fit(ObjectFit::Cover)
                                                                .with_fallback(move || {
                                                                    div()
                                                                        .size_full()
                                                                        .flex()
                                                                        .items_center()
                                                                        .justify_center()
                                                                        .text_size(px(22.))
                                                                        .font_weight(gpui::FontWeight::BOLD)
                                                                        .text_color(colors::text_muted())
                                                                        .child(init2.clone())
                                                                        .into_any_element()
                                                                })
                                                                .into_any_element()
                                                        } else {
                                                            div()
                                                                .size_full()
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .text_size(px(22.))
                                                                .font_weight(gpui::FontWeight::BOLD)
                                                                .text_color(colors::text_muted())
                                                                .child(initials.clone())
                                                                .into_any_element()
                                                        }
                                                    }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .gap(px(2.))
                                            .child(
                                                div()
                                                    .w_full()
                                                    .text_center()
                                                    .text_size(px(13.))
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(colors::white())
                                                    .truncate()
                                                    .child(person.name.clone()),
                                            )
                                            .when(!role.is_empty(), |d| {
                                                d.child(
                                                    div()
                                                        .w_full()
                                                        .text_center()
                                                        .text_size(px(11.))
                                                        .text_color(colors::text_muted())
                                                        .truncate()
                                                        .child(role),
                                                )
                                            }),
                                    )
                            })),
                    ),
            )
        })
        .into_any_element()
}

fn circle_action_btn(
    id: &'static str,
    ic: IconName,
    icon_color: gpui::Hsla,
    bg: gpui::Hsla,
    border: gpui::Hsla,
    on_click: impl Fn(&mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .size(px(44.))
        .rounded(radii::pill())
        .bg(bg)
        .border_1()
        .border_color(border)
        .hover(|s| s.bg(gpui::rgba(0xFFFFFF22)).border_color(colors::border_strong()))
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, _, cx| on_click(cx))
        .child(icon(ic, 16., icon_color))
}

fn more_menu_row(
    id: &'static str,
    ic: IconName,
    label: &'static str,
    on_click: impl Fn(&mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .px(px(10.))
        .py(px(8.))
        .rounded(px(8.))
        .hover(|s| s.bg(colors::pill_hover()).text_color(colors::white()))
        .flex()
        .items_center()
        .gap(px(9.))
        .text_size(px(13.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(colors::text_secondary())
        .on_click(move |_, _, cx| on_click(cx))
        .child(icon(ic, 14., colors::text_muted()))
        .child(label)
}

fn track_select_row(
    id: SharedString,
    label: String,
    badge: Option<(&'static str, bool)>,
    active: bool,
    on_click: impl Fn(&mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .px(px(12.))
        .py(px(9.))
        .rounded(radii::control())
        .bg(if active {
            gpui::rgba(0xFFFFFF18)
        } else {
            gpui::rgba(0xFFFFFF06)
        })
        .border_1()
        .border_color(if active {
            colors::border_strong()
        } else {
            colors::border_faint()
        })
        .hover(|s| s.bg(gpui::rgba(0xFFFFFF14)))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .on_click(move |_, _, cx| on_click(cx))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.))
                .font_weight(if active {
                    gpui::FontWeight::SEMIBOLD
                } else {
                    gpui::FontWeight::MEDIUM
                })
                .text_color(if active {
                    colors::white()
                } else {
                    colors::text_secondary()
                })
                .truncate()
                .child(label),
        )
        .when_some(badge, |r, (btxt, is_emerald)| {
            r.child(
                div()
                    .px(px(7.))
                    .py(px(2.))
                    .rounded(radii::pill())
                    .bg(if is_emerald {
                        colors::emerald_tint()
                    } else {
                        colors::amber_tint()
                    })
                    .border_1()
                    .border_color(if is_emerald {
                        colors::emerald_border()
                    } else {
                        colors::amber_border()
                    })
                    .text_size(px(10.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(if is_emerald {
                        colors::emerald_light()
                    } else {
                        colors::amber_light()
                    })
                    .child(btxt),
            )
        })
}

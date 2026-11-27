use gpui::{
    Animation, AnimationExt, CursorStyle, Entity, IntoElement, IsZero, MouseButton, ObjectFit,
    SharedString, SharedUri, div, img, linear_color_stop, linear_gradient, prelude::*, px,
};
use std::time::Duration;

use crate::backend::audio_ranker;
use crate::backend::metadata::{season_to_media_item, truncate_text_at_word};
use crate::ui::app_state::{ActiveModal, ContextMenuState, CrustyFinState};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{
    self, DisplayMetrics, colors, format_duration_colon, format_end_time, format_runtime_hm,
    hover_glow, hover_pill_layer, lerp_f32, lerp_hsla, radii,
};
use crate::ui::transitions;
use crate::ui::widgets::cover_image::{circle_avatar_img, cover_img};

pub fn render_details_page(
    state: &CrustyFinState,
    entity: Entity<CrustyFinState>,
    metrics: &DisplayMetrics,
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

    let hero_h = metrics.details_hero_height;
    let pad_x = metrics.page_pad_x;
    let gap = metrics.s(16.0);
    let usable_w = (metrics.vw - pad_x * 2.0).max(720.0);
    let cols_seasons = metrics.poster_cols;
    let cols_episodes = metrics.wide_cols;
    let season_h = ((usable_w - (cols_seasons as f32 - 1.0) * gap) / cols_seasons as f32)
        .max(120.0)
        * 1.5;
    let season_h = season_h.round();
    let ep_h = ((usable_w - (cols_episodes as f32 - 1.0) * gap) / cols_episodes as f32)
        .max(200.0)
        * (9.0 / 16.0);
    let ep_h = ep_h.round();
    let ui_scale = metrics.scale;
    let play_h = metrics.btn_h;
    let play_px = metrics.btn_px;
    let circle_sz = metrics.circle_btn;
    let sec_title_px = metrics.section_title_px;
    let card_title_px = metrics.card_title_px;
    let card_sub_px = metrics.card_sub_px;
    let play_hover_t = transitions::is_hover_animated("details-play-btn");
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
                // Top scrim melting seamlessly under transparent Top Nav
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(195.))
                        .bg(linear_gradient(
                            180.0,
                            linear_color_stop(gpui::rgba(0x0D0D0FB0), 0.0),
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
                        .h(px(460.))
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
                        .px(px(pad_x))
                        .pt(px(metrics.nav_height + 42.0))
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
                        // Primary Action Row (fixed height + zero-layout-shift floating hover layers)
                        .child(
                            div()
                                .relative()
                                .pt(px(metrics.s(4.)))
                                .h(px(play_h.max(circle_sz) + metrics.s(4.)))
                                .flex()
                                .items_center()
                                .gap(px(metrics.s(10.)))
                                .child(
                                    div()
                                        .id("details-play-btn")
                                        .cursor(CursorStyle::PointingHand)
                                        .relative()
                                        .h(px(play_h))
                                        .px(px(play_px))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(metrics.s(10.)))
                                        .text_size(px(metrics.s(14.)))
                                        .font_weight(gpui::FontWeight::EXTRA_BOLD)
                                        .text_color(colors::black())
                                        .on_hover(|hovered, window, cx| {
                                            transitions::set_target(
                                                "details-play-btn",
                                                if *hovered { 1.0 } else { 0.0 },
                                                175,
                                                window,
                                                cx,
                                            );
                                        })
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
                                        .child(hover_pill_layer(
                                            play_hover_t,
                                            2.5 * ui_scale,
                                            radii::pill(),
                                            lerp_hsla(
                                                colors::white(),
                                                gpui::rgb(0xF6F6FB).into(),
                                                play_hover_t,
                                            ),
                                            colors::white(),
                                            colors::white(),
                                            1.15,
                                        ))
                                        .child(icon(IconName::PlayFilled, metrics.s(15.), colors::black()))
                                        .child(if pos_secs > 15 { "Resume" } else { "Play" }),
                                )
                                // Mark Watched circle
                                .child(circle_action_btn(
                                    "det-watched-btn",
                                    circle_sz,
                                    ui_scale,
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
                                // Favorite circle
                                .child(circle_action_btn(
                                    "det-fav-btn",
                                    circle_sz,
                                    ui_scale,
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
                                // Edit images circle
                                .child(circle_action_btn(
                                    "det-edit-img-btn",
                                    circle_sz,
                                    ui_scale,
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
                                // Edit metadata circle
                                .child({
                                    let st_em = entity.clone();
                                    let iid = item.id.clone();
                                    let iname = item.title.clone();
                                    let itype = item.media_type.clone();
                                    circle_action_btn(
                                        "det-edit-meta-btn",
                                        circle_sz,
                                        ui_scale,
                                        IconName::Edit3,
                                        colors::white(),
                                        gpui::rgba(0xFFFFFF12).into(),
                                        colors::border_medium(),
                                        move |cx| {
                                            st_em.update(cx, |s, cx| {
                                                s.active_modal = Some(ActiveModal::EditMetadata {
                                                    item_id: iid.clone(),
                                                    item_name: iname.clone(),
                                                    item_type: itype.clone(),
                                                    initial_identify: false,
                                                });
                                                cx.notify();
                                            });
                                        },
                                    )
                                })
                                // Identify circle
                                .child({
                                    let st_id = entity.clone();
                                    let iid = item.id.clone();
                                    let iname = item.title.clone();
                                    let itype = item.media_type.clone();
                                    circle_action_btn(
                                        "det-identify-btn",
                                        circle_sz,
                                        ui_scale,
                                        IconName::Search,
                                        colors::white(),
                                        gpui::rgba(0xFFFFFF12).into(),
                                        colors::border_medium(),
                                        move |cx| {
                                            st_id.update(cx, |s, cx| {
                                                s.active_modal = Some(ActiveModal::EditMetadata {
                                                    item_id: iid.clone(),
                                                    item_name: iname.clone(),
                                                    item_type: itype.clone(),
                                                    initial_identify: true,
                                                });
                                                cx.notify();
                                            });
                                        },
                                    )
                                })
                                // Media Info circle
                                .child(circle_action_btn(
                                    "det-info-btn",
                                    circle_sz,
                                    ui_scale,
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
                                // Refresh Metadata circle
                                .child(circle_action_btn(
                                    "det-refresh-btn",
                                    circle_sz,
                                    ui_scale,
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
                                        .when(state.details_more_menu_open, |d| {
                                            d.on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation();
                                            })
                                        })
                                        .child(circle_action_btn(
                                            "det-more-btn",
                                            circle_sz,
                                            ui_scale,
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
                                            let eid_m = item.id.clone();
                                            let ename_m = item.title.clone();
                                            let etype_m = item.media_type.clone();
                                            let eid_i = item.id.clone();
                                            let ename_i = item.title.clone();
                                            let etype_i = item.media_type.clone();
                                            let st_more_em = entity.clone();
                                            let st_more_id = entity.clone();
                                            let iid = item.id.clone();
                                            let ritem = item.clone();
                                            wrap.child(
                                                gpui::deferred(
                                                    div()
                                                        .id("det-more-popover")
                                                        .occlude()
                                                        .absolute()
                                                        .top(px(50.))
                                                        .left_0()
                                                        .w(px(214.))
                                                        .p(px(6.))
                                                        .rounded(radii::control())
                                                        .bg(gpui::rgb(0x181822))
                                                        .border_1()
                                                        .border_color(colors::border_strong())
                                                        .shadow_2xl()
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
                                                            "more-edit-meta",
                                                            IconName::Edit3,
                                                            "Edit metadata",
                                                            move |cx| {
                                                                st_more_em.update(cx, |s, cx| {
                                                                    s.details_more_menu_open = false;
                                                                    s.active_modal =
                                                                        Some(ActiveModal::EditMetadata {
                                                                            item_id: eid_m.clone(),
                                                                            item_name: ename_m.clone(),
                                                                            item_type: etype_m.clone(),
                                                                            initial_identify: false,
                                                                        });
                                                                    cx.notify();
                                                                });
                                                            },
                                                        ))
                                                        .child(more_menu_row(
                                                            "more-identify",
                                                            IconName::Search,
                                                            "Identify",
                                                            move |cx| {
                                                                st_more_id.update(cx, |s, cx| {
                                                                    s.details_more_menu_open = false;
                                                                    s.active_modal =
                                                                        Some(ActiveModal::EditMetadata {
                                                                            item_id: eid_i.clone(),
                                                                            item_name: ename_i.clone(),
                                                                            item_type: etype_i.clone(),
                                                                            initial_identify: true,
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
                                                        ))
                                                        .with_animation(
                                                            "det-more-fade",
                                                            Animation::new(Duration::from_millis(120))
                                                                .with_easing(gpui::ease_out_quint()),
                                                            |el, delta| el.opacity(0.15 + delta * 0.85),
                                                        ),
                                                )
                                                .with_priority(10),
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
                        .px(px(pad_x))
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
                    .px(px(pad_x))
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
                            .gap(px(gap))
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
                                let st_ctx_s = entity.clone();
                                let st_edit_s = entity.clone();
                                let st_em_s = entity.clone();
                                let st_id_s = entity.clone();
                                let season_ctx_item = season_to_media_item(season, item);

                                let season_card_id = format!("season-card-{}", season.id);
                                let season_hover_key = season_card_id.clone();
                                let season_hover_t = transitions::is_hover_animated(&season_card_id);
                                let season_grow = lerp_f32(0.0, 3.5 * ui_scale, season_hover_t);
                                let border_col = lerp_hsla(
                                    if selected {
                                        colors::white()
                                    } else {
                                        gpui::rgba(0xFFFFFF12).into()
                                    },
                                    colors::white(),
                                    season_hover_t,
                                );

                                div()
                                    .id(SharedString::from(season_card_id))
                                    .cursor(CursorStyle::PointingHand)
                                    .flex()
                                    .flex_col()
                                    .gap(px(10. * ui_scale))
                                    .on_hover(move |hovered, window, cx| {
                                        transitions::set_target(
                                            &season_hover_key,
                                            if *hovered { 1.0 } else { 0.0 },
                                            175,
                                            window,
                                            cx,
                                        );
                                    })
                                    .on_click(move |_, _, cx| {
                                        st_sel.update(cx, |s, cx| {
                                            s.select_season(ser_id.clone(), sid.clone(), cx);
                                        });
                                    })
                                    .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                                        cx.stop_propagation();
                                        let pos = ev.position;
                                        st_ctx_s.update(cx, |s, cx| {
                                            s.context_menu = Some(ContextMenuState {
                                                item: season_ctx_item.clone(),
                                                position: pos,
                                            });
                                            cx.notify();
                                        });
                                    })
                                    .child(
                                        div()
                                            .relative()
                                            .w_full()
                                            .h(px(season_h))
                                            .child(
                                                div()
                                                    .absolute()
                                                    .top(px(-season_grow))
                                                    .bottom(px(-season_grow))
                                                    .left(px(-season_grow))
                                                    .right(px(-season_grow))
                                                    .rounded(radii::media_card())
                                                    .bg(colors::card_placeholder())
                                                    .shadow(hover_glow(
                                                        colors::white(),
                                                        season_hover_t,
                                                        1.0,
                                                    ))
                                                    .child(
                                                        div()
                                                            .relative()
                                                            .size_full()
                                                            .rounded(radii::media_card())
                                                            .overflow_hidden()
                                                            .child(
                                                                cover_img(
                                                                    SharedString::from(format!("season-img-{}", season.id)),
                                                                    season.poster_url.clone().unwrap_or_default(),
                                                                )
                                                                .rounded(radii::media_card()),
                                                            )
                                                            .child(
                                                                div()
                                                                    .absolute()
                                                                    .inset_0()
                                                                    .rounded(radii::media_card())
                                                                    .when(selected, |d| {
                                                                        d.border_2().border_color(colors::white())
                                                                    })
                                                                    .when(!selected, |d| {
                                                                        d.border_1().border_color(border_col)
                                                                    }),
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
                                                                        mini_badge_btn(
                                                                            format!("s-ed-{}", sid2),
                                                                            26.0 * ui_scale,
                                                                            IconName::Image,
                                                                            11.0 * ui_scale,
                                                                            colors::white(),
                                                                            gpui::rgba(0x00000090).into(),
                                                                            colors::border_medium(),
                                                                            colors::white(),
                                                                            move |cx| {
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
                                                                            },
                                                                        )
                                                                    })
                                                                    .child({
                                                                        let sid_m = season.id.clone();
                                                                        let sname_m = sname.clone();
                                                                        mini_badge_btn(
                                                                            format!("s-em-{}", sid_m),
                                                                            26.0 * ui_scale,
                                                                            IconName::Edit3,
                                                                            11.0 * ui_scale,
                                                                            colors::white(),
                                                                            gpui::rgba(0x00000090).into(),
                                                                            colors::border_medium(),
                                                                            colors::white(),
                                                                            move |cx| {
                                                                                st_em_s.update(cx, |s, cx| {
                                                                                    s.active_modal = Some(
                                                                                        ActiveModal::EditMetadata {
                                                                                            item_id: sid_m.clone(),
                                                                                            item_name: sname_m.clone(),
                                                                                            item_type: Some("Season".into()),
                                                                                            initial_identify: false,
                                                                                        },
                                                                                    );
                                                                                    cx.notify();
                                                                                });
                                                                            },
                                                                        )
                                                                    })
                                                                    .child({
                                                                        let sid_i = season.id.clone();
                                                                        let sname_i = sname.clone();
                                                                        mini_badge_btn(
                                                                            format!("s-id-{}", sid_i),
                                                                            26.0 * ui_scale,
                                                                            IconName::Search,
                                                                            11.0 * ui_scale,
                                                                            colors::white(),
                                                                            gpui::rgba(0x00000090).into(),
                                                                            colors::border_medium(),
                                                                            colors::white(),
                                                                            move |cx| {
                                                                                st_id_s.update(cx, |s, cx| {
                                                                                    s.active_modal = Some(
                                                                                        ActiveModal::EditMetadata {
                                                                                            item_id: sid_i.clone(),
                                                                                            item_name: sname_i.clone(),
                                                                                            item_type: Some("Season".into()),
                                                                                            initial_identify: true,
                                                                                        },
                                                                                    );
                                                                                    cx.notify();
                                                                                });
                                                                            },
                                                                        )
                                                                    })
                                                                    .when(is_s_played, |d| {
                                                                        d.child(
                                                                            div()
                                                                                .size(px(26. * ui_scale))
                                                                                .rounded(radii::pill())
                                                                                .bg(colors::emerald_tint())
                                                                                .border_1()
                                                                                .border_color(colors::emerald_border())
                                                                                .flex()
                                                                                .items_center()
                                                                                .justify_center()
                                                                                .child(icon(IconName::Check, 12. * ui_scale, colors::emerald_light())),
                                                                        )
                                                                    }),
                                                            ),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(card_title_px))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(lerp_hsla(
                                                colors::text_secondary(),
                                                colors::white(),
                                                if selected { 1.0 } else { season_hover_t },
                                            ))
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
                    .px(px(pad_x))
                    .mt(px(28.))
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(
                        div()
                            .text_size(px(sec_title_px))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(colors::white())
                            .child("Episodes"),
                    )
                    .child(
                        div()
                            .grid()
                            .grid_cols(cols_episodes)
                            .gap(px(gap))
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
                                let ep_card_id = format!("ep-card-{}", ep.id);
                                let ep_hover_key = ep_card_id.clone();
                                let ep_hover_t = transitions::is_hover_animated(&ep_card_id);
                                let ep_grow = lerp_f32(0.0, 3.5 * ui_scale, ep_hover_t);
                                let ep_border = lerp_hsla(
                                    gpui::rgba(0xFFFFFF0D).into(),
                                    colors::border_strong(),
                                    ep_hover_t,
                                );

                                div()
                                    .id(SharedString::from(format!("ep-wrap-{}", ep.id)))
                                    .flex()
                                    .flex_col()
                                    .gap(px(10. * ui_scale))
                                    .child(
                                        div()
                                            .relative()
                                            .w_full()
                                            .h(px(ep_h))
                                            .child(
                                                div()
                                                    .id(SharedString::from(ep_card_id))
                                                    .cursor(CursorStyle::PointingHand)
                                                    .absolute()
                                                    .top(px(-ep_grow))
                                                    .bottom(px(-ep_grow))
                                                    .left(px(-ep_grow))
                                                    .right(px(-ep_grow))
                                                    .rounded(radii::media_card())
                                                    .bg(colors::card_placeholder())
                                                    .shadow(hover_glow(
                                                        colors::white(),
                                                        ep_hover_t,
                                                        1.0,
                                                    ))
                                                    .on_hover(move |hovered, window, cx| {
                                                        transitions::set_target(
                                                            &ep_hover_key,
                                                            if *hovered { 1.0 } else { 0.0 },
                                                            175,
                                                            window,
                                                            cx,
                                                        );
                                                    })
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
                                                        div()
                                                            .relative()
                                                            .size_full()
                                                            .rounded(radii::media_card())
                                                            .overflow_hidden()
                                                            .child(
                                                                cover_img(
                                                                    SharedString::from(format!("ep-img-{}", ep.id)),
                                                                    thumb,
                                                                )
                                                                .rounded(radii::media_card()),
                                                            )
                                                            .child(
                                                                div()
                                                                    .absolute()
                                                                    .inset_0()
                                                                    .rounded(radii::media_card())
                                                                    .border_1()
                                                                    .border_color(ep_border),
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
                                                                    .child(mini_badge_btn(
                                                                        format!("ep-ed-{}", ep_id),
                                                                        26.0 * ui_scale,
                                                                        IconName::Image,
                                                                        11.0 * ui_scale,
                                                                        colors::white(),
                                                                        gpui::rgba(0x00000090).into(),
                                                                        colors::border_medium(),
                                                                        colors::white(),
                                                                        move |cx| {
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
                                                                        },
                                                                    ))
                                                                    .child({
                                                                        let st_ep_em = entity.clone();
                                                                        let eid_m = ep.id.clone();
                                                                        let ename_m = ep.title.clone();
                                                                        mini_badge_btn(
                                                                            format!("ep-em-{}", eid_m),
                                                                            26.0 * ui_scale,
                                                                            IconName::Edit3,
                                                                            11.0 * ui_scale,
                                                                            colors::white(),
                                                                            gpui::rgba(0x00000090).into(),
                                                                            colors::border_medium(),
                                                                            colors::white(),
                                                                            move |cx| {
                                                                                st_ep_em.update(cx, |s, cx| {
                                                                                    s.active_modal = Some(
                                                                                        ActiveModal::EditMetadata {
                                                                                            item_id: eid_m.clone(),
                                                                                            item_name: ename_m.clone(),
                                                                                            item_type: Some("Episode".into()),
                                                                                            initial_identify: false,
                                                                                        },
                                                                                    );
                                                                                    cx.notify();
                                                                                });
                                                                            },
                                                                        )
                                                                    })
                                                                    .child({
                                                                        let st_ep_id = entity.clone();
                                                                        let eid_i = ep.id.clone();
                                                                        let ename_i = ep.title.clone();
                                                                        mini_badge_btn(
                                                                            format!("ep-id-{}", eid_i),
                                                                            26.0 * ui_scale,
                                                                            IconName::Search,
                                                                            11.0 * ui_scale,
                                                                            colors::white(),
                                                                            gpui::rgba(0x00000090).into(),
                                                                            colors::border_medium(),
                                                                            colors::white(),
                                                                            move |cx| {
                                                                                st_ep_id.update(cx, |s, cx| {
                                                                                    s.active_modal = Some(
                                                                                        ActiveModal::EditMetadata {
                                                                                            item_id: eid_i.clone(),
                                                                                            item_name: ename_i.clone(),
                                                                                            item_type: Some("Episode".into()),
                                                                                            initial_identify: true,
                                                                                        },
                                                                                    );
                                                                                    cx.notify();
                                                                                });
                                                                            },
                                                                        )
                                                                    })
                                                                    .child(mini_badge_btn(
                                                                        format!("ep-watch-{}", ep.id),
                                                                        26.0 * ui_scale,
                                                                        IconName::Check,
                                                                        12.0 * ui_scale,
                                                                        if is_ep_played {
                                                                            colors::emerald_light()
                                                                        } else {
                                                                            colors::white()
                                                                        },
                                                                        if is_ep_played {
                                                                            colors::emerald_tint()
                                                                        } else {
                                                                            gpui::rgba(0x00000090).into()
                                                                        },
                                                                        if is_ep_played {
                                                                            colors::emerald_border()
                                                                        } else {
                                                                            colors::border_medium()
                                                                        },
                                                                        if is_ep_played {
                                                                            colors::emerald_light()
                                                                        } else {
                                                                            colors::white()
                                                                        },
                                                                        move |cx| {
                                                                            st_ep_watch.update(cx, |s, cx| {
                                                                                s.toggle_watched(ep_watch.clone(), cx);
                                                                            });
                                                                        },
                                                                    )),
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
                                                            .child({
                                                                let play_alpha = ep_hover_t * 0.96;
                                                                let play_base = 42.0 * ui_scale;
                                                                let play_grow = lerp_f32(0.0, 3.0 * ui_scale, ep_hover_t);
                                                                div()
                                                                    .absolute()
                                                                    .inset_0()
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .opacity(play_alpha)
                                                                    .child(
                                                                        div()
                                                                            .relative()
                                                                            .size(px(play_base))
                                                                            .flex()
                                                                            .items_center()
                                                                            .justify_center()
                                                                            .child(hover_pill_layer(
                                                                                ep_hover_t,
                                                                                play_grow,
                                                                                radii::pill(),
                                                                                colors::white(),
                                                                                colors::white(),
                                                                                colors::white(),
                                                                                1.1,
                                                                            ))
                                                                            .child(icon(IconName::PlayFilled, 16. * ui_scale, colors::black())),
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
                                            .px(px(2.))
                                            .child(
                                                div()
                                                    .text_size(px(card_title_px))
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(colors::white())
                                                    .truncate()
                                                    .child(ep.title.clone()),
                                            )
                                            .when(!ep.overview.is_empty(), |d| {
                                                let ep_line_h = (card_sub_px * 1.42).round();
                                                let est_card_w = ((metrics.vw - metrics.page_pad_x * 2.0)
                                                    .max(720.0)
                                                    / (metrics.wide_cols as f32).max(1.0))
                                                    .max(240.0);
                                                let max_chars =
                                                    ((est_card_w / (card_sub_px * 0.48)) * 2.45)
                                                        .round()
                                                        .clamp(95.0, 260.0) as usize;
                                                let summary =
                                                    truncate_text_at_word(&ep.overview, max_chars);
                                                d.child(
                                                    div()
                                                        .text_size(px(card_sub_px))
                                                        .line_height(px(ep_line_h))
                                                        .max_h(px(ep_line_h * 3.0))
                                                        .overflow_hidden()
                                                        .text_color(colors::text_muted())
                                                        .child(summary),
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
                    .px(px(pad_x))
                    .mt(px(32.))
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(
                        div()
                            .text_size(px(sec_title_px))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(colors::white())
                            .child("Cast & Crew"),
                    )
                    .child(
                        {
                            let mut sc = div()
                                .id("det-cast-scroll")
                                .w_full()
                                .overflow_x_scroll()
                                .on_scroll_wheel(|ev, _, cx| {
                                    if !ev.delta.pixel_delta(px(20.)).x.is_zero() || ev.modifiers.shift {
                                        cx.stop_propagation();
                                    }
                                })
                                .pb(px(6.))
                                .flex()
                                .flex_row()
                                .gap(px(14.));
                            sc.style().restrict_scroll_to_axis = Some(true);
                            sc.children(people.iter().take(20).map(|person| {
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
                                                circle_avatar_img(
                                                    SharedString::from(format!("cast-av-{}-{}", person.id, person.name)),
                                                    primary,
                                                )
                                                .with_fallback_uri(fallback)
                                                .with_fallback(move || {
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
                                                }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w(px(122.))
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .gap(px(2.))
                                            .child(
                                                div()
                                                    .max_w(px(122.))
                                                    .text_size(px(13.))
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(colors::white())
                                                    .truncate()
                                                    .child(person.name.clone()),
                                            )
                                            .when(!role.is_empty(), |d| {
                                                d.child(
                                                    div()
                                                        .max_w(px(122.))
                                                        .text_size(px(11.))
                                                        .text_color(colors::text_muted())
                                                        .truncate()
                                                        .child(role),
                                                )
                                            }),
                                    )
                            }))
                        },
                    ),
            )
        })
        .with_animation(
            SharedString::from(format!("details-fade-{}", item.id)),
            Animation::new(Duration::from_millis(200)).with_easing(gpui::ease_out_quint()),
            |this, delta| this.opacity(0.2 + delta * 0.8),
        )
        .into_any_element()
}

fn circle_action_btn(
    id: &'static str,
    size_px: f32,
    ui_scale: f32,
    ic: IconName,
    icon_color: gpui::Hsla,
    bg: gpui::Hsla,
    border: gpui::Hsla,
    on_click: impl Fn(&mut gpui::App) + 'static,
) -> impl IntoElement {
    let hover_t = transitions::is_hover_animated(id);
    let eff_bg = lerp_hsla(bg, gpui::rgba(0xFFFFFF2A).into(), hover_t);
    let eff_border = lerp_hsla(border, colors::white(), hover_t);
    let glow_col = if icon_color == colors::emerald_light() || icon_color == colors::rose() {
        icon_color
    } else {
        colors::white()
    };

    div()
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .relative()
        .size(px(size_px))
        .flex()
        .items_center()
        .justify_center()
        .on_hover(move |hovered, window, cx| {
            transitions::set_target(
                id,
                if *hovered { 1.0 } else { 0.0 },
                175,
                window,
                cx,
            );
        })
        .on_click(move |_, _, cx| on_click(cx))
        .child(hover_pill_layer(
            hover_t,
            2.0 * ui_scale,
            radii::pill(),
            eff_bg,
            eff_border,
            glow_col,
            1.0,
        ))
        .child(icon(ic, (size_px * 0.36).clamp(15., 20.), icon_color))
}

fn mini_badge_btn(
    id: String,
    size_px: f32,
    ic: IconName,
    icon_px: f32,
    icon_color: gpui::Hsla,
    bg: gpui::Hsla,
    border: gpui::Hsla,
    glow_color: gpui::Hsla,
    on_click: impl Fn(&mut gpui::App) + 'static,
) -> impl IntoElement {
    let hover_t = transitions::is_hover_animated(&id);
    let key_hover = id.clone();
    let eff_bg = lerp_hsla(bg, gpui::rgba(0xFFFFFF2E).into(), hover_t);
    let eff_border = lerp_hsla(border, colors::white(), hover_t);

    div()
        .id(SharedString::from(id))
        .cursor(CursorStyle::PointingHand)
        .relative()
        .size(px(size_px))
        .flex()
        .items_center()
        .justify_center()
        .on_hover(move |hovered, window, cx| {
            transitions::set_target(
                &key_hover,
                if *hovered { 1.0 } else { 0.0 },
                165,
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
            1.5,
            radii::pill(),
            eff_bg,
            eff_border,
            glow_color,
            0.9,
        ))
        .child(icon(ic, icon_px, icon_color))
}

fn more_menu_row(
    id: &'static str,
    ic: IconName,
    label: &'static str,
    on_click: impl Fn(&mut gpui::App) + 'static,
) -> impl IntoElement {
    let hover_t = transitions::is_hover_animated(id);
    div()
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .relative()
        .px(px(10.))
        .py(px(8.))
        .flex()
        .items_center()
        .gap(px(9.))
        .text_size(px(13.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(lerp_hsla(colors::text_secondary(), colors::white(), hover_t))
        .on_hover(move |hovered, window, cx| {
            transitions::set_target(id, if *hovered { 1.0 } else { 0.0 }, 160, window, cx);
        })
        .on_click(move |_, _, cx| on_click(cx))
        .child(hover_pill_layer(
            hover_t,
            1.0,
            px(8.),
            lerp_hsla(gpui::rgba(0xFFFFFF00).into(), colors::pill_hover(), hover_t),
            lerp_hsla(gpui::rgba(0xFFFFFF00).into(), colors::border_subtle(), hover_t),
            colors::white(),
            0.55,
        ))
        .child(icon(ic, 14., lerp_hsla(colors::text_muted(), colors::white(), hover_t)))
        .child(label)
}

fn track_select_row(
    id: SharedString,
    label: String,
    badge: Option<(&'static str, bool)>,
    active: bool,
    on_click: impl Fn(&mut gpui::App) + 'static,
) -> impl IntoElement {
    let key = format!("det-track-{}", id);
    let hover_t = transitions::is_hover_animated(&key);
    let key_hover = key.clone();
    let eff_bg = lerp_hsla(
        if active {
            gpui::rgba(0xFFFFFF18).into()
        } else {
            gpui::rgba(0xFFFFFF06).into()
        },
        if active {
            gpui::rgba(0xFFFFFF24).into()
        } else {
            gpui::rgba(0xFFFFFF14).into()
        },
        hover_t,
    );
    let eff_border = lerp_hsla(
        if active {
            colors::border_strong()
        } else {
            colors::border_faint()
        },
        colors::white(),
        hover_t * 0.75,
    );

    div()
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .relative()
        .px(px(12.))
        .py(px(9.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .on_hover(move |hovered, window, cx| {
            transitions::set_target(
                &key_hover,
                if *hovered { 1.0 } else { 0.0 },
                165,
                window,
                cx,
            );
        })
        .on_click(move |_, _, cx| on_click(cx))
        .child(hover_pill_layer(
            hover_t,
            1.5,
            radii::control(),
            eff_bg,
            eff_border,
            colors::white(),
            0.7,
        ))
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

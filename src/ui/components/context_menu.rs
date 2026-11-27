use gpui::{
    AnimationExt, ClipboardItem, CursorStyle, Entity, IntoElement, MouseButton, Window, div,
    prelude::*, px,
};

use crate::backend::normalizer::build_stream_url;
use crate::ui::app_state::{ActiveModal, ContextMenuState, CrustyFinState};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{colors, hover_pill_layer, lerp_hsla, radii};
use crate::ui::transitions;

pub fn render_context_menu(
    menu: &ContextMenuState,
    state: &CrustyFinState,
    entity: Entity<CrustyFinState>,
    window: &Window,
) -> impl IntoElement {
    let vp = window.viewport_size();
    let item = menu.item.clone();
    let hide_copy_url = item
        .media_type
        .as_deref()
        .map(|t| {
            t.eq_ignore_ascii_case("Season")
                || t.eq_ignore_ascii_case("MusicArtist")
                || t.eq_ignore_ascii_case("Person")
        })
        .unwrap_or(false);
    let menu_w = px(224.);
    let menu_h = if hide_copy_url { px(208.) } else { px(248.) };
    let left = menu.position.x.min((vp.width - menu_w - px(12.)).max(px(12.)));
    let top = menu.position.y.min((vp.height - menu_h - px(12.)).max(px(12.)));
    let stream_url = state.active_session.as_ref().map(|sess| {
        build_stream_url(
            &sess.server_url,
            &item.id,
            item.media_sources
                .as_ref()
                .and_then(|s| s.first())
                .map(|s| s.id.as_str()),
            &sess.token,
        )
    });

    div()
        .id("ctx-menu-backdrop")
        .occlude()
        .absolute()
        .inset_0()
        .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Left, {
            let st = entity.clone();
            move |_, _, cx| {
                st.update(cx, |s, cx| {
                    s.context_menu = None;
                    cx.notify();
                });
            }
        })
        .on_mouse_down(MouseButton::Right, {
            let st = entity.clone();
            move |_, _, cx| {
                st.update(cx, |s, cx| {
                    s.context_menu = None;
                    cx.notify();
                });
            }
        })
        .child(
            div()
                .id("ctx-menu-panel")
                .absolute()
                .left(left)
                .top(top)
                .w(menu_w)
                .p(px(6.))
                .rounded(radii::control())
                .bg(gpui::rgb(0x16161B))
                .border_1()
                .border_color(colors::border_medium())
                .shadow_lg()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .flex()
                .flex_col()
                .gap(px(2.))
            .child(ctx_row(
                    "ctx-edit-images",
                    IconName::Image,
                    "Edit images",
                    {
                        let st = entity.clone();
                        let item_id = item.id.clone();
                        let item_name = item.title.clone();
                        let item_type = item.media_type.clone();
                        move |cx| {
                            st.update(cx, |s, cx| {
                                s.context_menu = None;
                                s.active_modal = Some(ActiveModal::EditImages {
                                    item_id: item_id.clone(),
                                    item_name: item_name.clone(),
                                    item_type: item_type.clone(),
                                });
                                cx.notify();
                            });
                        }
                    },
                ))
                .child(ctx_row(
                    "ctx-edit-metadata",
                    IconName::Edit3,
                    "Edit metadata",
                    {
                        let st = entity.clone();
                        let item_id = item.id.clone();
                        let item_name = item.title.clone();
                        let item_type = item.media_type.clone();
                        move |cx| {
                            st.update(cx, |s, cx| {
                                s.context_menu = None;
                                s.active_modal = Some(ActiveModal::EditMetadata {
                                    item_id: item_id.clone(),
                                    item_name: item_name.clone(),
                                    item_type: item_type.clone(),
                                    initial_identify: false,
                                });
                                cx.notify();
                            });
                        }
                    },
                ))
                .child(ctx_row(
                    "ctx-identify",
                    IconName::Search,
                    "Identify",
                    {
                        let st = entity.clone();
                        let item_id = item.id.clone();
                        let item_name = item.title.clone();
                        let item_type = item.media_type.clone();
                        move |cx| {
                            st.update(cx, |s, cx| {
                                s.context_menu = None;
                                s.active_modal = Some(ActiveModal::EditMetadata {
                                    item_id: item_id.clone(),
                                    item_name: item_name.clone(),
                                    item_type: item_type.clone(),
                                    initial_identify: true,
                                });
                                cx.notify();
                            });
                        }
                    },
                ))
                .child(ctx_row(
                    "ctx-media-info",
                    IconName::Info,
                    "Media Info",
                    {
                        let st = entity.clone();
                        let item_id = item.id.clone();
                        move |cx| {
                            st.update(cx, |s, cx| {
                                s.context_menu = None;
                                s.active_modal = Some(ActiveModal::MediaInfo(item_id.clone()));
                                cx.notify();
                            });
                        }
                    },
                ))
                .child(ctx_row(
                    "ctx-refresh-meta",
                    IconName::RefreshCw,
                    "Refresh metadata",
                    {
                        let st = entity.clone();
                        let item_c = item.clone();
                        move |cx| {
                            st.update(cx, |s, cx| {
                                s.context_menu = None;
                                s.refresh_metadata_for(item_c.clone(), cx);
                            });
                        }
                    },
                ))
                .when(!hide_copy_url, |col| {
                    col.child(div().h(px(1.)).my(px(4.)).bg(colors::border_subtle()))
                        .child(ctx_row(
                            "ctx-copy-url",
                            IconName::Copy,
                            "Copy Stream URL",
                            {
                                let st = entity.clone();
                                let url_opt = stream_url;
                                move |cx| {
                                    if let Some(u) = url_opt.clone() {
                                        cx.write_to_clipboard(ClipboardItem::new_string(u));
                                    }
                                    st.update(cx, |s, cx| {
                                        s.context_menu = None;
                                        s.show_toast("Copied stream URL to clipboard", false, cx);
                                    });
                                }
                            },
                        ))
                })
                .with_animation(
                    "ctx-menu-fade",
                    gpui::Animation::new(std::time::Duration::from_millis(120))
                        .with_easing(gpui::ease_out_quint()),
                    |el, delta| el.opacity(0.15 + delta * 0.85),
                ),
        )
}

fn ctx_row(
    id: &'static str,
    ic: IconName,
    label: &'static str,
    on_click: impl Fn(&mut gpui::App) + 'static,
) -> impl IntoElement {
    let row_t = transitions::is_hover_animated(id);
    div()
        .id(id)
        .relative()
        .cursor(CursorStyle::PointingHand)
        .w_full()
        .px(px(10.))
        .py(px(8.))
        .flex()
        .items_center()
        .gap(px(10.))
        .text_size(px(13.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(lerp_hsla(colors::text_secondary(), colors::white(), row_t))
        .on_hover(move |hovered, window, cx| {
            transitions::set_target(id, if *hovered { 1.0 } else { 0.0 }, 160, window, cx);
        })
        .on_click(move |_, _, cx| on_click(cx))
        .child(hover_pill_layer(
            row_t,
            1.0,
            px(8.),
            lerp_hsla(
                gpui::rgba(0x00000000).into(),
                colors::pill_hover(),
                row_t,
            ),
            lerp_hsla(
                gpui::rgba(0x00000000).into(),
                colors::border_subtle(),
                row_t,
            ),
            colors::white(),
            0.16,
        ))
        .child(icon(
            ic,
            14.,
            lerp_hsla(colors::text_muted(), colors::white(), row_t),
        ))
        .child(label)
}

use gpui::{
    ClipboardItem, CursorStyle, Entity, IntoElement, MouseButton, Window, div, prelude::*, px,
};

use crate::backend::normalizer::build_stream_url;
use crate::ui::app_state::{ActiveModal, ContextMenuState, CrustyFinState};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{colors, radii};

pub fn render_context_menu(
    menu: &ContextMenuState,
    state: &CrustyFinState,
    entity: Entity<CrustyFinState>,
    window: &Window,
) -> impl IntoElement {
    let vp = window.viewport_size();
    let menu_w = px(224.);
    let menu_h = px(164.);
    let left = menu.position.x.min((vp.width - menu_w - px(12.)).max(px(12.)));
    let top = menu.position.y.min((vp.height - menu_h - px(12.)).max(px(12.)));
    let item = menu.item.clone();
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
        .absolute()
        .inset_0()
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
                .child(div().h(px(1.)).my(px(4.)).bg(colors::border_subtle()))
                .child(ctx_row(
                    "ctx-copy-url",
                    IconName::Copy,
                    "Copy Stream URL",
                    {
                        let st = entity;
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
                )),
        )
}

fn ctx_row(
    id: &'static str,
    ic: IconName,
    label: &'static str,
    on_click: impl Fn(&mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .w_full()
        .px(px(10.))
        .py(px(8.))
        .rounded(px(8.))
        .hover(|s| s.bg(colors::pill_hover()).text_color(colors::white()))
        .flex()
        .items_center()
        .gap(px(10.))
        .text_size(px(13.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(colors::text_secondary())
        .on_click(move |_, _, cx| on_click(cx))
        .child(icon(ic, 14., colors::text_muted()))
        .child(label)
}

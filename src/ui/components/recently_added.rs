use gpui::{
    CursorStyle, Entity, IntoElement, IsZero, ScrollHandle, SharedString, div, point, prelude::*,
    px,
};

use crate::backend::models::MediaItem;
use crate::ui::app_state::CrustyFinState;
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{DisplayMetrics, colors, hover_pill_layer, lerp_hsla, radii};
use crate::ui::transitions;
use crate::ui::widgets::media_card::render_poster_card_scaled;

pub fn render_recently_added_feed(
    title: &str,
    id_prefix: &str,
    items: &[MediaItem],
    entity: Entity<CrustyFinState>,
    scroll_handle: &ScrollHandle,
    metrics: &DisplayMetrics,
) -> impl IntoElement {
    if items.is_empty() {
        return div().into_any_element();
    }

    let sh_prev = scroll_handle.clone();
    let sh_next = scroll_handle.clone();
    let sh_track = scroll_handle.clone();
    let card_w = metrics.rec_card_w;
    let card_h = metrics.rec_card_h;
    let pad_x = metrics.page_pad_x;
    let gap = metrics.s(18.0);
    let step = (card_w + gap) * 3.0;
    let title_px = metrics.section_title_px;
    let card_title_px = metrics.card_title_px;
    let card_sub_px = metrics.card_sub_px;
    let arrow_sz = metrics.s(30.0);
    let arrow_icon_sz = metrics.s(14.0);
    let ui_scale = metrics.scale;
    let prev_id = SharedString::from(format!("{}-scroll-prev", id_prefix));
    let next_id = SharedString::from(format!("{}-scroll-next", id_prefix));
    let prev_t = transitions::is_hover_animated(prev_id.as_ref());
    let next_t = transitions::is_hover_animated(next_id.as_ref());
    let track_pad = metrics.s(8.0);
    let outer_pad_x = (pad_x - track_pad).max(12.0);
    let header_pad_x = pad_x - outer_pad_x;

    div()
        .w_full()
        .flex_shrink_0()
        .px(px(outer_pad_x))
        .flex()
        .flex_col()
        .gap(px((metrics.s(14.) - metrics.s(8.)).max(4.0)))
        .child(
            div()
                .px(px(header_pad_x))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(title_px))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(colors::white())
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(metrics.s(8.)))
                        .child({
                            let p_key = prev_id.to_string();
                            div()
                                .id(prev_id)
                                .cursor(CursorStyle::PointingHand)
                                .relative()
                                .size(px(arrow_sz))
                                .on_hover(move |hovered, window, cx| {
                                    transitions::set_target(
                                        &p_key,
                                        if *hovered { 1.0 } else { 0.0 },
                                        175,
                                        window,
                                        cx,
                                    );
                                })
                                .flex()
                                .items_center()
                                .justify_center()
                                .on_click(move |_, _, _| {
                                    let cur = sh_prev.offset();
                                    let next_x = (cur.x + px(step)).min(px(0.));
                                    sh_prev.set_offset(point(next_x, cur.y));
                                })
                                .child(hover_pill_layer(
                                    prev_t,
                                    1.5 * ui_scale,
                                    radii::pill(),
                                    lerp_hsla(colors::pill_surface(), colors::pill_hover(), prev_t),
                                    lerp_hsla(colors::border_subtle(), colors::white(), prev_t * 0.7),
                                    colors::white(),
                                    0.85,
                                ))
                                .child(icon(IconName::ChevronLeft, arrow_icon_sz, colors::text_secondary()))
                        })
                        .child({
                            let n_key = next_id.to_string();
                            div()
                                .id(next_id)
                                .cursor(CursorStyle::PointingHand)
                                .relative()
                                .size(px(arrow_sz))
                                .on_hover(move |hovered, window, cx| {
                                    transitions::set_target(
                                        &n_key,
                                        if *hovered { 1.0 } else { 0.0 },
                                        175,
                                        window,
                                        cx,
                                    );
                                })
                                .flex()
                                .items_center()
                                .justify_center()
                                .on_click(move |_, _, _| {
                                    let cur = sh_next.offset();
                                    let next_x = cur.x - px(step);
                                    sh_next.set_offset(point(next_x, cur.y));
                                })
                                .child(hover_pill_layer(
                                    next_t,
                                    1.5 * ui_scale,
                                    radii::pill(),
                                    lerp_hsla(colors::pill_surface(), colors::pill_hover(), next_t),
                                    lerp_hsla(colors::border_subtle(), colors::white(), next_t * 0.7),
                                    colors::white(),
                                    0.85,
                                ))
                                .child(icon(IconName::ChevronRight, arrow_icon_sz, colors::text_secondary()))
                        }),
                ),
        )
        .child(
            div()
                .id(SharedString::from(format!("{}-scroll-row", id_prefix)))
                .w_full()
                .overflow_x_scroll()
                .map(|mut d| {
                    // Prevent vertical mouse wheel from scrolling horizontal slider; Shift+wheel or horizontal trackpad still scrolls X
                    d.style().restrict_scroll_to_axis = Some(true);
                    d
                })
                .on_scroll_wheel(|ev, _, cx| {
                    let delta = ev.delta.pixel_delta(px(20.));
                    if !delta.x.is_zero() || ev.modifiers.shift {
                        cx.stop_propagation();
                    }
                })
                .track_scroll(&sh_track)
                .pt(px(metrics.s(8.)))
                .pb(px(metrics.s(14.)))
                .px(px(header_pad_x))
                .flex()
                .flex_row()
                .gap(px(gap))
                .children(items.iter().map(|m| {
                    render_poster_card_scaled(
                        m,
                        id_prefix,
                        Some(card_w),
                        card_h,
                        card_title_px,
                        card_sub_px,
                        ui_scale,
                        entity.clone(),
                    )
                })),
        )
        .into_any_element()
}

use gpui::{CursorStyle, IntoElement, ScrollHandle, SharedString, div, prelude::*, px};

use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{colors, hover_pill_layer, lerp_hsla, radii};
use crate::ui::transitions;

/// Shared circular `<` / `>` smooth horizontal scroll buttons (without rendering any scrollbar).
pub fn horizontal_scroll_arrows(
    scroll_anim_key: SharedString,
    prev_btn_id: SharedString,
    next_btn_id: SharedString,
    scroll_handle: ScrollHandle,
    step_px: f32,
    arrow_sz: f32,
    arrow_icon_sz: f32,
    ui_scale: f32,
) -> impl IntoElement {
    let cur_x = f32::from(scroll_handle.offset().x);
    let max_w = f32::from(scroll_handle.max_offset().width).max(0.0);
    let at_start = cur_x >= -2.0;
    let at_end = max_w <= 2.0 || -cur_x >= max_w - 2.0;

    let prev_hover_key = prev_btn_id.to_string();
    let next_hover_key = next_btn_id.to_string();
    let anim_key_prev = scroll_anim_key.clone();
    let anim_key_next = scroll_anim_key;
    let prev_t = transitions::is_hover_animated(&prev_hover_key);
    let next_t = transitions::is_hover_animated(&next_hover_key);
    let sh_prev = scroll_handle.clone();
    let sh_next = scroll_handle;

    div()
        .flex()
        .items_center()
        .gap(px(8.0 * ui_scale))
        .child({
            let key_hover = prev_hover_key;
            let eff_t = if at_start { 0.0 } else { prev_t };
            div()
                .id(prev_btn_id)
                .cursor(if at_start {
                    CursorStyle::Arrow
                } else {
                    CursorStyle::PointingHand
                })
                .relative()
                .size(px(arrow_sz))
                .opacity(if at_start { 0.45 } else { 1.0 })
                .on_hover(move |hovered, window, cx| {
                    transitions::set_target(
                        &key_hover,
                        if *hovered { 1.0 } else { 0.0 },
                        175,
                        window,
                        cx,
                    );
                })
                .flex()
                .items_center()
                .justify_center()
                .on_click(move |_, window, cx| {
                    transitions::animate_horizontal_scroll(
                        anim_key_prev.as_ref(),
                        sh_prev.clone(),
                        -step_px,
                        380,
                        window,
                        cx,
                    );
                })
                .child(hover_pill_layer(
                    eff_t,
                    1.5 * ui_scale,
                    radii::pill(),
                    lerp_hsla(colors::pill_surface(), colors::pill_hover(), eff_t),
                    lerp_hsla(colors::border_subtle(), colors::accent(), eff_t * 0.7),
                    colors::hover_glow(),
                    0.85,
                ))
                .child(icon(
                    IconName::ChevronLeft,
                    arrow_icon_sz,
                    colors::text_secondary(),
                ))
        })
        .child({
            let key_hover = next_hover_key;
            let eff_t = if at_end { 0.0 } else { next_t };
            div()
                .id(next_btn_id)
                .cursor(if at_end {
                    CursorStyle::Arrow
                } else {
                    CursorStyle::PointingHand
                })
                .relative()
                .size(px(arrow_sz))
                .opacity(if at_end { 0.45 } else { 1.0 })
                .on_hover(move |hovered, window, cx| {
                    transitions::set_target(
                        &key_hover,
                        if *hovered { 1.0 } else { 0.0 },
                        175,
                        window,
                        cx,
                    );
                })
                .flex()
                .items_center()
                .justify_center()
                .on_click(move |_, window, cx| {
                    transitions::animate_horizontal_scroll(
                        anim_key_next.as_ref(),
                        sh_next.clone(),
                        step_px,
                        380,
                        window,
                        cx,
                    );
                })
                .child(hover_pill_layer(
                    eff_t,
                    1.5 * ui_scale,
                    radii::pill(),
                    lerp_hsla(colors::pill_surface(), colors::pill_hover(), eff_t),
                    lerp_hsla(colors::border_subtle(), colors::accent(), eff_t * 0.7),
                    colors::hover_glow(),
                    0.85,
                ))
                .child(icon(
                    IconName::ChevronRight,
                    arrow_icon_sz,
                    colors::text_secondary(),
                ))
        })
}

use gpui::{CursorStyle, Entity, IntoElement, ScrollHandle, SharedString, div, point, prelude::*, px};

use crate::backend::models::MediaItem;
use crate::ui::app_state::CrustyFinState;
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{colors, radii};
use crate::ui::widgets::media_card::render_poster_card;

pub fn render_recently_added_feed(
    title: &str,
    id_prefix: &str,
    items: &[MediaItem],
    entity: Entity<CrustyFinState>,
    scroll_handle: &ScrollHandle,
) -> impl IntoElement {
    if items.is_empty() {
        return div().into_any_element();
    }

    let sh_prev = scroll_handle.clone();
    let sh_next = scroll_handle.clone();
    let sh_track = scroll_handle.clone();

    div()
        .w_full()
        .flex_shrink_0()
        .px(px(32.))
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(18.))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(colors::white())
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .id(SharedString::from(format!("{}-scroll-prev", id_prefix)))
                                .cursor(CursorStyle::PointingHand)
                                .size(px(28.))
                                .rounded(radii::pill())
                                .bg(colors::pill_surface())
                                .border_1()
                                .border_color(colors::border_subtle())
                                .hover(|s| s.bg(colors::pill_hover()).border_color(colors::border_strong()))
                                .flex()
                                .items_center()
                                .justify_center()
                                .on_click(move |_, _, _| {
                                    let cur = sh_prev.offset();
                                    let next_x = (cur.x + px(580.)).min(px(0.));
                                    sh_prev.set_offset(point(next_x, cur.y));
                                })
                                .child(icon(IconName::ChevronLeft, 14., colors::text_secondary())),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("{}-scroll-next", id_prefix)))
                                .cursor(CursorStyle::PointingHand)
                                .size(px(28.))
                                .rounded(radii::pill())
                                .bg(colors::pill_surface())
                                .border_1()
                                .border_color(colors::border_subtle())
                                .hover(|s| s.bg(colors::pill_hover()).border_color(colors::border_strong()))
                                .flex()
                                .items_center()
                                .justify_center()
                                .on_click(move |_, _, _| {
                                    let cur = sh_next.offset();
                                    let next_x = cur.x - px(580.);
                                    sh_next.set_offset(point(next_x, cur.y));
                                })
                                .child(icon(IconName::ChevronRight, 14., colors::text_secondary())),
                        ),
                ),
        )
        .child(
            div()
                .id(SharedString::from(format!("{}-scroll-row", id_prefix)))
                .w_full()
                .overflow_x_scroll()
                .track_scroll(&sh_track)
                .pb(px(8.))
                .flex()
                .flex_row()
                .gap(px(16.))
                .children(
                    items
                        .iter()
                        .map(|m| render_poster_card(m, id_prefix, Some(192.), 288.0, entity.clone())),
                ),
        )
        .into_any_element()
}

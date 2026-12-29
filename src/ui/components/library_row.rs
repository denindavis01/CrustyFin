//! Home's row of libraries.

use gpui::{
    AnyElement, CursorStyle, Entity, ScrollHandle, SharedString, div, prelude::*, px,
};

use crate::backend::models::LibraryView;
use crate::i18n::tr;
use crate::ui::app_state::{CrustyFinState, ViewCategory, classify_library};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{DisplayMetrics, colors, hover_glow, lerp_f32, lerp_hsla, radii};
use crate::ui::transitions;
use crate::ui::widgets::cover_image::cover_img;
use crate::ui::widgets::ellipsis_text::ellipsis;
use crate::ui::widgets::scroll_controls::horizontal_scroll_arrows;
use crate::ui::widgets::virtual_grid::strip_items;

pub fn library_icon(view: &LibraryView) -> IconName {
    match classify_library(view) {
        ViewCategory::Movies => IconName::Film,
        ViewCategory::TvShows => IconName::Tv,
        ViewCategory::YouTube => IconName::Video,
        ViewCategory::Music => IconName::Music,
        ViewCategory::LiveTv => IconName::Radio,
        _ => IconName::Layers,
    }
}

pub fn render_library_row(
    views: &[LibraryView],
    entity: Entity<CrustyFinState>,
    scroll: &ScrollHandle,
    metrics: &DisplayMetrics,
) -> AnyElement {
    if views.is_empty() {
        return div().into_any_element();
    }
    let card_w = metrics.cw_card_w;
    let gap = metrics.s(18.0);
    let outer_pad_x = (metrics.page_pad_x - metrics.s(8.0)).max(12.0);
    let pad_x = metrics.page_pad_x - outer_pad_x;

    div()
        .w_full()
        .flex_shrink_0()
        .px(px(outer_pad_x))
        .flex()
        .flex_col()
        .gap(px((metrics.s(14.) - metrics.s(8.)).max(4.0)))
        .child(
            div()
                .px(px(pad_x))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(metrics.section_title_px))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(colors::text_primary())
                        .child(tr("Libraries")),
                )
                .child(horizontal_scroll_arrows(
                    "home-libs-scroll".into(),
                    "home-libs-scroll-prev".into(),
                    "home-libs-scroll-next".into(),
                    scroll.clone(),
                    (card_w + gap) * 2.0,
                    metrics.s(30.0),
                    metrics.s(14.0),
                    metrics.scale,
                )),
        )
        .child(
            // The padding leaves room for a card to grow and glow.
            div()
                .id("home-libs-scroll-row")
                .w_full()
                .map(|row| transitions::horizontal_strip(row, scroll, "home-libs-scroll"))
                .pt(px(metrics.s(8.)))
                .pb(px(metrics.s(14.)))
                .px(px(pad_x))
                .flex()
                .flex_row()
                .gap(px(gap))
                .children(strip_items(scroll, views.len(), pad_x, card_w, gap, |i| {
                    library_card(&views[i], entity.clone(), metrics)
                })),
        )
        .into_any_element()
}

fn library_card(
    view: &LibraryView,
    entity: Entity<CrustyFinState>,
    metrics: &DisplayMetrics,
) -> AnyElement {
    let key = format!("home-libs-card-{}", view.id);
    let hover_t = transitions::is_hover_animated(&key);
    let grow = px(-lerp_f32(0.0, 4.0 * metrics.scale, hover_t));
    let hover_key = key.clone();
    let id = view.id.clone();
    let picture = view.image_url.clone().unwrap_or_default();
    let corner = radii::media_card();
    let border = lerp_hsla(colors::border_faint(), colors::accent(), hover_t * 0.65);

    let card = div()
        .id(SharedString::from(key))
        .cursor(CursorStyle::PointingHand)
        .absolute()
        .top(grow)
        .bottom(grow)
        .left(grow)
        .right(grow)
        .rounded(corner)
        .bg(colors::card_placeholder())
        .shadow(hover_glow(colors::hover_glow(), hover_t, 1.0))
        .on_hover(move |hovered, window, cx| {
            let to = if *hovered { 1.0 } else { 0.0 };
            transitions::set_target(&hover_key, to, 175, window, cx);
        })
        .on_click(move |_, _, cx| {
            entity.update(cx, |s, cx| s.select_nav_view(id.clone(), cx));
        })
        // Seen until the picture is there, and when there is none.
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(icon(library_icon(view), metrics.s(40.), colors::text_subtle())),
        )
        .child(
            div().absolute().inset_0().child(
                cover_img(SharedString::from(format!("home-libs-img-{}", view.id)), picture)
                    .rounded(corner),
            ),
        )
        .child(div().absolute().inset_0().rounded(corner).border_1().border_color(border));

    div()
        .w(px(metrics.cw_card_w))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(metrics.s(10.)))
        .child(div().relative().w_full().h(px(metrics.cw_card_h)).child(card))
        .child(
            div()
                .px(px(2.))
                .text_size(px(metrics.card_title_px))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(colors::text_primary())
                .truncate()
                .child(ellipsis(view.name.clone())),
        )
        .into_any_element()
}

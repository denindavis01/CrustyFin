//! A person's page, opened from a title's credits: their photo, birth date and bio, then every
//! movie and show they worked on across the connected servers.

use crate::i18n::{tr, trf};
use gpui::{AnyElement, Entity, IntoElement, SharedString, div, prelude::*, px};

use crate::backend::models::MediaItem;
use crate::ui::app_state::CrustyFinState;
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{AmbientPagePalette, DisplayMetrics, colors, radii};
use crate::ui::widgets::cover_image::cover_img;
use crate::ui::widgets::media_card::render_poster_card_scaled;

fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase()
}

fn header(person: &MediaItem, metrics: &DisplayMetrics, ambient: &AmbientPagePalette) -> AnyElement {
    let photo_w = metrics.s(190.);
    let photo_h = (photo_w * 1.5).round();
    let born_line = crate::backend::credits::born_line(person);
    let name_initials = initials(&person.title);

    div()
        .w_full()
        .flex()
        .flex_row()
        .items_start()
        .gap(px(metrics.s(32.)))
        .child(
            div()
                .w(px(photo_w))
                .h(px(photo_h))
                .flex_shrink_0()
                .rounded(radii::media_card())
                .bg(ambient.card_placeholder)
                .border_1()
                .border_color(colors::border_subtle())
                .overflow_hidden()
                .child(
                    cover_img(
                        SharedString::from(format!("person-photo-{}", person.ui_key())),
                        person.poster_url.clone(),
                    )
                    .with_fallback(move || {
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(crate::ui::theme::ft(40.)))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(colors::text_muted())
                            .child(name_initials.clone())
                            .into_any_element()
                    }),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pt(px(metrics.s(6.)))
                .flex()
                .flex_col()
                .gap(px(metrics.s(10.)))
                .child(
                    div()
                        .text_size(px(metrics.t(34.)))
                        .line_height(px(metrics.lh(40.)))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(colors::text_primary())
                        .child(person.title.clone()),
                )
                .when_some(born_line, |col, line| {
                    col.child(
                        div()
                            .text_size(px(metrics.t(14.)))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(colors::text_secondary())
                            .child(line),
                    )
                })
                .when(!person.overview.trim().is_empty(), |col| {
                    col.child(
                        div()
                            .max_w(px(820.))
                            .pt(px(metrics.s(4.)))
                            .text_size(px(metrics.t(14.)))
                            .line_height(px(metrics.lh(22.)))
                            .text_color(colors::text_secondary())
                            .child(person.overview.trim().to_string()),
                    )
                }),
        )
        .into_any_element()
}

fn notice(icon_name: IconName, text: String) -> AnyElement {
    div()
        .py(px(56.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .child(icon(icon_name, 30., colors::text_subtle()))
        .child(
            div()
                .text_size(px(crate::ui::theme::ft(15.)))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(colors::text_secondary())
                .child(text),
        )
        .into_any_element()
}

/// The titles of a person's page or a collection's, as a grid.
pub fn render_titles(
    state: &CrustyFinState,
    entity: Entity<CrustyFinState>,
    metrics: &DisplayMetrics,
) -> AnyElement {
    let Some(page) = state.selected_media_for_details.as_ref() else {
        return div().into_any_element();
    };
    let titles = &state.details_titles;
    let cols = metrics.poster_cols;
    let col_h = metrics.poster_card_h;
    let count = titles.len();
    let loading = state.details_loading && titles.is_empty();

    let body: AnyElement = if loading {
        crate::ui::components::loading_skeleton::render_poster_grid_skeleton(
            "person-skel",
            metrics,
            2,
        )
        .into_any_element()
    } else if titles.is_empty() && state.details_fetch_failed() {
        let text = if page.is_person() {
            tr("Couldn't reach the server to list their movies and shows")
        } else {
            tr("Couldn't load what is in this collection")
        };
        notice(IconName::Info, text.into())
    } else if titles.is_empty() {
        let text = if page.is_person() {
            trf("No other movies or shows with {} on your servers", &[&page.title])
        } else {
            tr("Nothing here yet").to_string()
        };
        notice(IconName::Film, text)
    } else {
        crate::ui::widgets::virtual_grid::virtual_grid("person-grid", count, cols, 18., |i| {
            render_poster_card_scaled(
                &titles[i],
                "person",
                None,
                col_h,
                metrics.card_title_px,
                metrics.card_sub_px,
                metrics.scale,
                entity.clone(),
            )
            .into_any_element()
        })
        .into_any_element()
    };

    div()
        .flex()
        .flex_col()
        .gap(px(metrics.s(16.)))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(10.))
                .child(
                    div()
                        .text_size(px(metrics.section_title_px))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(colors::text_primary())
                        .child(tr("Movies & Shows")),
                )
                .when(count > 0, |row| {
                    row.child(
                        div()
                            .text_size(px(metrics.t(13.)))
                            .text_color(colors::text_muted())
                            .child(if count == 1 {
                                tr("1 title").to_string()
                            } else {
                                trf("{} titles", &[&count])
                            }),
                    )
                }),
        )
        .child(body)
        .into_any_element()
}

pub fn render_person_page(
    state: &CrustyFinState,
    entity: Entity<CrustyFinState>,
    metrics: &DisplayMetrics,
    ambient: &AmbientPagePalette,
) -> AnyElement {
    let Some(person) = state.selected_media_for_details.as_ref() else {
        return div().into_any_element();
    };
    let pad_x = metrics.page_pad_x;

    div()
        .w_full()
        .flex_shrink_0()
        .bg(ambient.page_deep)
        .pt(px(metrics.nav_height + metrics.s(36.)))
        .pb(px(64.))
        .px(px(pad_x))
        .flex()
        .flex_col()
        .gap(px(metrics.s(36.)))
        .child(header(person, metrics, ambient))
        .child(render_titles(state, entity, metrics))
        .into_any_element()
}

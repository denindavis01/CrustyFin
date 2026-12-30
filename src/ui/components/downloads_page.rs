//! The Downloads page: what is on this computer, what is on its way, and where it goes.

use crustyfin_core::downloads::{Change, Kind, State};
use gpui::{
    AnyElement, CursorStyle, ElementId, Entity, IntoElement, SharedString, Stateful, div,
    prelude::*, px,
};

use crate::i18n::{tr, trf};
use crate::ui::app_state::download_list::{explain, percent};
use crate::ui::app_state::{CrustyFinState, DownloadRow};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{DisplayMetrics, colors, format_bytes, radii};
use crate::ui::widgets::cover_image::cover_img;
use crate::ui::widgets::ellipsis_text::ellipsis;
use crate::ui::widgets::virtual_grid::virtual_grid;

fn bytes(n: u64) -> String {
    format_bytes(Some(i64::try_from(n).unwrap_or(i64::MAX)))
}

fn pill(id: impl Into<ElementId>, metrics: &DisplayMetrics) -> Stateful<gpui::Div> {
    div()
        .id(id.into())
        .cursor(CursorStyle::PointingHand)
        .flex_shrink_0()
        .h(px(metrics.s(30.)))
        .px(px(metrics.s(12.)))
        .rounded(radii::pill())
        .bg(colors::pill_surface())
        .border_1()
        .border_color(colors::border_subtle())
        .hover(|s| s.bg(colors::pill_hover()))
        .flex()
        .items_center()
        .gap(px(metrics.s(6.)))
        .text_size(px(metrics.t(12.)))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(colors::text_primary())
}

/// "The Show · S01E02", or the year.
fn below_title(row: &DownloadRow) -> String {
    let item = &row.download.title.item;
    if row.download.kind == Kind::Episode {
        let show = item.series_title.clone().unwrap_or_default();
        return match (item.season_number, item.episode_number) {
            (Some(season), Some(episode)) => format!("{show} · S{season:02}E{episode:02}"),
            _ => show,
        };
    }
    if item.year > 0 { item.year.to_string() } else { String::new() }
}

/// What is going on with it. `true`: it needs attention.
fn status(state: &CrustyFinState, row: &DownloadRow) -> (String, bool) {
    let d = &row.download;
    let so_far = || match d.size() {
        Some(size) => trf("{} of {}", &[&bytes(d.received()), &bytes(size)]),
        None => bytes(d.received()),
    };
    let reason = || {
        let server = state.download_server_name(&d.account);
        d.reason.as_ref().map(|r| explain(r, &server)).unwrap_or_default()
    };
    match d.state {
        State::Queued => (tr("Waiting for its turn").into(), false),
        State::Running => (format!("{}% · {}", percent(d), so_far()), false),
        State::Paused => (format!("{} · {}", tr("Paused"), so_far()), false),
        State::Waiting | State::Failed => (reason(), true),
        State::Done => {
            let size = bytes(d.size().unwrap_or(d.received()));
            let watched = d.title.item.is_played == Some(true);
            let changed = d.changed.map(|c| match c {
                Change::Newer => tr("Newer file on the server"),
                Change::Gone => tr("No longer on the server"),
            });
            let watched = watched.then(|| tr("Watched"));
            let parts = [Some(size.as_str()), watched, changed];
            (parts.into_iter().flatten().collect::<Vec<_>>().join(" · "), false)
        }
    }
}

fn render_row(
    state: &CrustyFinState,
    entity: &Entity<CrustyFinState>,
    metrics: &DisplayMetrics,
    row: &DownloadRow,
) -> AnyElement {
    let d = &row.download;
    let id = d.id.clone();
    let key = |what: &str| SharedString::from(format!("dl-{what}-{id}"));
    let (text, trouble) = status(state, row);
    let mut below = below_title(row);
    if d.is_update {
        let about = [below.as_str(), tr("Newer file")].into_iter().filter(|s| !s.is_empty());
        below = about.collect::<Vec<_>>().join(" · ");
    }
    let done = d.state == State::Done;
    let share = f32::from(percent(d)) / 100.;
    let confirming = state.download_list.confirming.as_deref() == Some(id.as_str());

    let act = |what: &str, ic: IconName, label: &'static str, go: fn(&mut CrustyFinState, &str, &mut gpui::Context<CrustyFinState>)| {
        let (st, id) = (entity.clone(), id.clone());
        pill(key(what), metrics)
            .child(icon(ic, metrics.s(13.), colors::text_primary()))
            .child(label)
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                st.update(cx, |s, cx| go(s, &id, cx));
            })
    };
    let main = match d.state {
        State::Running | State::Queued | State::Waiting => {
            Some(act("pause", IconName::Pause, tr("Pause"), |s, id, _| s.pause_download(id)))
        }
        State::Paused => {
            Some(act("resume", IconName::Play, tr("Resume"), |s, id, _| s.resume_download(id)))
        }
        State::Failed => {
            Some(act("retry", IconName::RotateCw, tr("Try again"), |s, id, _| s.resume_download(id)))
        }
        State::Done => Some(act("play", IconName::PlayFilled, tr("Play"), |s, id, cx| {
            s.play_download(id, cx);
        })),
    };
    let update = (done && d.changed == Some(Change::Newer)).then(|| {
        act("update", IconName::RotateCw, tr("Update"), |s, id, cx| s.update_download(id, cx))
    });
    let delete = {
        let (st, id) = (entity.clone(), id.clone());
        let color = if confirming { colors::white() } else { colors::text_muted() };
        pill(key("delete"), metrics)
            .when(confirming, |b| {
                b.bg(colors::red()).border_color(colors::red()).text_color(colors::white())
                    .hover(|s| s.bg(colors::red()))
            })
            .child(icon(IconName::Trash2, metrics.s(13.), color))
            .when(confirming, |b| b.child(tr("Click again to delete")))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                st.update(cx, |s, cx| s.press_delete_download(&id, cx));
            })
    };
    let st_open = entity.clone();
    let open_id = id.clone();
    div()
        .id(key("row"))
        .w_full()
        .h(px(metrics.s(96.)))
        .cursor(CursorStyle::PointingHand)
        .px(px(metrics.s(12.)))
        .rounded(radii::control())
        .bg(colors::ink_alpha(0.035))
        .border_1()
        .border_color(colors::border_faint())
        .hover(|s| s.bg(colors::ink_alpha(0.07)))
        .on_click(move |_, _, cx| {
            st_open.update(cx, |s, cx| s.open_download(&open_id, cx));
        })
        .flex()
        .items_center()
        .gap(px(metrics.s(14.)))
        .child(
            div()
                .w(px(metrics.s(46.)))
                .h(px(metrics.s(68.)))
                .flex_shrink_0()
                .rounded(px(6.))
                .overflow_hidden()
                .bg(colors::ink_alpha(0.08))
                .when(!row.poster.is_empty(), |b| b.child(cover_img(key("art"), row.poster.clone()))),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(metrics.s(4.)))
                .child(
                    div()
                        .truncate()
                        .text_size(px(metrics.t(14.)))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(colors::text_primary())
                        .child(ellipsis(d.title.item.title.clone())),
                )
                .when(!below.is_empty(), |col| {
                    col.child(
                        div()
                            .truncate()
                            .text_size(px(metrics.t(12.)))
                            .text_color(colors::text_muted())
                            .child(ellipsis(below)),
                    )
                })
                .child(
                    div()
                        .truncate()
                        .text_size(px(metrics.t(12.)))
                        .text_color(if trouble { colors::amber_light() } else { colors::text_secondary() })
                        .child(ellipsis(text)),
                )
                .when(!done && share > 0., |col| {
                    col.child(
                        div()
                            .h(px(3.))
                            .w_full()
                            .rounded(px(2.))
                            .bg(colors::ink_alpha(0.12))
                            .child(div().h_full().rounded(px(2.)).bg(colors::accent()).w(gpui::relative(share))),
                    )
                }),
        )
        .children(main)
        .children(update)
        .child(delete)
        .into_any_element()
}

fn section(
    id: &'static str,
    title: &str,
    rows: &[&DownloadRow],
    state: &CrustyFinState,
    entity: &Entity<CrustyFinState>,
    metrics: &DisplayMetrics,
    extra: Option<AnyElement>,
) -> Option<AnyElement> {
    if rows.is_empty() {
        return None;
    }
    let section = div()
        .flex()
        .flex_col()
        .gap(px(metrics.s(12.)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(metrics.s(12.)))
                .child(
                    div()
                        .text_size(px(metrics.section_title_px))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(colors::text_primary())
                        .child(title.to_owned()),
                )
                .children(extra),
        )
        .child(virtual_grid(id, rows.len(), 1, metrics.s(8.), |i| {
            render_row(state, entity, metrics, rows[i])
        }))
        .into_any_element();
    Some(section)
}

fn note(metrics: &DisplayMetrics, ic: IconName, amber: bool, text: String) -> AnyElement {
    let color = if amber { colors::amber_light() } else { colors::text_muted() };
    div()
        .flex()
        .items_center()
        .gap(px(metrics.s(8.)))
        .text_size(px(metrics.t(13.)))
        .text_color(if amber { colors::amber_light() } else { colors::text_secondary() })
        .child(icon(ic, metrics.s(14.), color))
        .child(div().flex_1().min_w_0().child(text))
        .into_any_element()
}

fn folder_line(state: &CrustyFinState, entity: &Entity<CrustyFinState>, metrics: &DisplayMetrics) -> AnyElement {
    let list = &state.download_list;
    let folder = state.download_folder();
    let (st_choose, st_reset) = (entity.clone(), entity.clone());
    let shown = folder.clone();
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(metrics.s(10.)))
        .child(icon(IconName::HardDrive, metrics.s(14.), colors::text_muted()))
        .child(
            div()
                .max_w(px(metrics.s(560.)))
                .truncate()
                .text_size(px(metrics.t(13.)))
                .text_color(colors::text_secondary())
                .child(ellipsis(folder.display().to_string())),
        )
        .when(!list.folder_missing, |row| {
            row.child(
                pill("dl-open-folder", metrics)
                    .child(tr("Open folder"))
                    .on_click(move |_, _, cx| cx.open_with_system(&shown)),
            )
        })
        .child(
            pill("dl-choose-folder", metrics)
                .child(tr("Change folder"))
                .on_click(move |_, _, cx| st_choose.update(cx, |s, cx| s.choose_download_folder(cx))),
        )
        .when(list.folder.is_some(), |row| {
            row.child(
                pill("dl-reset-folder", metrics)
                    .child(tr("Use CrustyFin's own folder"))
                    .on_click(move |_, _, cx| st_reset.update(cx, |s, cx| s.reset_download_folder(cx))),
            )
        })
        .into_any_element()
}

pub fn render_downloads_page(
    state: &CrustyFinState,
    entity: Entity<CrustyFinState>,
    metrics: &DisplayMetrics,
    cx: &gpui::App,
) -> AnyElement {
    let list = &state.download_list;
    let (mut done, coming): (Vec<_>, Vec<_>) =
        list.rows.iter().partition(|r| r.download.state == State::Done);
    done.sort_by_cached_key(|r| {
        let item = &r.download.title.item;
        let name = item.series_title.as_ref().unwrap_or(&item.title).to_lowercase();
        (name, item.season_number, item.episode_number)
    });
    let (shows, movies): (Vec<_>, Vec<_>) =
        done.into_iter().partition(|r| r.download.kind == Kind::Episode);
    let size: u64 = list.rows.iter().map(|r| r.download.received()).sum();
    let count = list.rows.len();
    let mut summary = match count {
        0 => vec![],
        1 => vec![tr("1 title").to_owned(), bytes(size)],
        n => vec![trf("{} titles", &[&n]), bytes(size)],
    };
    if let Some(free) = list.free {
        summary.push(trf("{} free", &[&bytes(free)]));
    }
    let unsent = state.unsent_titles(cx);
    let can_pause = coming.iter().any(|r| {
        matches!(r.download.state, State::Running | State::Queued | State::Waiting)
    });
    let st_all = entity.clone();
    let all = (coming.len() > 1).then(|| {
        let label = if can_pause { tr("Pause all") } else { tr("Resume all") };
        pill("dl-all", metrics)
            .child(label)
            .on_click(move |_, _, cx| st_all.update(cx, |s, _| s.pause_or_resume_all(can_pause)))
            .into_any_element()
    });

    div()
        .w_full()
        .pt(px(metrics.nav_height + metrics.s(28.)))
        .pb(px(metrics.s(64.)))
        .px(px(metrics.page_pad_x))
        .flex()
        .flex_col()
        .gap(px(metrics.s(30.)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(metrics.s(12.)))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(metrics.s(12.)))
                        .child(
                            div()
                                .text_size(px(metrics.t(28.)))
                                .font_weight(gpui::FontWeight::BLACK)
                                .text_color(colors::text_primary())
                                .child(tr("Downloads")),
                        )
                        .child(
                            div()
                                .text_size(px(metrics.t(13.)))
                                .text_color(colors::text_muted())
                                .child(summary.join(" · ")),
                        ),
                )
                .child(folder_line(state, &entity, metrics))
                .when(list.folder_missing, |col| {
                    col.child(note(
                        metrics,
                        IconName::AlertCircle,
                        true,
                        tr("This folder isn't there now, so nothing new can be downloaded. Connect its drive or choose another folder.").into(),
                    ))
                })
                .when(unsent > 0, |col| {
                    col.child(note(
                        metrics,
                        IconName::Clock,
                        false,
                        if unsent == 1 {
                            tr("How far you watched 1 title is saved here, and sent when its server answers").into()
                        } else {
                            trf("How far you watched {} titles is saved here, and sent when their server answers", &[&unsent])
                        },
                    ))
                }),
        )
        .when(count == 0, |col| {
            col.child(note(
                metrics,
                IconName::CloudDownload,
                false,
                tr("Nothing downloaded yet. The download button on the page of a movie or an episode puts it here, to watch without the server.").into(),
            ))
        })
        .children(section("dl-coming", tr("In progress"), &coming, state, &entity, metrics, all))
        .children(section("dl-movies", tr("Movies"), &movies, state, &entity, metrics, None))
        .children(section("dl-shows", tr("TV Shows"), &shows, state, &entity, metrics, None))
        .into_any_element()
}

//! Asks what becomes of downloads and of progress the server hasn't heard of, before someone
//! signs out, forgets a profile or removes a server.

use std::time::Duration;

use gpui::{Context, Entity, IntoElement, Render, Task, Window, div, prelude::*, px};

use super::profile_switcher_modal::{Btn, button_when};
use crate::i18n::{tr, trf};
use crate::tokio_rt::{AbortOnDrop, runtime};
use crate::ui::app_state::download_list::{LeftBehind, delete};
use crate::ui::app_state::{ActiveModal, CrustyFinState, Leaving};
use crate::ui::icons::{IconName, icon, spinner};
use crate::ui::theme::{colors, format_bytes, ft, radii};

/// So long the servers have to take what was watched.
const PATIENCE: Duration = Duration::from_secs(12);

pub struct LeaveModal {
    app_state: Entity<CrustyFinState>,
    leaving: Leaving,
    left: LeftBehind,
    /// The server is being told what was watched.
    sending: bool,
    /// Stops when the dialog closes.
    _send: Option<Task<()>>,
    deleting: bool,
    error: Option<String>,
}

impl LeaveModal {
    pub fn new(app_state: Entity<CrustyFinState>, leaving: Leaving, cx: &mut Context<Self>) -> Self {
        let left = app_state.read(cx).left_behind(&leaving);
        let mut this = Self {
            app_state,
            leaving,
            left,
            sending: false,
            _send: None,
            deleting: false,
            error: None,
        };
        this.send_progress(cx);
        this
    }

    fn send_progress(&mut self, cx: &mut Context<Self>) {
        let state = self.app_state.read(cx);
        if self.left.unsent == 0 {
            return;
        }
        let Some(send) = state.catch_up_before(&self.leaving) else {
            return;
        };
        self.sending = true;
        self._send = Some(cx.spawn(async move |this, cx| {
            let sent = async move { tokio::time::timeout(PATIENCE, send).await.is_ok() };
            let mut sent = AbortOnDrop(runtime().spawn(sent));
            let _ = (&mut sent.0).await;
            let _ = this.update(cx, |this, cx| {
                this.sending = false;
                this.left = this.app_state.read(cx).left_behind(&this.leaving);
                // Only the unsent progress was in the way.
                if this.left.is_empty() && !this.deleting {
                    this.leave(false, cx);
                }
                cx.notify();
            });
        }));
    }

    fn leave(&mut self, keep: bool, cx: &mut Context<Self>) {
        let leaving = self.leaving.clone();
        self.app_state.update(cx, |state, cx| {
            state.leave_now(&leaving, keep, cx);
            if matches!(state.active_modal, Some(ActiveModal::Leave(_))) {
                state.open_profile_switcher(None, cx);
            }
        });
    }

    fn delete_and_leave(&mut self, cx: &mut Context<Self>) {
        let left = self.app_state.read(cx).left_behind(&self.leaving);
        let downloads = self.app_state.read(cx).downloads.clone();
        let ids: Vec<_> = left.downloads.into_iter().map(|d| d.id).collect();
        let Some(downloads) = downloads.filter(|_| !ids.is_empty()) else {
            self.leave(false, cx);
            return;
        };
        self.deleting = true;
        self.error = None;
        cx.notify();
        // An open file can't be deleted everywhere.
        self.app_state.update(cx, |state, cx| state.stop_players(cx));
        cx.spawn(async move |this, cx| {
            let done = crate::tokio_rt::run_tokio(delete(downloads, ids)).await;
            let _ = this.update(cx, |this, cx| {
                this.deleting = false;
                match done {
                    Ok(()) => this.leave(false, cx),
                    Err(text) => {
                        this.left = this.app_state.read(cx).left_behind(&this.leaving);
                        this.error = Some(text);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Escape. `true`: the dialog stays.
    pub fn back_out(&mut self, _cx: &mut Context<Self>) -> bool {
        self.deleting
    }

    fn title(&self, cx: &Context<Self>) -> String {
        let state = self.app_state.read(cx);
        match &self.leaving {
            Leaving::SignOut => tr("Sign out?").into(),
            Leaving::ForgetProfile { user_id, server_url } => {
                let mut profiles = state.saved_profiles.iter();
                let profile = profiles.find(|p| p.user_id == *user_id && p.server_url == *server_url);
                let name = profile.map(|p| p.username.clone()).unwrap_or_default();
                trf("Forget {}?", &[&name])
            }
            Leaving::RemoveServer { id } => {
                let server = state.saved_servers.iter().find(|s| s.id == *id);
                let name = server.map(|s| state.server_display_label(s)).unwrap_or_default();
                trf("Remove {}?", &[&name])
            }
        }
    }

    fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let count = self.left.downloads.len();
        let everyone = matches!(self.leaving, Leaving::RemoveServer { .. });
        if count > 0 {
            let here: u64 = self.left.downloads.iter().map(|d| d.received()).sum();
            let size = format_bytes(Some(here as i64));
            lines.push(match (count, everyone) {
                (1, false) => trf("There is 1 download on this computer ({}).", &[&size]),
                (n, false) => trf("There are {} downloads on this computer ({}).", &[&n, &size]),
                (1, true) => trf(
                    "1 download from this server ({}) will be deleted, whichever profile it belongs to.",
                    &[&size],
                ),
                (n, true) => trf(
                    "{} downloads from this server ({}) will be deleted, for all of its profiles.",
                    &[&n, &size],
                ),
            });
        }
        if self.left.unsent > 0 {
            let n = self.left.unsent;
            lines.push(if everyone {
                tr("The server hasn't heard yet of everything you watched. What it hasn't heard is lost when you remove it.").into()
            } else if n == 1 {
                tr("The server hasn't heard yet how far you watched 1 title. If you don't keep that, it is lost.").into()
            } else {
                trf("The server hasn't heard yet how far you watched {} titles. If you don't keep that, it is lost.", &[&n])
            });
        }
        if !everyone {
            lines.push(tr("What you keep stays hidden from other profiles and is here again when you sign in with this profile.").into());
        }
        if self.left.downloads.iter().any(|d| d.is_away()) {
            lines.push(tr("Some of it is on a drive that isn't connected. If you delete now, those files stay on that drive.").into());
        }
        lines
    }
}

impl Render for LeaveModal {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let removes = matches!(self.leaving, Leaving::RemoveServer { .. });
        let has_downloads = !self.left.downloads.is_empty();
        let delete_label = match (&self.leaving, has_downloads) {
            (Leaving::RemoveServer { .. }, _) => tr("Delete and remove"),
            (_, true) => tr("Delete"),
            (_, false) => tr("Don't keep"),
        };
        let busy = self.deleting;
        // What is lost isn't known before the server has answered.
        let waits = self.sending || busy;
        super::modal_backdrop("leave-backdrop").items_center().p(px(24.)).child(
            div()
                .id("leave-panel")
                .w(px(540.))
                .max_w_full()
                .rounded(radii::modal())
                .bg(colors::modal_media_info())
                .border_1()
                .border_color(colors::border_subtle())
                .shadow_2xl()
                .p(px(24.))
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(
                    div()
                        .text_size(px(ft(18.)))
                        .font_weight(gpui::FontWeight::BLACK)
                        .text_color(colors::text_primary())
                        .child(self.title(cx)),
                )
                .children(self.lines().into_iter().map(|line| {
                    div()
                        .text_size(px(ft(13.)))
                        .line_height(px(ft(20.)))
                        .text_color(colors::text_secondary())
                        .child(line)
                }))
                .when(self.sending || busy, |col| {
                    let text = if busy { tr("Deleting…") } else { tr("Telling the server what you watched…") };
                    col.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(ft(13.)))
                            .text_color(colors::text_muted())
                            .child(spinner("leave-spinner", 14., colors::blue_light()))
                            .child(text),
                    )
                })
                .when_some(self.error.clone(), |col, text| {
                    col.child(
                        div()
                            .flex()
                            .items_start()
                            .gap(px(8.))
                            .text_size(px(ft(13.)))
                            .text_color(colors::red_light())
                            .child(icon(IconName::AlertCircle, 15., colors::red_light()))
                            .child(div().flex_1().min_w_0().child(text)),
                    )
                })
                .child(
                    div()
                        .pt(px(6.))
                        .flex()
                        .flex_wrap()
                        .justify_end()
                        .gap(px(10.))
                        .child(button_when(!busy, "leave-cancel", Btn::Plain).child(tr("Cancel")).on_click(
                            cx.listener(|this, _, _, cx| {
                                if !this.deleting {
                                    this.app_state.update(cx, |s, cx| s.open_profile_switcher(None, cx));
                                }
                            }),
                        ))
                        .child(button_when(!waits, "leave-delete", Btn::Danger).child(delete_label).on_click(
                            cx.listener(|this, _, _, cx| {
                                if !this.sending && !this.deleting {
                                    this.delete_and_leave(cx);
                                }
                            }),
                        ))
                        .when(!removes, |row| {
                            row.child(
                                button_when(!waits, "leave-keep", Btn::Primary).child(tr("Keep for next time")).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        if !this.sending && !this.deleting {
                                            this.leave(true, cx);
                                        }
                                    }),
                                ),
                            )
                        }),
                ),
        )
    }
}

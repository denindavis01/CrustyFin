//! Taking a title off the Home screen's Continue Watching or Next Up row, and Undo.
//!
//! Continue Watching lists what has a resume point, so taking a title off it clears that point
//! on the server, for every copy that has one. The title then leaves Continue Watching in every
//! Jellyfin app. Jellyfin can't hide a show from Next Up, so that is remembered on this device
//! for the account (`HiddenNextUp`) until Next Up offers another episode of the show.

use std::sync::Arc;

use crate::i18n::{tr, trf};
use gpui::{Context, WeakEntity};

use super::startup::Wait;
use super::{CrustyFinState, ToastAction};
use crate::backend::federation;
use crate::backend::models::{HiddenNextUp, MediaItem, release_watched_on};
pub use crate::library::HomeRow;
use crate::library::{
    PositionWrite, RESUME_LIMIT, TICKS_PER_SECOND, UserChange, load_watching, restore, row_title,
    send_positions, show_title, shows_of, take_where,
};

/// Cards taken off a row and where they were, so Undo can put them back: the row as shown, and
/// each server's own list that it is built from.
#[derive(Debug, Clone, Default)]
struct TakenCards {
    shown: Vec<(usize, MediaItem)>,
    per_server: Vec<(String, usize, MediaItem)>,
}

/// The last title taken off a row, kept for its toast's Undo.
#[derive(Debug, Clone)]
pub(super) struct RowRemoval {
    id: u64,
    generation: u64,
    row: HomeRow,
    title: String,
    taken: TakenCards,
    undo: Undo,
}

#[derive(Debug, Clone)]
enum Undo {
    /// The copies whose resume points were cleared, with the points they had.
    ResumePoints(Vec<CopyPosition>),
    /// The entries now hiding the show.
    Hidden(Vec<HiddenNextUp>),
}

/// One copy of a title and its resume point, in seconds.
#[derive(Debug, Clone)]
struct CopyPosition {
    server_id: String,
    user_id: Option<String>,
    item_id: String,
    secs: i64,
}

impl CrustyFinState {
    /// The Continue Watching card showing `item`, when it is on that row.
    pub fn continue_watching_card(&self, item: &MediaItem) -> Option<&MediaItem> {
        self.continue_watching.iter().find(|c| c.same_card(item))
    }

    /// The Next Up card of `item`'s show. `item` is the show or any of its episodes.
    pub fn next_up_card(&self, item: &MediaItem) -> Option<&MediaItem> {
        let shows = shows_of(item);
        if shows.is_empty() {
            return None;
        }
        self.next_up_shows
            .iter()
            .find(|card| shows_of(card).iter().any(|s| shows.contains(s)))
    }

    /// Take `item` off Continue Watching by clearing its resume point on the server, on every
    /// copy that has one. The toast offers Undo, which sets the points back.
    pub fn remove_from_continue_watching(&mut self, item: &MediaItem, cx: &mut Context<Self>) {
        let Some(card) = self.continue_watching_card(item).cloned() else {
            return;
        };
        if self.copies_still_connecting(&card) {
            self.show_toast(tr("Connecting"), false, cx);
            self.wait_for_server(Wait::Change, move |state, cx| {
                state.remove_from_continue_watching(&card, cx);
            });
            return;
        }
        let origins = federation::item_origins(&card);
        let resumable: Vec<_> = origins
            .iter()
            .filter(|o| o.state.progress.unwrap_or(0) > 0)
            .cloned()
            .collect();
        let copies: Vec<CopyPosition> = if resumable.is_empty() {
            origins
        } else {
            resumable
        }
        .into_iter()
        .map(|o| CopyPosition {
            secs: o.state.progress.unwrap_or(0).max(0),
            server_id: o.server_id,
            user_id: o.user_id,
            item_id: o.item_id,
        })
        .collect();
        let writes = self.position_writes(&copies, |_| 0);
        let taken = self.take_cards(HomeRow::ContinueWatching, &card);
        self.row_edits += 1;
        let removal = self.new_removal(
            HomeRow::ContinueWatching,
            row_title(&card),
            taken,
            Undo::ResumePoints(copies),
        );
        cx.notify();

        let jf = self.jellyfin.clone();
        let writing = self.row_writes.clone();
        let progress = self.progress.clone();
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let results = crate::tokio_rt::run_tokio(send_positions(jf, writes, None)).await;
            for (w, _) in results.iter().filter(|(_, outcome)| outcome.is_ok()) {
                if let Some(session) = &w.session {
                    progress.forget(&w.server_id, &session.user_id, &w.item_id);
                }
            }
            let _ = this.update(cx, |state, cx| {
                if state.content_generation != removal.generation {
                    return;
                }
                state.finish_clearing(removal, results, cx);
                drop(writing);
                state.reload_watching(None, cx);
            });
        })
        .detach();
    }

    /// Take `item`'s show off Next Up on this device, until Next Up offers another episode.
    pub fn remove_from_next_up(&mut self, item: &MediaItem, cx: &mut Context<Self>) {
        let Some(card) = self.next_up_card(item).cloned() else {
            return;
        };
        let pool = self.pool_view();
        let entries: Vec<HiddenNextUp> = federation::item_origins(&card)
            .into_iter()
            .filter_map(|o| {
                let user_id = o
                    .user_id
                    .or_else(|| pool.get(Some(&o.server_id)).map(|(_, s)| s.user_id.clone()))?;
                Some(HiddenNextUp {
                    series_id: o.series_id?,
                    server_id: o.server_id,
                    user_id,
                    episode_id: o.item_id,
                })
            })
            .collect();
        if entries.is_empty() {
            self.show_toast(tr("This show can't be taken off Next Up"), true, cx);
            return;
        }
        for entry in &entries {
            if !self.next_up_hidden.contains(entry) {
                self.next_up_hidden.push(entry.clone());
            }
        }
        self.save_hidden_next_up();
        let taken = self.take_cards(HomeRow::NextUp, &card);
        let removal = self.new_removal(
            HomeRow::NextUp,
            show_title(&card),
            taken,
            Undo::Hidden(entries),
        );
        self.offer_undo(removal, cx);
    }

    /// Put back what the removal `id` took off its row, if it is still the latest one.
    pub fn undo_row_removal(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(removal) = self.row_removal.take_if(|r| r.id == id) else {
            return;
        };
        self.toast = None;
        cx.notify();
        if removal.generation != self.content_generation {
            return;
        }
        let RowRemoval {
            row,
            title,
            taken,
            undo,
            generation,
            ..
        } = removal;
        match undo {
            Undo::Hidden(entries) => {
                self.next_up_hidden.retain(|h| !entries.contains(h));
                self.save_hidden_next_up();
                self.put_back(row, taken);
            }
            Undo::ResumePoints(copies) => {
                self.row_edits += 1;
                let writes = self.position_writes(&copies, |c| c.secs);
                let writing = self.row_writes.clone();
                let jf = self.jellyfin.clone();
                cx.spawn(async move |this: WeakEntity<Self>, cx| {
                    let results =
                        crate::tokio_rt::run_tokio(send_positions(jf, writes, None)).await;
                    let _ = this.update(cx, |state, cx| {
                        if state.content_generation != generation {
                            return;
                        }
                        let restored = results.iter().filter(|(_, r)| r.is_ok()).count();
                        if restored > 0 {
                            state.put_back(row, taken);
                        }
                        for (w, outcome) in &results {
                            if outcome.is_ok() {
                                let secs = w.ticks / TICKS_PER_SECOND;
                                state.apply_user_change(
                                    &w.server_id,
                                    &w.item_id,
                                    UserChange::Progress(secs),
                                );
                            }
                        }
                        state.drop_watched();
                        if let Some((w, err)) = first_failure(&results) {
                            let place = state.on_server(&w.server_id);
                            state.show_toast(
                                trf(
                                    "Couldn't put {} back on Continue Watching{}: {}",
                                    &[&title, &place, &err],
                                ),
                                true,
                                cx,
                            );
                        }
                        drop(writing);
                        state.reload_watching(None, cx);
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    /// Keep the hidden shows, the newest `HiddenNextUp::MAX_KEPT` of them.
    pub(super) fn save_hidden_next_up(&mut self) {
        let extra = self
            .next_up_hidden
            .len()
            .saturating_sub(HiddenNextUp::MAX_KEPT);
        self.next_up_hidden.drain(..extra);
        let _ = self.cache.set_hidden_next_up(&self.next_up_hidden);
    }

    fn finish_clearing(
        &mut self,
        removal: RowRemoval,
        results: Vec<(PositionWrite, Result<(), String>)>,
        cx: &mut Context<Self>,
    ) {
        let Some((w, err)) = first_failure(&results) else {
            for (w, _) in &results {
                self.apply_user_change(&w.server_id, &w.item_id, UserChange::Progress(0));
            }
            self.offer_undo(removal, cx);
            return;
        };
        // A copy that kept its resume point keeps the title on the row.
        let message = trf(
            "Couldn't remove {} from Continue Watching{}: {}",
            &[&removal.title, &self.on_server(&w.server_id), &err],
        );
        self.put_back(removal.row, removal.taken);
        for (w, outcome) in &results {
            if outcome.is_ok() {
                self.apply_user_change(&w.server_id, &w.item_id, UserChange::Progress(0));
            }
        }
        self.drop_watched();
        self.show_toast(message, true, cx);
    }

    /// The newest change to Continue Watching, or `None` while one is still on its way. An answer
    /// asked for then, or before a newer change, may be from before it.
    pub(super) fn settled_edits(&self) -> Option<u64> {
        (Arc::strong_count(&self.row_writes) == 1).then_some(self.row_edits)
    }

    /// Ask the servers, or `only` one, for Continue Watching and Next Up again once every removal
    /// and Undo is through: an episode taken off the first may be its show's next one now. After
    /// another one the answers are out of date.
    pub(super) fn reload_watching(&mut self, only: Option<&str>, cx: &mut Context<Self>) {
        if self.settled_edits().is_none() {
            return;
        }
        let at = |s: &Self| (s.content_generation, s.load_epoch, s.row_edits);
        let asked_at = at(self);
        let members = self.federated_sessions.iter().zip(self.member_targets());
        let targets: Vec<_> = members
            .filter(|(m, _)| m.is_online && !m.auth_failed)
            .filter(|(m, _)| only.is_none_or(|id| m.tag.server_id == id))
            .map(|(_, target)| target)
            .collect();
        for target in targets {
            let jf = self.jellyfin.clone();
            cx.spawn(async move |this: WeakEntity<Self>, cx| {
                let (tag, (watching, next_up)) = crate::tokio_rt::run_tokio(async move {
                    let rows = load_watching(&jf, &target).await;
                    (target.tag, rows)
                })
                .await;
                let _ = this.update(cx, |state, cx| {
                    if at(state) != asked_at {
                        return;
                    }
                    let Some(snap) = state.federation_snapshots.get_mut(&tag.server_id) else {
                        return;
                    };
                    if let Ok(watching) = watching {
                        snap.continue_watching = watching;
                    }
                    if let Ok(next_up) = next_up {
                        let hidden = &mut state.next_up_hidden;
                        let released =
                            release_watched_on(hidden, &tag.server_id, &tag.user_id, &next_up);
                        snap.next_up = next_up;
                        if released {
                            state.save_hidden_next_up();
                        }
                    }
                    state.startup.unsaved.insert(tag.server_id);
                    state.rebuild_merged_content();
                    cx.notify();
                });
            })
            .detach();
        }
    }

    fn new_removal(
        &mut self,
        row: HomeRow,
        title: String,
        taken: TakenCards,
        undo: Undo,
    ) -> RowRemoval {
        let id = self.next_removal_id;
        self.next_removal_id += 1;
        RowRemoval {
            id,
            generation: self.content_generation,
            row,
            title,
            taken,
            undo,
        }
    }

    fn offer_undo(&mut self, removal: RowRemoval, cx: &mut Context<Self>) {
        let message = trf("Removed {} from {}", &[&removal.title, &removal.row.name()]);
        let action = ToastAction::UndoRemoval(removal.id);
        self.row_removal = Some(removal);
        self.show_toast_with_action(message, action, cx);
    }

    /// " on <server>" when several servers are shown, so a failure says which one.
    fn on_server(&self, server_id: &str) -> String {
        if !self.federation_active() {
            return String::new();
        }
        self.pool_view()
            .get(Some(server_id))
            .map(|(tag, _)| trf(" on {}", &[&tag.server_name]))
            .unwrap_or_default()
    }

    fn position_writes(
        &self,
        copies: &[CopyPosition],
        secs: impl Fn(&CopyPosition) -> i64,
    ) -> Vec<PositionWrite> {
        let pool = self.pool_view();
        copies
            .iter()
            .map(|c| PositionWrite {
                server_id: c.server_id.clone(),
                item_id: c.item_id.clone(),
                ticks: secs(c).max(0) * TICKS_PER_SECOND,
                // Only the account the copy came from may change it.
                session: pool
                    .get(Some(&c.server_id))
                    .filter(|(_, s)| c.user_id.as_ref().is_none_or(|u| u == &s.user_id))
                    .map(|(_, s)| s.clone()),
            })
            .collect()
    }

    fn row_mut(&mut self, row: HomeRow) -> &mut Vec<MediaItem> {
        match row {
            HomeRow::ContinueWatching => &mut self.continue_watching,
            HomeRow::NextUp => &mut self.next_up_shows,
        }
    }

    fn take_cards(&mut self, row: HomeRow, card: &MediaItem) -> TakenCards {
        let origins = federation::item_origins(card);
        let is_card = |m: &MediaItem| {
            origins
                .iter()
                .any(|o| m.has_origin(Some(o.server_id.as_str()), &o.item_id))
        };
        let mut taken = TakenCards {
            shown: take_where(self.row_mut(row), is_card),
            per_server: Vec::new(),
        };
        for (server, snap) in &mut self.federation_snapshots {
            let list = match row {
                HomeRow::ContinueWatching => &mut snap.continue_watching,
                HomeRow::NextUp => &mut snap.next_up,
            };
            let cards = take_where(list, is_card);
            if !cards.is_empty() {
                self.startup.unsaved.insert(server.clone());
            }
            taken
                .per_server
                .extend(cards.into_iter().map(|(i, m)| (server.clone(), i, m)));
        }
        taken
    }

    /// A card that was put back may be watched, when not all of its copies could be written.
    fn drop_watched(&mut self) {
        self.continue_watching.retain(|m| !m.is_watched());
    }

    fn put_back(&mut self, row: HomeRow, taken: TakenCards) {
        restore(self.row_mut(row), taken.shown);
        for (server, i, card) in taken.per_server {
            if let Some(snap) = self.federation_snapshots.get_mut(&server) {
                let list = match row {
                    HomeRow::ContinueWatching => &mut snap.continue_watching,
                    HomeRow::NextUp => &mut snap.next_up,
                };
                restore(list, vec![(i, card)]);
                self.startup.unsaved.insert(server);
            }
        }
        self.continue_watching.truncate(RESUME_LIMIT);
        // Next Up may have got the episode meanwhile.
        let next_up = std::mem::take(&mut self.next_up_shows);
        self.next_up_shows =
            federation::exclude_resumable_next_up(next_up, &self.continue_watching);
        self.next_up_shows.truncate(RESUME_LIMIT);
    }
}

fn first_failure(
    results: &[(PositionWrite, Result<(), String>)],
) -> Option<(&PositionWrite, &String)> {
    results
        .iter()
        .find_map(|(w, r)| r.as_ref().err().map(|e| (w, e)))
}

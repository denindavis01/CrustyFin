//! Taking a title off Continue Watching or Next Up, and Undo.
//!
//! Taking a title off Continue Watching clears its resume point on the server, for every copy that
//! has one. Jellyfin can't hide a show from Next Up, so that is remembered on this device until
//! Next Up offers another of its episodes.

use std::sync::Arc;

use anyhow::{Context as _, bail};
use futures::future::join_all;

use super::{Epoch, Events, ItemRef, LibraryStore, State, StoreEvent};
use crate::federation;
use crate::i18n::{tr, trf};
use crate::library::{
    HomeRow, PoolView, PositionWrite, RESUME_LIMIT, TICKS_PER_SECOND, UserChange, restore,
    row_title, send_positions, show_title, shows_of, take_where,
};
use crate::models::{HiddenNextUp, MediaItem};

/// Cards taken off a row and where they were: the row as shown, and each server's own list that
/// it is built from.
#[derive(Default)]
struct TakenCards {
    shown: Vec<(usize, MediaItem)>,
    per_server: Vec<(String, usize, MediaItem)>,
}

/// The last title taken off a row, kept for Undo.
pub(super) struct RowRemoval {
    id: u64,
    row: HomeRow,
    title: String,
    taken: TakenCards,
    undo: Undo,
}

enum Undo {
    /// The copies whose resume points were cleared, with the points they had.
    ResumePoints(Vec<CopyPosition>),
    /// The entries now hiding the show.
    Hidden(Vec<HiddenNextUp>),
}

/// One copy of a title and its resume point, in seconds.
struct CopyPosition {
    server_id: String,
    user_id: Option<String>,
    item_id: String,
    secs: i64,
}

type Outcomes = Vec<(PositionWrite, Result<(), String>)>;

impl LibraryStore {
    /// Take a title off a Home row. The toast that follows offers Undo.
    pub async fn remove_from_row(&self, item: &ItemRef, row: HomeRow) -> anyhow::Result<()> {
        if !self.copies_settled(item).await {
            return Ok(());
        }
        match row {
            HomeRow::ContinueWatching => self.clear_resume_point(item).await,
            HomeRow::NextUp => self.hide_show(item),
        }
    }

    async fn clear_resume_point(&self, item: &ItemRef) -> anyhow::Result<()> {
        let (pool, generation) = self.pool();
        let (removal, writes, writing) = self
            .update_for(generation, |st, events| {
                let card = st
                    .lib
                    .continue_watching
                    .iter()
                    .find(|m| m.has_origin(Some(&item.server_id), &item.item_id))?
                    .clone();
                let origins = federation::item_origins(&card);
                let has_point = |secs: Option<i64>| secs.unwrap_or(0) > 0;
                let any_point = origins.iter().any(|o| has_point(o.state.progress));
                let copies: Vec<CopyPosition> = origins
                    .into_iter()
                    .filter(|o| !any_point || has_point(o.state.progress))
                    .map(|o| CopyPosition {
                        secs: o.state.progress.unwrap_or(0).max(0),
                        server_id: o.server_id,
                        user_id: o.user_id,
                        item_id: o.item_id,
                    })
                    .collect();
                let writes = position_writes(&pool, &copies, |_| 0);
                let taken = st.take_cards(HomeRow::ContinueWatching, &card);
                st.row_edits += 1;
                st.rows_changed(events);
                Some((
                    RowRemoval {
                        id: st.new_removal_id(),
                        row: HomeRow::ContinueWatching,
                        title: row_title(&card),
                        taken,
                        undo: Undo::ResumePoints(copies),
                    },
                    writes,
                    st.row_writes.clone(),
                ))
            })
            .flatten()
            .context(tr("This title isn't on Continue Watching any more"))?;
        let sink = self.sink(generation);
        let results = send_positions(self.0.jf.clone(), writes, Some(&sink)).await;
        let done = self.update_for(generation, |st, events| {
            let failed = failure(st, &results);
            if let Some((place, err)) = &failed {
                // A copy that kept its resume point keeps the title on the row.
                events.push(StoreEvent::error(trf(
                    "Couldn't remove {} from Continue Watching{}: {}",
                    &[&removal.title, place, err],
                )));
                st.put_back(removal.row, removal.taken);
                st.rows_changed(events);
            } else {
                st.offer_undo(removal, events);
            }
            for (write, outcome) in &results {
                if outcome.is_ok() {
                    if let Some(session) = &write.session {
                        let (server, item) = (&write.server_id, &write.item_id);
                        self.0.progress.forget(server, &session.user_id, item);
                    }
                    let cleared = UserChange::Progress(0);
                    st.apply(&write.server_id, &write.item_id, cleared, events);
                }
            }
            st.drop_watched();
            drop(writing);
            st.epoch()
        });
        self.reload_rows(done).await;
        Ok(())
    }

    /// Ask for both rows again once every removal and Undo is through: an episode taken off
    /// Continue Watching may be its show's next one now.
    async fn reload_rows(&self, done: Option<Epoch>) {
        let Some(at) = done else {
            return;
        };
        let members = self
            .lock()
            .members
            .iter()
            .map(|m| m.tag.server_id.clone())
            .collect::<Vec<_>>();
        let online = members.iter().filter(|id| self.is_online(id));
        join_all(online.map(|id| self.reload_watching(id, at))).await;
    }

    fn hide_show(&self, item: &ItemRef) -> anyhow::Result<()> {
        let (pool, generation) = self.pool();
        self.update_for(generation, |st, events| {
            let named = st
                .find(item)
                .context(tr("This show isn't on Next Up any more"))?;
            let shows = shows_of(named);
            let card = st
                .lib
                .next_up
                .iter()
                .find(|card| shows_of(card).iter().any(|s| shows.contains(s)))
                .context(tr("This show isn't on Next Up any more"))?
                .clone();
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
                bail!(tr("This show can't be taken off Next Up"));
            }
            for entry in &entries {
                if !st.hidden.contains(entry) {
                    st.hidden.push(entry.clone());
                }
            }
            self.save_hidden(st);
            let taken = st.take_cards(HomeRow::NextUp, &card);
            let removal = RowRemoval {
                id: st.new_removal_id(),
                row: HomeRow::NextUp,
                title: show_title(&card),
                taken,
                undo: Undo::Hidden(entries),
            };
            st.offer_undo(removal, events);
            st.rows_changed(events);
            Ok(())
        })
        .unwrap_or(Ok(()))
    }

    /// Put back what a toast's Undo refers to, if it is still the latest removal.
    pub async fn undo(&self, id: u64) {
        let (pool, generation) = self.pool();
        let removal = self.update_for(generation, |st, events| {
            let removal = st.removal.take_if(|r| r.id == id)?;
            match removal.undo {
                Undo::Hidden(entries) => {
                    st.hidden.retain(|h| !entries.contains(h));
                    self.save_hidden(st);
                    st.put_back(removal.row, removal.taken);
                    st.rows_changed(events);
                    None
                }
                Undo::ResumePoints(copies) => {
                    st.row_edits += 1;
                    let writes = position_writes(&pool, &copies, |c| c.secs);
                    let writing = st.row_writes.clone();
                    Some((removal.row, removal.title, removal.taken, writes, writing))
                }
            }
        });
        let Some(Some((row, title, taken, writes, writing))) = removal else {
            return;
        };
        let sink = self.sink(generation);
        let results = send_positions(self.0.jf.clone(), writes, Some(&sink)).await;
        let done = self.update_for(generation, |st, events| {
            if results.iter().any(|(_, r)| r.is_ok()) {
                st.put_back(row, taken);
                st.rows_changed(events);
            }
            for (write, outcome) in &results {
                if outcome.is_ok() {
                    let restored = UserChange::Progress(write.ticks / TICKS_PER_SECOND);
                    st.apply(&write.server_id, &write.item_id, restored, events);
                }
            }
            st.drop_watched();
            if let Some((place, err)) = failure(st, &results) {
                events.push(StoreEvent::error(trf(
                    "Couldn't put {} back on Continue Watching{}: {}",
                    &[&title, &place, &err],
                )));
            }
            drop(writing);
            st.epoch()
        });
        self.reload_rows(done).await;
    }

    /// Keep the hidden shows, the newest `HiddenNextUp::MAX_KEPT` of them.
    fn save_hidden(&self, st: &mut State) {
        let extra = st.hidden.len().saturating_sub(HiddenNextUp::MAX_KEPT);
        st.hidden.drain(..extra);
        let _ = self.0.cache.set_hidden_next_up(&st.hidden);
    }
}

/// The first write that failed: " on <server>" when several are shown, and why.
fn failure(st: &State, results: &Outcomes) -> Option<(String, String)> {
    let (write, err) = results
        .iter()
        .find_map(|(w, r)| r.as_ref().err().map(|e| (w, e.clone())))?;
    let place = st
        .member(&write.server_id)
        .filter(|_| st.members.len() > 1)
        .map(|m| trf(" on {}", &[&m.tag.server_name]))
        .unwrap_or_default();
    Some((place, err))
}

fn position_writes(
    pool: &PoolView,
    copies: &[CopyPosition],
    secs: impl Fn(&CopyPosition) -> i64,
) -> Vec<PositionWrite> {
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

impl State {
    /// The newest change to Continue Watching, or `None` while one is still on its way. An answer
    /// asked for then, or before a newer change, may be from before it.
    pub(super) fn settled_edits(&self) -> Option<u64> {
        (Arc::strong_count(&self.row_writes) == 1).then_some(self.row_edits)
    }

    fn new_removal_id(&mut self) -> u64 {
        self.next_removal_id += 1;
        self.next_removal_id
    }

    fn offer_undo(&mut self, removal: RowRemoval, events: &mut Events) {
        events.push(StoreEvent::Toast {
            message: trf("Removed {} from {}", &[&removal.title, &removal.row.name()]),
            is_error: false,
            undo: Some(removal.id),
        });
        self.removal = Some(removal);
    }

    fn rows_changed(&mut self, events: &mut Events) {
        self.revision += 1;
        events.push(StoreEvent::LibraryUpdated {
            revision: self.revision,
        });
    }

    fn row_mut(&mut self, row: HomeRow) -> &mut Vec<MediaItem> {
        match row {
            HomeRow::ContinueWatching => &mut self.lib.continue_watching,
            HomeRow::NextUp => &mut self.lib.next_up,
        }
    }

    fn take_cards(&mut self, row: HomeRow, card: &MediaItem) -> TakenCards {
        let origins = federation::item_origins(card);
        let is_card = |m: &MediaItem| {
            origins
                .iter()
                .any(|o| m.has_origin(Some(&o.server_id), &o.item_id))
        };
        let shown = take_where(self.row_mut(row), is_card);
        let mut per_server = Vec::new();
        for (server, snap) in &mut self.snapshots {
            let list = match row {
                HomeRow::ContinueWatching => &mut snap.continue_watching,
                HomeRow::NextUp => &mut snap.next_up,
            };
            let taken = take_where(list, is_card);
            if !taken.is_empty() {
                self.unsaved.insert(server.clone());
            }
            per_server.extend(taken.into_iter().map(|(i, m)| (server.clone(), i, m)));
        }
        TakenCards { shown, per_server }
    }

    /// A card that was put back may be watched, when not all of its copies could be written.
    fn drop_watched(&mut self) {
        self.lib.continue_watching.retain(|m| !m.is_watched());
    }

    fn put_back(&mut self, row: HomeRow, taken: TakenCards) {
        restore(self.row_mut(row), taken.shown);
        for (server, i, card) in taken.per_server {
            if let Some(snap) = self.snapshots.get_mut(&server) {
                let list = match row {
                    HomeRow::ContinueWatching => &mut snap.continue_watching,
                    HomeRow::NextUp => &mut snap.next_up,
                };
                restore(list, vec![(i, card)]);
                self.unsaved.insert(server);
            }
        }
        self.lib.continue_watching.truncate(RESUME_LIMIT);
        // Next Up may have got the episode meanwhile.
        let next_up = std::mem::take(&mut self.lib.next_up);
        self.lib.next_up =
            federation::exclude_resumable_next_up(next_up, &self.lib.continue_watching);
        self.lib.next_up.truncate(RESUME_LIMIT);
    }
}

//! Home as it was at the last launch, shown until the servers answer.
//!
//! Each server's part of Home is kept in the database and put back before the first frame. What
//! is asked of a server that hasn't answered yet waits for it instead of failing.

use std::collections::HashSet;

use gpui::Context;
use gpui::http_client::AsyncBody;

use super::{CrustyFinState, ViewCategory};
use crate::backend::federation;
use crate::backend::models::{HomeSectionKind, LibraryView, MediaItem, SourceKey};
use crate::library::{MemberSnapshot, SavedHome, UserChange, next_spotlight};

type Action = Box<dyn FnOnce(&mut CrustyFinState, &mut Context<CrustyFinState>)>;

/// What waits for a server. Of all but changes only the last one counts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Wait {
    /// The open library tab.
    View,
    /// The open details page.
    Details,
    Play,
    /// A change to a title, such as marking it watched.
    Change,
}

#[derive(Default)]
pub(super) struct Startup {
    /// The spotlight is one put back at launch. It stays while the app is open.
    pub(super) restored_hero: bool,
    /// Servers whose part of Home changed since it was saved.
    pub(super) unsaved: HashSet<String>,
    /// Servers that didn't answer the load that is running.
    pub(super) given_up: HashSet<String>,
    /// Servers whose Home rows are shown while the load that is running fetches their libraries.
    pub(super) early: HashSet<String>,
    /// Changes made during that load, by server and title.
    pub(super) changes: Vec<(String, String, UserChange)>,
    waiting: Vec<(Wait, Action)>,
}

impl CrustyFinState {
    /// Show Home as the servers last returned it. Without the signed-in server's part there is
    /// nothing to show.
    pub(super) fn restore_home(&mut self) {
        if self.active_session.is_none() {
            return;
        }
        self.rebuild_federation_pool();
        self.sync_downloads();
        let mut picks = Vec::new();
        for m in &self.federated_sessions {
            match self.cache.saved_home(&m.tag.server_id, &m.tag.user_id) {
                Some(saved) => {
                    let (snapshot, spotlight) = saved.into_snapshot(&m.tag);
                    self.federation_snapshots
                        .insert(m.tag.server_id.clone(), snapshot);
                    picks.push(spotlight);
                }
                None if m.is_primary => return,
                None => {}
            }
        }
        self.rebuild_merged_content();
        let hero = federation::merge_spotlight(picks);
        if !hero.is_empty() {
            self.hero_items = hero;
        }
        self.startup.restored_hero = !self.hero_items.is_empty();
    }

    /// Keep what changed of Home for the next launch. It waits while something loads or plays.
    pub(super) fn save_homes(&mut self, cx: &mut Context<Self>) {
        let external = &self.active_external_sessions;
        if self.startup.unsaved.is_empty()
            || self.is_loading_content
            || external.iter().any(|r| r.lock().is_ok_and(|r| !r.finished))
            || self.active_inbuilt_player.is_some()
            || self.active_pip_session.is_some()
        {
            return;
        }
        let primary = self.federated_sessions.iter().find(|m| m.is_primary);
        let primary = primary.map(|m| m.tag.server_id.clone());
        let mut starts_with = None;
        let homes: Vec<_> = std::mem::take(&mut self.startup.unsaved)
            .iter()
            .filter_map(|id| self.federation_snapshots.get(id).filter(|s| s.is_live()))
            .map(|s| {
                let picks = next_spotlight(&s.recent, &s.movies, &s.shows, self.launch_seed);
                if primary.as_ref() == Some(&s.tag.server_id) {
                    starts_with = picks.first().cloned();
                }
                (s.tag.clone(), SavedHome::of(s, picks))
            })
            .collect();
        let (cache, turn) = (self.cache.clone(), self.cache.home_turn());
        crate::tokio_rt::runtime().spawn_blocking(move || {
            for (tag, home) in homes {
                if let Err(err) = cache.save_home(&tag.server_id, &tag.user_id, &home, turn) {
                    log::warn!("Home wasn't saved: {err:#}");
                }
            }
        });
        if let Some(item) = starts_with.filter(|_| self.shows_spotlight()) {
            fetch_ahead([Some(item.backdrop_url), item.logo_url], cx);
        }
    }

    fn shows_spotlight(&self) -> bool {
        let sections = self.home_prefs.normalized().sections;
        sections
            .iter()
            .any(|s| s.enabled && s.kind == HomeSectionKind::HeroSpotlight)
    }

    /// A server's Home rows are there while its libraries are still on their way. When they are
    /// known from an earlier load, everything changes at once instead.
    pub(super) fn apply_home_snapshot(
        &mut self,
        snap: MemberSnapshot,
        edits: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        let known = self.federation_snapshots.get(&snap.tag.server_id);
        if known.is_none_or(|s| s.movies.is_empty() && s.shows.is_empty()) {
            self.startup.early.insert(snap.tag.server_id.clone());
            self.apply_member_snapshot(snap, edits, cx);
        }
    }

    /// The libraries were asked for before what was changed since, and the Home rows shown
    /// meanwhile are the newer ones.
    pub(super) fn caught_up(&self, mut snap: MemberSnapshot) -> MemberSnapshot {
        let id = snap.tag.server_id.clone();
        if self.startup.early.contains(&id)
            && let Some(shown) = self.federation_snapshots.get(&id)
        {
            snap = MemberSnapshot {
                movies: snap.movies,
                shows: snap.shows,
                ..shown.clone()
            };
        }
        for (server, item, change) in &self.startup.changes {
            if *server == id {
                snap.apply_change(item, *change);
            }
        }
        snap
    }

    /// `item` is only on servers that can't be asked yet, and one of them may still answer.
    pub(super) fn still_connecting(&self, item: &MediaItem) -> bool {
        let origins = federation::item_origins(item);
        self.awaits_any(origins.iter().map(|o| o.server_id.as_str()))
    }

    /// Like [`Self::still_connecting`], for a library tab.
    pub(super) fn view_still_connecting(&self, view: &LibraryView) -> bool {
        let targets = view.targets();
        self.awaits_any(targets.iter().map(|(server, _)| server.as_str()))
    }

    fn awaits_any<'a>(&self, servers: impl Iterator<Item = &'a str>) -> bool {
        let pool = self.pool_view();
        let mut awaited = false;
        for server in servers {
            if pool.get(Some(server)).is_some() {
                return false;
            }
            awaited |= self.awaits(server);
        }
        awaited
    }

    pub(super) fn awaits(&self, server: &str) -> bool {
        let shown = self.federation_snapshots.get(server);
        self.is_loading_content
            && shown.is_some_and(|s| !s.is_live())
            && !self.startup.given_up.contains(server)
    }

    /// Some server with a copy of `item` may still answer. A change is for all of them.
    pub(super) fn copies_still_connecting(&self, item: &MediaItem) -> bool {
        let origins = federation::item_origins(item);
        origins.iter().any(|o| self.awaits(&o.server_id))
    }

    /// Play `item` once the server it is to come from has answered. `saved` tells that the card is
    /// from the last launch.
    pub(super) fn play_when_connected(
        &mut self,
        item: MediaItem,
        source: Option<SourceKey>,
        audio: Option<i32>,
        subtitle: Option<Option<i32>>,
        resume: bool,
        saved: bool,
    ) {
        let order = self.remote.call_off();
        self.wait_for_server(Wait::Play, move |state, cx| {
            if !state.remote.is_newest(order) {
                return;
            }
            // A saved card may have an old place to resume from.
            let item = match state.card_now(&item) {
                _ if !saved => item,
                Some(now) => now,
                None if state.is_loading_content && item.playback_position_seconds > Some(0) => {
                    // The libraries know it.
                    state.play_when_connected(item, source, audio, subtitle, resume, saved);
                    return;
                }
                None => MediaItem {
                    playback_position_seconds: None,
                    ..item
                },
            };
            state.play_item(item, source, audio, subtitle, resume, cx);
        });
    }

    fn card_now(&self, item: &MediaItem) -> Option<MediaItem> {
        let rows = self.continue_watching.iter().chain(&self.next_up_shows);
        let catalogs = self.movies_catalog.iter().chain(&self.shows_catalog);
        let recent = self.recently_added.iter();
        let recent = recent
            .chain(&self.recently_added_movies)
            .chain(self.recent_libraries.iter().flat_map(|row| &row.items));
        let mut cards = rows
            .chain(catalogs)
            .chain(recent)
            .chain(&self.youtube_catalog);
        cards.find(|m| m.same_card(item)).cloned()
    }

    /// Do `action` once a server has answered. It has to check again whether that was the one.
    pub(super) fn wait_for_server(
        &mut self,
        kind: Wait,
        action: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        if kind != Wait::Change {
            self.startup.waiting.retain(|(k, _)| *k != kind);
        }
        self.startup.waiting.push((kind, Box::new(action)));
    }

    /// A server answered or was given up on.
    pub(super) fn server_settled(&mut self, cx: &mut Context<Self>) {
        for (_, action) in std::mem::take(&mut self.startup.waiting) {
            action(self, cx);
        }
        // A tab opened meanwhile was left to the load that has just ended.
        if !self.is_loading_content
            && matches!(
                self.active_view_category(),
                ViewCategory::Movies | ViewCategory::TvShows | ViewCategory::YouTube
            )
        {
            self.ensure_active_view_loaded(cx);
        }
    }
}

/// Leave pictures on the disk, where the next launch finds them.
fn fetch_ahead(urls: [Option<String>; 2], cx: &mut Context<CrustyFinState>) {
    let client = cx.http_client();
    cx.background_executor()
        .spawn(async move {
            for url in urls.into_iter().flatten().filter(|u| !u.is_empty()) {
                if let Err(err) = client.get(&url, AsyncBody::empty(), true).await {
                    log::debug!("A picture wasn't fetched ahead: {err}");
                }
            }
        })
        .detach();
}

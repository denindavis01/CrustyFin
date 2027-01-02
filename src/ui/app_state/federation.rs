//! Unified Library: the pool of signed-in servers, loading every server's libraries into one,
//! and sending each request about an item to the server that item came from.
//!
//! The signed-in profile (`active_session`) is the primary server: it owns the home layout,
//! preferences and the admin dashboard. With the Unified Library on, the other saved servers in
//! `FederationSettings::members` take part too, each with its own saved profile, endpoint,
//! token and health. Requests always go straight to the server that owns the item, so a token
//! never leaves its own server.

use crate::i18n::{tr, trf};
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::Context;

use super::CrustyFinState;
use crate::backend::federation::{self, OriginTag};
use crate::backend::models::{
    CopyState, FederatedItemRef, FederationMember, FederationSettings, JellyfinServer, JellyfinSession,
    MediaItem, SourceKey, release_watched_on,
};
use crate::backend::normalizer::normalize_server_url;
use crate::library::{
    MemberSnapshot, MemberTarget, MergeInputs, PoolView, RESUME_LIMIT, RecentChoices, linked_profile,
    load_member_snapshot, merge_library, renew_spotlight,
};

/// A server taking part in the Unified Library, and how it is doing.
#[derive(Debug, Clone)]
pub struct FederatedEndpointState {
    pub tag: OriginTag,
    /// The saved profile used on this server; `server_url` is the endpoint in use.
    pub session: JellyfinSession,
    pub local_url: Option<String>,
    pub remote_url: Option<String>,
    /// The signed-in server. Its health lives in `server_online` & co. on the state.
    pub is_primary: bool,
    pub is_online: bool,
    pub ping_ms: Option<u64>,
    pub version: Option<String>,
    pub last_error: Option<String>,
    pub is_admin: Option<bool>,
    /// Whether the server converts video for this account. `None`: not known.
    pub can_convert: Option<bool>,
    /// Whether this account may download files there. `None`: not known.
    pub can_download: Option<bool>,
    pub auth_failed: bool,
    last_probe: Option<Instant>,
    probe_in_flight: bool,
}

impl CrustyFinState {
    /// More than one server is being shown together.
    pub fn federation_active(&self) -> bool {
        self.federation_settings.enabled && self.federated_sessions.len() > 1
    }

    /// Show which server a card or version comes from.
    pub fn show_server_badges(&self) -> bool {
        self.federation_active()
    }

    fn origin_tag_for_session(&self, sess: &JellyfinSession) -> OriginTag {
        crate::library::origin_tag_for_session(&self.saved_servers, sess)
    }

    /// Only an explicitly linked account may supply this server’s credentials.
    fn member_profile(
        &self,
        member: &FederationMember,
    ) -> Option<(JellyfinServer, JellyfinSession)> {
        let srv = self
            .saved_servers
            .iter()
            .find(|s| s.id == member.server_id)?;
        let profile = linked_profile(&self.saved_profiles, srv, &member.user_id)?.clone();
        Some((srv.clone(), profile))
    }

    /// Bring `federated_sessions` in line with the signed-in profile and the Unified Library
    /// settings, keeping what is known about servers that stay.
    pub(super) fn rebuild_federation_pool(&mut self) {
        let Some(primary) = self.active_session.clone() else {
            self.federated_sessions.clear();
            self.federation_snapshots.clear();
            self.sync_downloads();
            return;
        };
        let mut previous: HashMap<String, FederatedEndpointState> = self
            .federated_sessions
            .drain(..)
            .map(|m| (m.tag.server_id.clone(), m))
            .collect();
        let primary_tag = self.origin_tag_for_session(&primary);
        let (pl, pr) = self.endpoints_for_session(&primary);
        let known = previous
            .get(&primary_tag.server_id)
            .filter(|m| m.session.user_id == primary.user_id);
        let can_convert = known.and_then(|m| m.can_convert);
        let can_download = known.and_then(|m| m.can_download);
        let mut pool = vec![FederatedEndpointState {
            tag: primary_tag.clone(),
            session: primary,
            local_url: pl,
            remote_url: pr,
            is_primary: true,
            is_online: self.server_online,
            ping_ms: self.server_ping_ms,
            version: self.server_version.clone(),
            last_error: None,
            is_admin: self.user_is_admin,
            can_convert,
            can_download,
            auth_failed: self.session_auth_failed,
            last_probe: None,
            probe_in_flight: false,
        }];
        previous.remove(&primary_tag.server_id);

        if self.federation_settings.enabled {
            let members = self.federation_settings.members.clone();
            for member in &members {
                let Some((srv, profile)) = self.member_profile(member) else {
                    continue;
                };
                if pool.iter().any(|m| m.tag.server_id == srv.id) {
                    continue;
                }
                let tag = OriginTag {
                    user_id: profile.user_id.clone(),
                    server_id: srv.id.clone(),
                    server_name: self.server_display_label(&srv),
                };
                let (l, r) = srv.normalized_endpoints();
                match previous.remove(&srv.id) {
                    // Same profile as before: keep its resolved address and health.
                    Some(mut kept)
                        if kept.session.user_id == profile.user_id
                            && kept.session.token == profile.token
                            && srv.matches_url(&kept.session.server_url) =>
                    {
                        kept.probe_in_flight = false;
                        kept.tag = tag;
                        kept.local_url = l;
                        kept.remote_url = r;
                        kept.is_primary = false;
                        pool.push(kept);
                    }
                    _ => pool.push(FederatedEndpointState {
                        tag,
                        session: profile,
                        local_url: l,
                        remote_url: r,
                        is_primary: false,
                        is_online: false,
                        ping_ms: srv.ping_ms,
                        version: srv.version.clone(),
                        last_error: None,
                        is_admin: None,
                        can_convert: None,
                        can_download: None,
                        auth_failed: false,
                        last_probe: None,
                        probe_in_flight: false,
                    }),
                }
            }
        }
        let keep: std::collections::HashSet<String> =
            pool.iter().map(|m| m.tag.server_id.clone()).collect();
        self.federation_snapshots.retain(|id, _| keep.contains(id));
        self.federated_sessions = pool;
        crate::ui::widgets::media_card::set_server_badges(self.show_server_badges());
    }

    /// The servers to ask, for a background task.
    pub fn pool_view(&self) -> PoolView {
        let members = self
            .federated_sessions
            .iter()
            .filter(|m| m.is_online && !m.auth_failed)
            .map(|m| (m.tag.clone(), m.session.clone()))
            .collect();
        PoolView::new(members, !self.server_online || self.session_auth_failed)
    }

    /// The signed-in profile on the server `origin` names (the primary for `None`).
    pub fn session_for_origin(&self, origin: Option<&str>) -> Option<JellyfinSession> {
        self.pool_view().get(origin).map(|(_, s)| s.clone())
    }

    /// The signed-in profile on the server `item` came from.
    pub fn session_for_item(&self, item: &MediaItem) -> Option<JellyfinSession> {
        self.session_for_origin(item.origin_server_id.as_deref())
            .filter(|s| {
                item.origin_user_id
                    .as_ref()
                    .is_none_or(|id| id == &s.user_id)
            })
    }

    pub fn is_admin_for(&self, origin: Option<&str>) -> Option<bool> {
        self.federated_sessions
            .iter()
            .find(|m| {
                origin
                    .filter(|s| !s.is_empty())
                    .map_or(m.is_primary, |id| m.tag.server_id == id)
            })
            .filter(|m| m.is_online && !m.auth_failed)?
            .is_admin
    }

    /// The names of the servers that don't convert video for this account.
    pub fn servers_not_converting(&self) -> Vec<String> {
        let members = self.federated_sessions.iter();
        let refuse = members.filter(|m| m.can_convert == Some(false));
        refuse.map(|m| m.tag.server_name.clone()).collect()
    }

    /// Whether the server `item` plays from converts video for this account, when known.
    pub fn can_convert_for(&self, item: &MediaItem) -> Option<bool> {
        let origin = item.origin_server_id.as_deref().filter(|s| !s.is_empty());
        let mut members = self.federated_sessions.iter();
        members
            .find(|m| origin.map_or(m.is_primary, |id| m.tag.server_id == id))?
            .can_convert
    }

    pub fn admin_session(&self, origin: Option<&str>) -> Option<JellyfinSession> {
        if self.is_admin_for(origin) != Some(true) {
            return None;
        }
        self.session_for_origin(origin)
    }

    /// Whether any server in the pool can be reached. The offline banner only shows when
    /// none can.
    pub fn any_server_online(&self) -> bool {
        self.server_online
            || self
                .federated_sessions
                .iter()
                .any(|m| !m.is_primary && m.is_online)
    }

    /// `(online, ping)` of a pool member, reading the primary's from the state.
    pub fn member_health(&self, m: &FederatedEndpointState) -> (bool, Option<u64>) {
        if m.is_primary {
            (self.server_online, self.server_ping_ms)
        } else {
            (m.is_online, m.ping_ms)
        }
    }

    /// Whether `server` is one of the Unified Library's other servers.
    pub fn is_federation_member(&self, server: &JellyfinServer) -> bool {
        self.federation_settings
            .members
            .iter()
            .any(|m| m.server_id == server.id)
    }

    /// Where an admin action on `item` goes: the version picked on its details page when that
    /// is another server's copy, else the item's own server. Returns `(server id, item id)`.
    pub fn admin_target(&self, item: &MediaItem) -> (Option<String>, String) {
        let picked = self
            .selected_media_for_details
            .as_ref()
            .filter(|d| d.same_card(item))
            .and(self.selected_source.as_ref())
            .and_then(|sid| item.media_sources.as_ref()?.iter().find(|s| s.matches(sid)));
        match picked {
            Some(src) if src.origin_server_id.is_some() => (
                src.origin_server_id.clone(),
                src.origin_item_id
                    .clone()
                    .unwrap_or_else(|| item.id.clone()),
            ),
            _ => (item.origin_server_id.clone(), item.id.clone()),
        }
    }

    /// The open details page is of `item`, and its version was picked by hand.
    pub fn is_version_picked(&self, item: &MediaItem) -> bool {
        let open = self.selected_media_for_details.as_ref();
        self.source_by_hand && open.is_some_and(|d| d.same_card(item))
    }

    /// Whether `item` shows as watched or how far it is: as all its copies say, or as the one
    /// picked by hand does.
    pub fn shown_state(&self, item: &MediaItem) -> CopyState {
        if !self.is_version_picked(item) {
            return item.copy_state();
        }
        let (origin, id) = self.admin_target(item);
        item.state_for(origin.as_deref(), &id)
    }

    /// `item` shows as watched, whatever the copy that plays says. One on the disk counts while
    /// its server hasn't heard of it.
    pub fn starts_over(&self, item: &MediaItem) -> bool {
        item.is_watched()
            && self.downloaded(item, None).is_none_or(|d| {
                let account = &d.account;
                self.is_reachable(account)
                    && !self.progress.knows_more(&account.server_id, &account.user_id, &d.item_id)
            })
    }

    /// The copy of `item` to play: the version picked (else the first), on its own server, with
    /// that server's ids. Other servers' versions are dropped from the copy, so the player only
    /// offers files on the server it streams from.
    pub fn playback_target(
        &self,
        item: &MediaItem,
        source_override: Option<&SourceKey>,
    ) -> Option<(MediaItem, JellyfinSession)> {
        self.pool_view().playback_target(item, source_override)
    }

    /// Every server's copy of the show `item` (an episode or the show itself) belongs to, as
    /// far as the loaded catalogs know.
    pub fn series_origins_for(&self, item: &MediaItem) -> Vec<FederatedItemRef> {
        let Some(series_id) = item.series_id.as_deref().filter(|s| !s.is_empty()) else {
            return federation::item_origins(item);
        };
        let known = self
            .selected_media_for_details
            .iter()
            .chain(self.shows_catalog.iter())
            .chain(self.library_items.values().flatten())
            .find(|m| {
                m.has_origin(item.origin_server_id.as_deref(), series_id)
                    && !m.merged_origins.is_empty()
            });
        match known {
            Some(series) => series.merged_origins.clone(),
            None => vec![FederatedItemRef {
                user_id: item.origin_user_id.clone(),
                state: Default::default(),
                server_id: item.origin_server_id.clone().unwrap_or_default(),
                server_name: item.origin_server_name.clone().unwrap_or_default(),
                item_id: series_id.to_string(),
                series_id: Some(series_id.to_string()),
                season_id: None,
            }],
        }
    }

    /// Load targets for every server in the pool, the primary first.
    pub(super) fn member_targets(&self) -> Vec<MemberTarget> {
        self.federated_sessions
            .iter()
            .map(|m| {
                let mut session = if m.is_primary {
                    self.active_session
                        .clone()
                        .unwrap_or_else(|| m.session.clone())
                } else {
                    m.session.clone()
                };
                if session.server_id.as_deref().is_none_or(str::is_empty)
                    && let Some(server) =
                        self.saved_servers.iter().find(|s| s.id == m.tag.server_id)
                {
                    session.server_id = self.cache.jellyfin_id(server).ok().flatten();
                }
                let (local_url, remote_url) = if m.is_primary {
                    self.endpoints_for_session(&session)
                } else {
                    (m.local_url.clone(), m.remote_url.clone())
                };
                let hidden = self
                    .next_up_hidden
                    .iter()
                    .filter(|h| h.server_id == m.tag.server_id && h.user_id == session.user_id)
                    .count();
                MemberTarget {
                    tag: m.tag.clone(),
                    session,
                    local_url,
                    remote_url,
                    next_up_limit: RESUME_LIMIT + hidden.min(RESUME_LIMIT * 2),
                    recent: RecentChoices::of(&self.home_prefs),
                }
            })
            .collect()
    }

    /// Publish each verified server as it becomes ready. Other servers may still be loading.
    /// `edits` is what [`Self::settled_edits`] told when `snap` was asked for.
    pub(super) fn apply_member_snapshot(
        &mut self,
        mut snap: MemberSnapshot,
        edits: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        let id = snap.tag.server_id.clone();
        let Some(m) = self
            .federated_sessions
            .iter_mut()
            .find(|m| m.tag.server_id == id)
        else {
            return;
        };
        if snap.auth_unauthorized {
            // What this account could see isn't shown at the next launch either.
            let _ = self.cache.forget_home(&id, &snap.tag.user_id);
        }
        if m.is_primary && snap.auth_unauthorized {
            // A confirmed rejection ends this profile's access. Network failures alone
            // leave independently authenticated servers available.
            self.content_generation = self.content_generation.wrapping_add(1);
            self.clear_server_session_content(cx);
            self.session_auth_failed = true;
            self.is_loading_content = false;
            self.active_modal = None;
            cx.notify();
            return;
        }
        let was_online = m.is_online;
        let was_signed_out = m.auth_failed;
        m.probe_in_flight = false;
        m.auth_failed = snap.auth_unauthorized;
        m.is_online = snap.ping.is_ok() && snap.views_err.is_none() && !m.auth_failed;
        m.is_admin = snap.is_admin;
        m.can_convert = snap.can_convert;
        m.can_download = snap.can_download;
        m.ping_ms = snap.ping.as_ref().ok().map(|(_, ms)| *ms);
        m.last_error = snap.views_err.clone();
        if let Ok((info, ms)) = &snap.ping {
            m.version = Some(info.version.clone());
            m.session.server_url = snap.loaded_url.clone();
            m.session.server_id = Some(info.id.clone());
            let _ = self
                .cache
                .update_server_ping(&snap.loaded_url, *ms, &info.version);
        }
        if m.is_primary {
            self.session_auth_failed = m.auth_failed;
            self.user_is_admin = m.is_admin;
            self.server_online = m.is_online;
            self.server_ping_ms = m.ping_ms;
            self.server_version = m.version.clone();
            self.content_load_failed = !m.is_online;
            if m.is_online
                && self.active_session.as_ref().is_some_and(|s| {
                    s.server_url != m.session.server_url || s.server_id != m.session.server_id
                })
            {
                self.active_session = Some(m.session.clone());
                let _ = self.cache.set_active_session(self.active_session.as_ref());
            }
        }
        let online = m.is_online;
        if !online {
            self.startup.given_up.insert(id.clone());
        }
        let auth_changed = was_signed_out != m.auth_failed;
        // Titles are only taken off the rows of a server that has answered before.
        let shown = self.federation_snapshots.get(&id).filter(|s| s.is_live());
        let outdated = online && edits != Some(self.row_edits) && shown.is_some();
        if let Some(shown) = shown.filter(|_| outdated) {
            snap.continue_watching = shown.continue_watching.clone();
            snap.next_up = shown.next_up.clone();
        }
        let name = m.tag.server_name.clone();
        let was_initializing = self.is_initializing;
        if online || !self.is_loading_content {
            self.is_initializing = false;
        }
        if snap.auth_unauthorized {
            self.federation_snapshots.remove(&id);
            self.hero_items
                .retain(|m| federation::item_origins(m).iter().all(|o| o.server_id != id));
            if !was_signed_out {
                self.show_toast(
                    trf("{} requires sign-in. Open Profiles to reconnect.", &[&name]),
                    true,
                    cx,
                );
            }
        } else if online {
            if release_watched_on(
                &mut self.next_up_hidden,
                &snap.tag.server_id,
                &snap.tag.user_id,
                &snap.next_up,
            ) {
                self.save_hidden_next_up();
            }
            self.send_waiting_progress(Some(&id), cx);
            self.look_at_downloads(&id);
            self.startup.unsaved.insert(id.clone());
            self.federation_snapshots.insert(id.clone(), snap);
        } else if was_online || self.is_loading_content || was_initializing {
            self.show_toast(trf("{} is unavailable", &[&name]), true, cx);
        }
        if !online && !was_online && !auth_changed {
            self.server_settled(cx);
            cx.notify();
            return;
        }
        self.rebuild_merged_content();
        if auth_changed {
            self.nav_back_stack.clear();
            self.nav_forward_stack.clear();
            self.context_menu = None;
        }
        if was_online != online || auth_changed {
            self.invalidate_scoped_views(cx);
        } else {
            self.add_copies_to_details(cx);
        }
        if outdated {
            self.reload_watching(Some(&id), cx);
        }
        self.server_settled(cx);
        cx.notify();
    }

    /// Build the Home rows, catalogs and library tabs from the servers' latest snapshots. With
    /// one server this is that server's lists as they came.
    pub(super) fn rebuild_merged_content(&mut self) {
        self.catalog_revision = self.catalog_revision.wrapping_add(1);
        super::forget_catalog_memos();
        let order: Vec<String> = self
            .federated_sessions
            .iter()
            .map(|m| m.tag.server_id.clone())
            .collect();
        let merged = merge_library(MergeInputs {
            order: &order,
            snapshots: &self.federation_snapshots,
            hidden_next_up: &self.next_up_hidden,
            combine_by_kind: self.federation_settings.enabled
                && self.federation_settings.combine_libraries_by_type,
            launch_seed: self.launch_seed,
        });
        self.library_views = merged.views;
        self.continue_watching = merged.continue_watching;
        self.next_up_shows = merged.next_up;
        self.recently_added = merged.recent;
        self.recently_added_movies = merged.recent_movies;
        self.recently_added_shows = merged.recent_shows;
        self.recent_libraries = merged.recent_libraries;
        self.movies_catalog = merged.movies;
        self.shows_catalog = merged.shows;
        self.youtube_catalog = merged.youtube;

        let had_hero = !self.hero_items.is_empty();
        if self.startup.restored_hero {
            // It doesn't reshuffle while someone is looking at it.
            let snapshots = &self.federation_snapshots;
            let (movies, shows) = (&self.movies_catalog, &self.shows_catalog);
            renew_spotlight(&mut self.hero_items, movies, shows, |server| {
                snapshots.get(server).is_some_and(|s| {
                    s.is_live() && !(s.movies.is_empty() && s.shows.is_empty())
                })
            });
            self.startup.restored_hero = !self.hero_items.is_empty();
        }
        if !self.startup.restored_hero {
            // It is picked from the libraries, so it waits for them.
            let too_early = self.is_loading_content
                && self.movies_catalog.is_empty()
                && self.shows_catalog.is_empty();
            self.hero_items = if too_early { Vec::new() } else { merged.hero };
        }
        if !had_hero && !self.hero_items.is_empty() {
            self.hero_index = 0;
            self.prev_hero_index = None;
            self.hero_elapsed_ms = 0;
            self.hero_hover_mask = 0;
            self.hero_hovered = false;
        } else if self.hero_index >= self.hero_items.len() {
            self.hero_index = 0;
        }
        if self
            .prev_hero_index
            .is_some_and(|p| p >= self.hero_items.len())
        {
            self.prev_hero_index = None;
        }
    }

    /// Check servers that are down, and reload a server's part of the library when it is back.
    /// Called from the connectivity monitor; `trouble` means a request just failed somewhere.
    pub(super) fn tick_federation_members(&mut self, trouble: bool, cx: &mut Context<Self>) {
        if !trouble
            && self
                .federated_sessions
                .iter()
                .all(|m| m.is_online || m.auth_failed)
        {
            return;
        }
        let epoch = self.load_epoch;
        let generation = self.content_generation;
        let edits = self.settled_edits();
        let targets = self.member_targets();
        for (m, target) in self.federated_sessions.iter_mut().zip(targets) {
            if m.probe_in_flight || m.auth_failed || (m.is_online && !trouble) {
                continue;
            }
            let gap = Duration::from_secs(if m.is_online { 5 } else { 10 });
            if m.last_probe.is_some_and(|t| t.elapsed() < gap) {
                continue;
            }
            m.probe_in_flight = true;
            m.last_probe = Some(Instant::now());
            let jf = self.jellyfin.clone();
            let id = m.tag.server_id.clone();
            let online = m.is_online;
            cx.spawn(async move |this: gpui::WeakEntity<Self>, cx| {
                let snapshot = crate::tokio_rt::run_tokio(async move {
                    if online
                        && let Ok((info, _)) = jf
                            .ping_server_with_timeout(
                                &target.session.server_url,
                                Duration::from_secs(4),
                            )
                            .await
                        && target
                            .session
                            .server_id
                            .as_deref()
                            .is_some_and(|s| s.eq_ignore_ascii_case(&info.id))
                    {
                        return None;
                    }
                    Some(load_member_snapshot(jf, target).await)
                })
                .await;
                let _ = this.update(cx, |state, cx| {
                    if state.content_generation != generation || state.load_epoch != epoch {
                        return;
                    }
                    if let Some(snap) = snapshot {
                        state.apply_member_snapshot(snap, edits, cx);
                    } else if let Some(m) = state
                        .federated_sessions
                        .iter_mut()
                        .find(|m| m.tag.server_id == id)
                    {
                        m.probe_in_flight = false;
                        state.send_waiting_progress(Some(&id), cx);
                    }
                });
            })
            .detach();
        }
    }

    /// Tell a server that answers what it hasn't heard of, and show it.
    pub(super) fn send_waiting_progress(&self, server: Option<&str>, cx: &mut Context<Self>) {
        let pool = self.pool_view();
        let Some((tag, session)) = pool.get(server) else {
            return;
        };
        let (id, session) = (tag.server_id.clone(), session.clone());
        if self.progress.waiting(&id, &session.user_id) == 0 {
            return;
        }
        let (progress, jf) = (self.progress.clone(), self.jellyfin.clone());
        let generation = self.content_generation;
        cx.spawn(async move |this: gpui::WeakEntity<Self>, cx| {
            let told = crate::tokio_rt::run_tokio(async move {
                progress.catch_up(&jf, &id, &session).await
            })
            .await;
            let _ = this.update(cx, |state, cx| {
                if state.progress.take_gone() {
                    let text = tr("Something you watched isn't on its server any more, so your place in it was dropped");
                    state.show_toast(text, false, cx);
                }
                if told && state.content_generation == generation {
                    state.reload_active_item_after_edit(cx);
                }
            });
        })
        .detach();
    }

    /// The server said it no longer accepts `token`: load its part of the library again, which
    /// asks for a new sign-in if that is so. A sign-in that was replaced meanwhile isn't checked.
    pub(super) fn recheck_member(&mut self, server_id: &str, token: &str, cx: &mut Context<Self>) {
        let mut targets = self.member_targets().into_iter();
        let Some(target) = targets.find(|t| t.tag.server_id == server_id && t.session.token == token)
        else {
            return;
        };
        let (epoch, generation) = (self.load_epoch, self.content_generation);
        let edits = self.settled_edits();
        let jf = self.jellyfin.clone();
        cx.spawn(async move |this: gpui::WeakEntity<Self>, cx| {
            let snapshot = crate::tokio_rt::run_tokio(load_member_snapshot(jf, target)).await;
            let _ = this.update(cx, |state, cx| {
                if state.content_generation == generation && state.load_epoch == epoch {
                    state.apply_member_snapshot(snapshot, edits, cx);
                }
            });
        })
        .detach();
    }

    fn primary_key(&self) -> Option<(String, String)> {
        let primary = self.active_session.as_ref()?;
        Some((
            self.origin_tag_for_session(primary).server_id,
            primary.user_id.clone(),
        ))
    }

    pub(super) fn read_profile_links(&mut self) {
        self.federation_settings = self
            .primary_key()
            .map(|(s, u)| self.cache.get_federation_settings(&s, &u))
            .unwrap_or_default();
        self.apply_copy_choice();
    }

    /// "Best quality only" counts while the Unified Library is on.
    pub(crate) fn apply_copy_choice(&self) {
        federation::set_best_copy_only(
            self.federation_settings.enabled && self.federation_settings.best_copy_only,
        );
    }

    pub fn linked_user(&self, server: &JellyfinServer) -> Option<&str> {
        self.federation_settings
            .members
            .iter()
            .find(|m| m.server_id == server.id)
            .map(|m| m.user_id.as_str())
    }

    fn commit_links(
        &mut self,
        settings: FederationSettings,
        reload: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((s, u)) = self.primary_key() else {
            return false;
        };
        if self
            .cache
            .set_federation_settings(&s, &u, &settings)
            .is_err()
        {
            self.show_toast(tr("Could not save Unified Library settings"), true, cx);
            return false;
        }
        self.federation_settings = settings;
        self.apply_copy_choice();
        if reload {
            self.reload_for_federation_change(cx);
        }
        cx.notify();
        true
    }

    pub fn set_federation_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.federation_settings.enabled != enabled {
            self.commit_links(
                FederationSettings {
                    enabled,
                    ..self.federation_settings.clone()
                },
                true,
                cx,
            );
        }
    }

    pub fn set_member_profile(
        &mut self,
        server: &JellyfinServer,
        user: Option<&str>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self
            .active_session
            .as_ref()
            .is_none_or(|s| server.matches_url(&s.server_url))
        {
            return false;
        }
        let mut settings = self.federation_settings.clone();
        settings.members.retain(|m| m.server_id != server.id);
        if let Some(uid) = user {
            if linked_profile(&self.saved_profiles, server, uid).is_none() {
                self.show_toast(tr("Sign in to this profile again"), true, cx);
                return false;
            }
            settings.members.push(FederationMember {
                server_id: server.id.clone(),
                server_url: normalize_server_url(&server.url),
                user_id: uid.to_owned(),
            });
        }
        self.commit_links(settings, self.federation_settings.enabled, cx)
    }

    /// Saved servers or profiles changed. The library reloads, dropping tasks that may still hold
    /// old credentials, only when that can change what it shows: the Unified Library is in use,
    /// or `signed_in_server_changed`. Adding or removing an unused server leaves Home alone.
    pub fn saved_accounts_changed(&mut self, signed_in_server_changed: bool, cx: &mut Context<Self>) {
        let unified = self.federation_active();
        self.persist_from_cache();
        self.read_profile_links();
        if unified || signed_in_server_changed {
            self.reload_for_federation_change(cx);
        } else {
            cx.notify();
        }
    }

    /// Save a profile just signed in to on another server and add that server to the Unified
    /// Library, staying signed in where the user is.
    pub fn add_unified_member_session(&mut self, session: JellyfinSession, cx: &mut Context<Self>) {
        let clean_url = normalize_server_url(&session.server_url);
        let mut sess = session;
        sess.server_url = clean_url.clone();
        let candidate = JellyfinServer {
            id: sess.server_id.clone().unwrap_or_else(|| clean_url.clone()),
            name: sess
                .server_name
                .clone()
                .unwrap_or_else(|| "Jellyfin Server".to_string()),
            url: clean_url.clone(),
            local_url: sess.local_url.clone(),
            remote_url: sess.remote_url.clone(),
            last_connected: Some(chrono::Utc::now().to_rfc3339()),
            last_user_id: Some(sess.user_id.clone()),
            last_username: Some(sess.username.clone()),
            ping_ms: None,
            version: None,
        };
        let Ok(saved) =
            self.cache
                .upsert_server_endpoints(&candidate, sess.server_id.as_deref(), true)
        else {
            self.show_toast(
                tr("Could not save this server. Check its identity and addresses."),
                true,
                cx,
            );
            return;
        };
        sess.server_name = Some(saved.name.clone());
        if self
            .cache
            .save_profile(
                &sess.server_url,
                &sess.user_id,
                &sess.username,
                &sess.token,
                sess.server_name.as_deref(),
                sess.server_id.as_deref(),
                sess.primary_image_tag.as_deref(),
            )
            .is_err()
        {
            self.show_toast(tr("Could not save this profile"), true, cx);
            return;
        }
        self.persist_from_cache();
        if self.set_member_profile(&saved, Some(&sess.user_id), cx) {
            self.show_toast(
                trf("Linked {} on {}", &[&sess.username, &saved.name]),
                false,
                cx,
            );
        }
    }

    pub fn set_federation_sync(
        &mut self,
        sync_watched: bool,
        sync_favorites: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        self.commit_links(
            FederationSettings {
                sync_watched,
                sync_favorites,
                ..self.federation_settings.clone()
            },
            false,
            cx,
        )
    }

    /// How the Unified Library combines: library tabs by kind or by name, and a title's copies
    /// as every version or the best only. The library reloads to show it.
    pub fn set_federation_combining(
        &mut self,
        by_type: bool,
        best_only: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let settings = FederationSettings {
            combine_libraries_by_type: by_type,
            best_copy_only: best_only,
            ..self.federation_settings.clone()
        };
        if settings == self.federation_settings {
            return true;
        }
        let reload = self.federation_settings.enabled;
        self.commit_links(settings, reload, cx)
    }

    fn reload_for_federation_change(&mut self, cx: &mut Context<Self>) {
        self.content_generation = self.content_generation.wrapping_add(1);
        self.clear_server_session_content(cx);
        self.active_view_id = "home".to_string();
        self.load_content(cx);
        cx.notify();
    }

    /// The label for the server line in the top bar: the signed-in server, or the Unified
    /// Library with how many servers answer.
    pub fn federation_label(&self) -> Option<String> {
        if !self.federation_active() {
            return None;
        }
        let total = self.federated_sessions.len();
        let online = self
            .federated_sessions
            .iter()
            .filter(|m| self.member_health(m).0)
            .count();
        Some(if online == total {
            trf("Unified · {} servers", &[&total])
        } else {
            trf("Unified · {} of {} online", &[&online, &total])
        })
    }
}

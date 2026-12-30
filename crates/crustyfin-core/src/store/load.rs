//! Loading the servers in stages, checking on the ones that are down, and noticing sign-ins that
//! have expired.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use reqwest::Url;

use super::{Epoch, Events, Health, Inner, ItemRef, LibraryStore, Member, State, StoreEvent};
use crate::federation::{self, OriginTag};
use crate::i18n::{tr, trf};
use crate::jellyfin::{JellyfinService, is_unauthorized, user_facing_error};
use crate::library::{
    CatalogLists, HomeLists, MemberErrorSink, MemberSnapshot, MemberTarget, MemberUnavailable,
    MergeInputs, RESUME_LIMIT, RecentChoices, SavedHome, ValidatedMember, build_hero_spotlight,
    endpoints_for_session, linked_profile, load_catalogs, load_home_snapshot, load_spotlight,
    merge_library, next_spotlight, origin_tag_for_session, renew_spotlight, server_display_label,
    validate_member,
};
use crate::models::{JellyfinSession, LibraryView, MediaItem, release_watched_on};

const TICK: Duration = Duration::from_secs(2);
/// How long to leave a server alone between checks: one that is down, one that answers but just
/// failed a request, and one that left a list out.
const OFFLINE_GAP: Duration = Duration::from_secs(10);
const TROUBLE_GAP: Duration = Duration::from_secs(5);
const INCOMPLETE_GAP: Duration = Duration::from_secs(30);
/// How much longer than its other lists Home waits for the titles of the spotlight.
const PICKS_GRACE: Duration = Duration::from_secs(2);
/// Home doesn't wait longer than this for what was watched earlier to be sent. It arrives all the
/// same.
const CATCH_UP_WAIT: Duration = Duration::from_secs(3);

impl LibraryStore {
    /// Load everything again, from every server being shown.
    pub fn refresh(&self) {
        let loads = self.update(|st, events| self.begin_load(st, events));
        self.run_loads(loads);
    }

    /// Line the servers up with the signed-in profile and mark them all as loading. Pass the
    /// result to [`Self::run_loads`] once the lock is released.
    pub(super) fn begin_load(
        &self,
        st: &mut State,
        events: &mut Events,
    ) -> Vec<(MemberTarget, Epoch)> {
        st.load_epoch += 1;
        self.rebuild_members(st);
        // A refresh picks a new spotlight; a stage of one doesn't. Until then the last one stays.
        st.new_spotlight = true;
        st.tabs.clear();
        st.seasons.clear();
        for page in &mut st.pages {
            page.loaded = None;
        }
        let at = st.epoch();
        let targets = st.members.iter().map(|m| (st.target(m), at)).collect();
        for m in &mut st.members {
            m.busy = true;
            m.home_pending = true;
            m.catalogs_pending = true;
        }
        events.push(StoreEvent::MemberStatus);
        targets
    }

    pub(super) fn run_loads(&self, loads: Vec<(MemberTarget, Epoch)>) {
        for (target, at) in loads {
            let store = self.clone();
            crate::tokio_rt::runtime().spawn(async move { store.load_member(target, at).await });
        }
    }

    /// Show Home as the servers last returned it, until they answer. Without the signed-in
    /// server's part there is nothing to show.
    pub(super) fn restore_home(&self, st: &mut State, events: &mut Events) {
        self.rebuild_members(st);
        let mut spotlights = Vec::new();
        for m in &st.members {
            let id = &m.tag.server_id;
            match self.0.cache.saved_home(id, &m.session.user_id) {
                Some(saved) => {
                    let (snapshot, picks) = saved.into_snapshot(&m.tag);
                    st.snapshots.insert(id.clone(), snapshot);
                    st.picks.insert(id.clone(), picks.clone());
                    spotlights.push(picks);
                }
                None if m.is_primary => return,
                None => {}
            }
        }
        if st.members.is_empty() {
            return;
        }
        st.lib.hero = federation::merge_spotlight(spotlights);
        self.rebuild(st, events);
        st.old_spotlight = !st.lib.hero.is_empty();
    }

    /// Keep what changed of Home for the next launch, away from the thread that asks.
    pub(super) fn save_homes_soon(&self) {
        if self.lock().unsaved.is_empty() {
            return;
        }
        let store = self.clone();
        crate::tokio_rt::runtime().spawn_blocking(move || store.save_homes());
    }

    pub(super) fn save_homes(&self) {
        let (turn, homes): (u64, Vec<(OriginTag, SavedHome)>) = {
            let mut st = self.lock();
            let unsaved = std::mem::take(&mut st.unsaved);
            let live = unsaved.iter().filter_map(|id| {
                let snap = st.snapshots.get(id).filter(|snap| snap.is_live())?;
                Some((
                    snap.tag.clone(),
                    SavedHome::of(snap, self.next_picks(&st, id)),
                ))
            });
            (self.0.cache.home_turn(), live.collect())
        };
        for (tag, home) in homes {
            let cache = &self.0.cache;
            if let Err(err) = cache.save_home(&tag.server_id, &tag.user_id, &home, turn) {
                log::warn!("Home wasn't saved: {err:#}");
            }
        }
    }

    fn next_picks(&self, st: &State, id: &str) -> Vec<MediaItem> {
        let picks = st.picks.get(id).map_or(&[][..], Vec::as_slice);
        next_spotlight(picks, &[], &[], self.0.launch_seed)
    }

    /// The title the next launch starts with, once that is known, so that its pictures can be
    /// fetched ahead.
    pub fn next_launch_title(&self) -> Option<MediaItem> {
        let st = self.lock();
        let primary = st.members.iter().find(|m| m.is_primary)?;
        if primary.health != Health::Online || primary.catalogs_pending {
            return None;
        }
        let picks = self.next_picks(&st, &primary.tag.server_id);
        picks.into_iter().next()
    }

    /// Tell a server that was just reached what it hasn't heard of. Returns whether there was
    /// something.
    pub(super) async fn catch_up(&self, server_id: &str, session: &JellyfinSession) -> bool {
        let Inner { progress, jf, .. } = &*self.0;
        let told = progress.catch_up(jf, server_id, session).await;
        self.tell_of_gone();
        told
    }

    /// Say when something was dropped because its server doesn't have it any more.
    pub(super) fn tell_of_gone(&self) {
        if self.0.progress.take_gone() {
            let text = tr(
                "Something you watched isn't on its server any more, so your place in it was dropped",
            );
            self.update(|_, events| events.push(StoreEvent::info(text)));
        }
    }

    async fn load_member(&self, target: MemberTarget, at: Epoch) {
        let id = target.tag.server_id.clone();
        let jf = &self.0.jf;
        let member = match validate_member(jf, target).await {
            Ok(member) => member,
            Err(MemberUnavailable::NeedsSignIn) => {
                self.update_at(at, |st, events| self.reject(st, &id, events));
                return;
            }
            Err(MemberUnavailable::Unreachable(err)) => {
                let reason = user_facing_error(&err);
                self.update_at(at, |st, events| self.went_offline(st, &id, reason, events));
                return;
            }
        };
        // First, so that Continue Watching already lists it.
        let mut telling = tokio::spawn({
            let (store, server, session) = (self.clone(), id.clone(), member.session.clone());
            async move { store.catch_up(&server, &session).await }
        });
        let told = tokio::time::timeout(CATCH_UP_WAIT, &mut telling).await;
        let mut picking = tokio::spawn({
            let (jf, member) = (jf.clone(), member.clone());
            async move { load_spotlight(&jf, &member).await }
        });
        let edits = self.lock().settled_edits();
        let home = load_home_snapshot(jf, &member).await;
        let picks = tokio::time::timeout(PICKS_GRACE, &mut picking).await;
        self.note_errors(&id, at.generation, home_errors(&home));
        let mut outdated = false;
        let youtube = self.update_at(at, |st, events| {
            // Titles are only taken off the rows of a server that has answered before.
            let answered = st.snapshots.get(&id).is_some_and(MemberSnapshot::is_live);
            outdated = answered && edits != Some(st.row_edits);
            if let Ok(Ok(Ok(picks))) = &picks {
                st.keep_picks(&id, picks, home.youtube.as_deref().unwrap_or_default());
            }
            self.home_arrived(st, &member, home, outdated, events)
        });
        let Some(Some(youtube)) = youtube else {
            return;
        };
        self.look_at_downloads(&id);
        if picks.is_err() {
            // They come too late for this spotlight. The next one takes them.
            let (store, id, youtube) = (self.clone(), id.clone(), youtube.clone());
            tokio::spawn(async move {
                if let Ok(Ok(picks)) = picking.await {
                    store.update_at(at, |st, _| st.keep_picks(&id, &picks, &youtube));
                }
            });
        }
        if told.is_err() {
            let (store, id) = (self.clone(), id.clone());
            tokio::spawn(async move {
                if telling.await.unwrap_or(false) {
                    store.reload_watching(&id, at).await;
                }
            });
        }
        let (catalogs, ()) = tokio::join!(load_catalogs(jf, &member, &youtube), async {
            if outdated {
                self.reload_watching(&id, at).await;
            }
        });
        self.note_errors(&id, at.generation, catalog_errors(&catalogs));
        self.update_at(at, |st, events| {
            self.catalogs_arrived(st, &id, catalogs, events)
        });
    }

    /// Returns the server's YouTube videos, which the catalogs leave out, or `None` when the
    /// server didn't list its libraries and so counts as offline. `outdated` says that Continue
    /// Watching was changed by hand since `home` was asked for.
    fn home_arrived(
        &self,
        st: &mut State,
        member: &ValidatedMember,
        home: HomeLists,
        outdated: bool,
        events: &mut Events,
    ) -> Option<Vec<MediaItem>> {
        let id = member.tag.server_id.as_str();
        let views = match home.views {
            Ok(views) => views,
            Err(err) => {
                self.went_offline(st, id, user_facing_error(&err), events);
                return None;
            }
        };
        let was_online = {
            let m = st.member_mut(id)?;
            let was_online = m.health == Health::Online;
            m.health = Health::Online;
            m.session = member.session.clone();
            m.session.server_id = Some(member.info.id.clone());
            m.is_admin = member.is_admin;
            m.can_convert = member.can_convert;
            m.can_download = member.can_download;
            m.ping_ms = Some(member.ping_ms);
            m.version = Some(member.info.version.clone());
            m.last_error = None;
            m.home_pending = false;
            m.catalogs_pending = true;
            m.incomplete = false;
            was_online
        };
        st.verified.insert(member.session.server_url.clone());
        self.addresses_changed(st);
        let _ = self.0.cache.update_server_ping(
            &member.session.server_url,
            member.ping_ms,
            &member.info.version,
        );
        self.remember_address(st, id);

        let mut snap = st
            .snapshots
            .remove(id)
            .unwrap_or_else(|| MemberSnapshot::empty(&member.tag));
        snap.tag = member.tag.clone();
        snap.loaded_url = member.session.server_url.clone();
        snap.is_admin = member.is_admin;
        snap.can_convert = member.can_convert;
        snap.can_download = member.can_download;
        snap.ping = Ok((member.info.clone(), member.ping_ms));
        snap.views = views;
        st.snapshots.insert(id.to_owned(), snap);
        let watching =
            outdated || self.watching_arrived(st, id, home.continue_watching, home.next_up);
        let snap = st.snapshots.get_mut(id)?;
        let complete = [
            watching,
            keep(&mut snap.recent, home.recent),
            keep(&mut snap.recent_movies, home.recent_movies),
            keep(&mut snap.recent_shows, home.recent_shows),
            keep(&mut snap.youtube, home.youtube),
            keep_rows(&mut snap.recent_libraries, home.recent_libraries),
        ]
        .into_iter()
        .all(|arrived| arrived);
        let youtube = snap.youtube.clone();
        if let Some(m) = st.member_mut(id) {
            m.incomplete = !complete;
        }
        if !was_online {
            // Tabs loaded without this server lack its titles.
            st.tabs.clear();
        }
        if std::mem::take(&mut st.new_spotlight) {
            st.lib.hero.clear();
            st.old_spotlight = false;
        }
        self.rebuild(st, events);
        events.push(StoreEvent::MemberStatus);
        Some(youtube)
    }

    /// Take in the rows that change with watching. Returns whether both arrived.
    pub(super) fn watching_arrived(
        &self,
        st: &mut State,
        id: &str,
        continue_watching: anyhow::Result<Vec<MediaItem>>,
        next_up: anyhow::Result<Vec<MediaItem>>,
    ) -> bool {
        let Some(snap) = st.snapshots.get_mut(id) else {
            return false;
        };
        let watching = keep(&mut snap.continue_watching, continue_watching);
        let next = keep(&mut snap.next_up, next_up);
        // A show taken off Next Up comes back with its next episode.
        let (server, user) = (&snap.tag.server_id, &snap.tag.user_id);
        if next && release_watched_on(&mut st.hidden, server, user, &snap.next_up) {
            let _ = self.0.cache.set_hidden_next_up(&st.hidden);
        }
        st.unsaved.insert(id.to_owned());
        watching && next
    }

    fn catalogs_arrived(
        &self,
        st: &mut State,
        id: &str,
        catalogs: CatalogLists,
        events: &mut Events,
    ) {
        let mut complete = true;
        if let Some(snap) = st.snapshots.get_mut(id) {
            complete =
                keep(&mut snap.movies, catalogs.movies) & keep(&mut snap.shows, catalogs.shows);
        }
        if let Some(m) = st.member_mut(id) {
            m.catalogs_pending = false;
            m.busy = false;
            m.incomplete |= !complete;
        }
        self.rebuild(st, events);
        events.push(StoreEvent::MemberStatus);
    }

    /// What it returned before stays on screen.
    fn went_offline(&self, st: &mut State, id: &str, reason: String, events: &mut Events) {
        let Some(m) = st.member_mut(id) else {
            return;
        };
        let news = m.health != Health::Offline || m.home_pending;
        m.settle();
        m.health = Health::Offline;
        m.ping_ms = None;
        m.last_error = Some(reason);
        if news {
            let name = m.tag.server_name.clone();
            events.push(StoreEvent::error(trf("{} is unavailable", &[&name])));
            self.addresses_changed(st);
        }
        events.push(StoreEvent::MemberStatus);
    }

    /// The server no longer accepts this sign-in. Without the signed-in server there is no
    /// library to show; another one just takes its titles with it.
    pub(super) fn reject(&self, st: &mut State, id: &str, events: &mut Events) {
        let Some(m) = st.member_mut(id) else {
            return;
        };
        if m.health == Health::NeedsSignIn {
            return;
        }
        m.settle();
        m.health = Health::NeedsSignIn;
        let name = m.tag.server_name.clone();
        // What this account could see isn't shown at the next launch either.
        let _ = self.0.cache.forget_home(&m.tag.server_id, &m.tag.user_id);
        if m.is_primary {
            st.expired = true;
            self.clear_content(st, events);
            events.push(StoreEvent::SessionExpired);
        } else {
            st.forget_server(id);
            self.addresses_changed(st);
            events.push(StoreEvent::error(trf(
                "{} requires sign-in. Open Profiles to reconnect.",
                &[&name],
            )));
            self.rebuild(st, events);
        }
        events.push(StoreEvent::MemberStatus);
    }

    /// Merge the servers' lists again.
    pub(super) fn rebuild(&self, st: &mut State, events: &mut Events) {
        let order: Vec<String> = st.members.iter().map(|m| m.tag.server_id.clone()).collect();
        let mut hero = std::mem::take(&mut st.lib.hero);
        st.lib = merge_library(MergeInputs {
            order: &order,
            snapshots: &st.snapshots,
            hidden_next_up: &st.hidden,
            combine_by_kind: st.links.enabled && st.links.combine_libraries_by_type,
            launch_seed: self.0.launch_seed,
        });
        if st.old_spotlight {
            renew_spotlight(&mut hero, &st.lib.movies, &st.lib.shows, |server| {
                st.members.iter().any(|m| {
                    m.tag.server_id == server
                        && m.health == Health::Online
                        && !m.catalogs_pending
                        && !m.incomplete
                })
            });
            st.old_spotlight = !hero.is_empty();
        }
        // The spotlight doesn't reshuffle while someone is looking at it.
        if !hero.is_empty() {
            st.lib.hero = hero;
        } else {
            let picks = order.iter().filter_map(|id| st.picks.get(id).cloned());
            let picks = federation::merge_catalog(picks.collect());
            let seed = self.0.launch_seed ^ st.load_epoch.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let picked = build_hero_spotlight(&picks, &[], &[], seed);
            if !picked.is_empty() {
                st.lib.hero = picked;
            }
        }
        st.revision += 1;
        events.push(StoreEvent::LibraryUpdated {
            revision: st.revision,
        });
    }

    /// Bring the servers in line with the signed-in profile and its Unified Library, keeping what
    /// is known about the ones that stay.
    fn rebuild_members(&self, st: &mut State) {
        let mut known = std::mem::take(&mut st.members);
        let Some(primary) = st.active.clone().filter(|_| !st.expired) else {
            st.snapshots.clear();
            st.picks.clear();
            self.addresses_changed(st);
            return;
        };
        let cache = &self.0.cache;
        st.recent =
            RecentChoices::of(&cache.get_user_home_prefs(&primary.server_url, &primary.user_id));
        let mut members = Vec::new();
        let tag = origin_tag_for_session(&st.servers, &primary);
        let endpoints = endpoints_for_session(&st.servers, &primary);
        members.push(Member::of(tag, primary, endpoints, true, &mut known));
        if st.links.enabled {
            for link in &st.links.members {
                let Some(server) = st.servers.iter().find(|s| s.id == link.server_id) else {
                    continue;
                };
                let Some(profile) = linked_profile(&st.profiles, server, &link.user_id) else {
                    continue;
                };
                if members.iter().any(|m| m.tag.server_id == server.id) {
                    continue;
                }
                let tag = OriginTag {
                    user_id: profile.user_id.clone(),
                    server_id: server.id.clone(),
                    server_name: server_display_label(&st.servers, server),
                };
                let endpoints = server.normalized_endpoints();
                members.push(Member::of(
                    tag,
                    profile.clone(),
                    endpoints,
                    false,
                    &mut known,
                ));
            }
        }
        for m in &mut members {
            if m.session.server_id.as_deref().is_none_or(str::is_empty)
                && let Some(server) = st.servers.iter().find(|s| s.id == m.tag.server_id)
            {
                m.session.server_id = self.0.cache.jellyfin_id(server).ok().flatten();
            }
        }
        let stays = |id: &String| members.iter().any(|m| &m.tag.server_id == id);
        st.snapshots.retain(|id, _| stays(id));
        st.picks.retain(|id, _| stays(id));
        st.members = members;
        self.addresses_changed(st);
    }

    /// The signed-in server answered at another of its addresses: start there next time.
    fn remember_address(&self, st: &mut State, id: &str) {
        let Some(m) = st.member(id).filter(|m| m.is_primary) else {
            return;
        };
        let session = m.session.clone();
        let changed = st.active.as_ref().is_some_and(|a| {
            a.server_url != session.server_url || a.server_id != session.server_id
        });
        if changed {
            let _ = self.0.cache.set_active_session(Some(&session));
            st.active = Some(session);
        }
    }

    /// Work out again which addresses get which header, and which the app may be sent on to. An
    /// address gets one once the server has answered there as itself: Home shows pictures before
    /// that, and on another network something else may be at a home address.
    pub(super) fn addresses_changed(&self, st: &State) {
        let mut headers = Vec::new();
        let mut bases = Vec::new();
        let signed_in = |m: &&Member| m.health != Health::NeedsSignIn;
        for m in st.members.iter().filter(signed_in) {
            let addresses = [
                Some(&m.session.server_url),
                m.local_url.as_ref(),
                m.remote_url.as_ref(),
            ];
            for address in addresses.into_iter().flatten() {
                let Ok(url) = Url::parse(address) else {
                    continue;
                };
                bases.push(url.clone());
                if st.verified.contains(address) && !headers.iter().any(|(known, _)| known == &url)
                {
                    let header = JellyfinService::authorization(address, Some(&m.session.token));
                    headers.push((url, header));
                }
            }
        }
        if let Some(policy) = &crate::platform().host_policy {
            policy.set_bases(bases);
        }
        *self.0.headers.write().unwrap_or_else(|e| e.into_inner()) = headers;
        self.relink(st);
    }

    /// Drop everything shown for the profile, and any work still running for it.
    pub(super) fn clear_content(&self, st: &mut State, events: &mut Events) {
        st.generation += 1;
        st.load_epoch += 1;
        st.members.clear();
        st.snapshots.clear();
        st.picks.clear();
        st.unsaved.clear();
        st.old_spotlight = false;
        st.lib = Default::default();
        st.tabs.clear();
        st.pages.clear();
        st.seasons.clear();
        st.people.clear();
        st.removal = None;
        // The next profile doesn't wait for this one's.
        st.row_writes = Default::default();
        st.confirming.clear();
        st.revision += 1;
        events.push(StoreEvent::LibraryUpdated {
            revision: st.revision,
        });
        self.addresses_changed(st);
    }

    pub(super) fn watch_servers(&self) {
        let store = self.weak();
        crate::tokio_rt::runtime().spawn(async move {
            let mut tick = tokio::time::interval(TICK);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                let Some(inner) = store.upgrade() else {
                    return;
                };
                if inner.foreground.load(Ordering::Acquire) {
                    let store = LibraryStore(inner);
                    store.check_servers(crate::http::take_network_trouble());
                    store.save_homes_soon();
                    store.relink(&store.lock());
                }
            }
        });
    }

    /// Check servers that are down or left something out, and load them again when they answer.
    /// `trouble` means some request just failed, so the ones thought to be up are asked too.
    pub(super) fn check_servers(&self, trouble: bool) {
        let checks: Vec<(MemberTarget, Epoch, bool)> = self.update(|st, _| {
            let at = st.epoch();
            let due: Vec<usize> = (0..st.members.len())
                .filter(|&i| st.members[i].is_due(trouble))
                .collect();
            due.into_iter()
                .map(|i| {
                    let target = st.target(&st.members[i]);
                    let m = &mut st.members[i];
                    let just_ask = m.health == Health::Online && !m.incomplete;
                    m.busy = true;
                    m.last_probe = Some(Instant::now());
                    (target, at, just_ask)
                })
                .collect()
        });
        for (target, at, just_ask) in checks {
            let store = self.clone();
            crate::tokio_rt::runtime().spawn(async move {
                if just_ask && store.still_answers(&target).await {
                    let id = target.tag.server_id;
                    if store.catch_up(&id, &target.session).await {
                        store.reload_watching(&id, at).await;
                    }
                    store.update_at(at, |st, _| {
                        if let Some(m) = st.member_mut(&id) {
                            m.busy = false;
                        }
                    });
                } else {
                    store.load_member(target, at).await;
                }
            });
        }
    }

    async fn still_answers(&self, target: &MemberTarget) -> bool {
        let session = &target.session;
        let ping = self
            .0
            .jf
            .ping_server_with_timeout(&session.server_url, Duration::from_secs(4));
        ping.await.is_ok_and(|(info, _)| {
            session
                .server_id
                .as_deref()
                .is_some_and(|id| id.eq_ignore_ascii_case(&info.id))
        })
    }

    /// Takes note of errors the pool leaves out of its answers.
    pub(super) fn sink(&self, generation: u64) -> MemberErrorSink {
        let store = self.weak();
        MemberErrorSink::new(move |server_id, err| {
            if let Some(inner) = store.upgrade() {
                LibraryStore(inner).note_errors(server_id, generation, [err]);
            }
        })
    }

    /// When a server refused a sign-in, ask it once more before acting on it: one request can be
    /// refused for its own reasons.
    pub(super) fn note_errors<'a>(
        &self,
        server_id: &str,
        generation: u64,
        errors: impl IntoIterator<Item = &'a anyhow::Error>,
    ) {
        if !errors.into_iter().any(is_unauthorized) {
            return;
        }
        let session = self.update_for(generation, |st, _| {
            let session = st.member(server_id)?.session.clone();
            st.confirming
                .insert(server_id.to_owned())
                .then_some(session)
        });
        let Some(Some(session)) = session else {
            return;
        };
        let store = self.clone();
        let id = server_id.to_owned();
        crate::tokio_rt::runtime().spawn(async move {
            let answer = store
                .0
                .jf
                .validate_session(&session.server_url, &session.token)
                .await;
            store.update_for(generation, |st, events| {
                st.confirming.remove(&id);
                // Only the server saying no counts; it may just be slow or restarting.
                if answer.is_ok_and(|user| user.is_none_or(|u| u.id != session.user_id)) {
                    store.reject(st, &id, events);
                }
            });
        });
    }

    /// Wait until every server with a copy of `item` has answered or been given up on. Returns
    /// whether the same profile is still signed in.
    pub(super) async fn copies_settled(&self, item: &ItemRef) -> bool {
        let mut servers = vec![item.server_id.clone()];
        let generation = {
            let st = self.lock();
            if let Some(card) = st.find(item) {
                let copies = federation::item_origins(card);
                servers.extend(copies.into_iter().map(|o| o.server_id));
            }
            st.generation
        };
        for server in servers {
            self.settled(&server).await;
        }
        self.lock().generation == generation
    }

    /// Wait until `server_id` has answered or been given up on, so a screen shown at launch
    /// doesn't fail for being early.
    pub(super) async fn settled(&self, server_id: &str) {
        self.any_settled(&[server_id.to_owned()]).await;
    }

    /// Like [`Self::settled`], for a screen that one of `servers` is enough for.
    pub(super) async fn any_settled(&self, servers: &[String]) {
        let mut changed = self.0.changed.subscribe();
        let connecting = || {
            let st = self.lock();
            let is = |health| {
                servers
                    .iter()
                    .any(|id| st.member(id).is_some_and(|m| m.health == health))
            };
            is(Health::Connecting) && !is(Health::Online)
        };
        while connecting() {
            if changed.changed().await.is_err() {
                return;
            }
        }
    }
}

impl State {
    pub(super) fn target(&self, m: &Member) -> MemberTarget {
        let hidden = self
            .hidden
            .iter()
            .filter(|h| h.server_id == m.tag.server_id && h.user_id == m.session.user_id)
            .count();
        let (local_url, remote_url) = self.addresses_to_try(
            &m.tag.server_id,
            (m.local_url.clone(), m.remote_url.clone()),
        );
        MemberTarget {
            tag: m.tag.clone(),
            session: m.session.clone(),
            local_url,
            remote_url,
            next_up_limit: RESUME_LIMIT + hidden.min(RESUME_LIMIT * 2),
            recent: self.recent,
        }
    }

    fn keep_picks(&mut self, id: &str, picks: &[MediaItem], youtube: &[MediaItem]) {
        let videos = |m: &&MediaItem| !youtube.iter().any(|v| v.id == m.id);
        let picks = picks.iter().filter(videos).cloned().collect();
        self.picks.insert(id.to_owned(), picks);
        self.unsaved.insert(id.to_owned());
    }

    /// Drop what a server returned.
    fn forget_server(&mut self, id: &str) {
        self.snapshots.remove(id);
        self.picks.remove(id);
        self.tabs.clear();
        self.pages.clear();
        self.seasons.clear();
        // Its titles may be in the spotlight.
        self.lib.hero.clear();
    }
}

impl Member {
    /// A server taking part, with what `known` says about it when the same profile was used.
    fn of(
        tag: OriginTag,
        session: crate::models::JellyfinSession,
        (local_url, remote_url): (Option<String>, Option<String>),
        is_primary: bool,
        known: &mut Vec<Member>,
    ) -> Self {
        let same = known.iter().position(|m| {
            m.tag.server_id == tag.server_id
                && m.session.user_id == session.user_id
                && m.session.token == session.token
        });
        match same.map(|i| known.swap_remove(i)) {
            Some(mut m) => {
                let in_use = Some(&m.session.server_url);
                if local_url.as_ref() != in_use && remote_url.as_ref() != in_use {
                    m.session = session;
                }
                Self {
                    tag,
                    local_url,
                    remote_url,
                    is_primary,
                    ..m
                }
            }
            None => Self {
                tag,
                session,
                is_primary,
                health: Health::Connecting,
                ping_ms: None,
                version: None,
                is_admin: None,
                can_convert: None,
                can_download: None,
                last_error: None,
                local_url,
                remote_url,
                home_pending: false,
                catalogs_pending: false,
                busy: false,
                incomplete: false,
                last_probe: None,
            },
        }
    }

    /// Nothing is on its way from it any more.
    fn settle(&mut self) {
        self.busy = false;
        self.home_pending = false;
        self.catalogs_pending = false;
    }

    fn is_due(&self, trouble: bool) -> bool {
        let gap = match self.health {
            _ if self.busy => return false,
            Health::NeedsSignIn => return false,
            Health::Online if trouble => TROUBLE_GAP,
            Health::Online if self.incomplete => INCOMPLETE_GAP,
            Health::Online => return false,
            Health::Connecting | Health::Offline => OFFLINE_GAP,
        };
        self.last_probe.is_none_or(|at| at.elapsed() >= gap)
    }
}

/// Take a list that arrived; keep the last good one otherwise. Returns whether it arrived.
fn keep<T>(list: &mut Vec<T>, arrived: anyhow::Result<Vec<T>>) -> bool {
    match arrived {
        Ok(items) => {
            *list = items;
            true
        }
        Err(err) => {
            log::warn!("Kept the last good list: {err:#}");
            false
        }
    }
}

/// The same for the rows of libraries. Those that aren't asked for any more go.
pub(super) fn keep_rows(
    rows: &mut Vec<(String, Vec<MediaItem>)>,
    arrived: Vec<(String, anyhow::Result<Vec<MediaItem>>)>,
) -> bool {
    let mut last = std::mem::take(rows);
    let mut complete = true;
    for (id, items) in arrived {
        let known = last.iter().position(|(of, _)| *of == id);
        let mut row = known.map_or((id, Vec::new()), |i| last.swap_remove(i));
        complete &= keep(&mut row.1, items);
        rows.push(row);
    }
    complete
}

fn home_errors(home: &HomeLists) -> impl Iterator<Item = &anyhow::Error> {
    let views: &anyhow::Result<Vec<LibraryView>> = &home.views;
    [
        &home.continue_watching,
        &home.next_up,
        &home.recent,
        &home.recent_movies,
        &home.recent_shows,
        &home.youtube,
    ]
    .into_iter()
    .chain(home.recent_libraries.iter().map(|(_, items)| items))
    .filter_map(|list| list.as_ref().err())
    .chain(views.as_ref().err())
}

fn catalog_errors(catalogs: &CatalogLists) -> impl Iterator<Item = &anyhow::Error> {
    [&catalogs.movies, &catalogs.shows]
        .into_iter()
        .filter_map(|list| list.as_ref().err())
}

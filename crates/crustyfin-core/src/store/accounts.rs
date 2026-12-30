//! Signing in and out, saved servers and profiles, and which of them the Unified Library shows.
//!
//! Functions that only touch what is saved are plain; they read and write the database, so call
//! them off the UI thread.

use std::collections::HashMap;
use std::time::Duration;

use anyhow::{Context as _, bail, ensure};

use super::{Health, LibraryStore, State, StoreEvent};
use crate::cache::{CacheManager, server_endpoint_id};
use crate::i18n::{tr, trf};
use crate::jellyfin::{JellyfinAuthResponse, QuickConnectState};
use crate::library::{linked_profile, origin_tag_for_session, server_display_label};
use crate::models::{
    FederationMember, FederationSettings, JellyfinPublicUser, JellyfinServer, JellyfinSession,
};
use crate::normalizer::{normalize_server_url, server_urls_equal, validate_dual_endpoints};

/// Quick Connect codes last about ten minutes on the server.
const QUICK_CONNECT_POLL: Duration = Duration::from_secs(3);
const QUICK_CONNECT_POLLS: usize = 200;

/// A Quick Connect code to show, and what finishing the sign-in needs.
#[derive(Debug, Clone)]
pub struct QuickConnect {
    pub code: String,
    secret: String,
    server_id: String,
    /// The address that gave the code, and that server's identity.
    url: String,
    instance: String,
}

/// A saved server as a list shows it.
#[derive(Debug, Clone)]
pub struct ServerRow {
    pub server: JellyfinServer,
    pub label: String,
    /// The signed-in profile is on this server.
    pub is_primary: bool,
    /// The profile linked for the Unified Library.
    pub linked_user: Option<String>,
    /// How it is doing, when it takes part.
    pub health: Option<Health>,
    /// The address in use, once it answered there.
    pub address: Option<String>,
    /// The address it was told to use; otherwise it is the first that answers.
    pub chosen_address: Option<String>,
}

fn address_key(server_id: &str) -> String {
    format!("server_address::{server_id}")
}

/// The addresses that were chosen for `servers`, by server id.
pub(crate) fn chosen_addresses(
    cache: &CacheManager,
    servers: &[JellyfinServer],
) -> HashMap<String, String> {
    servers
        .iter()
        .filter_map(|s| {
            let chosen = cache.get_setting(&address_key(&s.id)).ok().flatten()?;
            Some((s.id.clone(), chosen))
        })
        .collect()
}

/// A saved server's local and remote address, or just the one that was chosen of them.
pub(crate) fn saved_addresses(
    cache: &CacheManager,
    server: &JellyfinServer,
) -> (Option<String>, Option<String>) {
    let (local, remote) = server.normalized_endpoints();
    let chosen = chosen_addresses(cache, std::slice::from_ref(server)).remove(&server.id);
    let chosen = chosen.filter(|chosen| {
        let mut both = [&local, &remote].into_iter().flatten();
        both.any(|a| server_urls_equal(a, chosen))
    });
    match chosen {
        Some(chosen) => (None, Some(chosen)),
        None => (local, remote),
    }
}

/// The address where a saved server answers as itself, for a sign-in to be sent there. There is
/// none when it isn't known which server it was.
pub async fn verified_address(
    cache: &CacheManager,
    jf: &crate::jellyfin::JellyfinService,
    server: &JellyfinServer,
) -> Option<String> {
    let id = cache.jellyfin_id(server).ok().flatten()?;
    let (local, remote) = saved_addresses(cache, server);
    let found = jf.resolve_verified_endpoint(local.as_deref(), remote.as_deref(), Some(&id));
    Some(found.await.ok()?.url)
}

impl LibraryStore {
    pub fn servers(&self) -> Vec<ServerRow> {
        let st = self.lock();
        st.servers
            .iter()
            .map(|server| ServerRow {
                label: server_display_label(&st.servers, server),
                is_primary: st.is_signed_in_to(server),
                linked_user: st
                    .links
                    .members
                    .iter()
                    .find(|m| m.server_id == server.id)
                    .map(|m| m.user_id.clone()),
                health: st.member(&server.id).map(|m| m.health),
                address: st
                    .member(&server.id)
                    .filter(|m| m.health == Health::Online)
                    .map(|m| m.session.server_url.clone()),
                chosen_address: st
                    .chosen_address(&server.id, &server.normalized_endpoints())
                    .map(str::to_owned),
                server: server.clone(),
            })
            .collect()
    }

    /// Every saved profile. One without a token has to sign in again.
    pub fn profiles(&self) -> Vec<JellyfinSession> {
        self.lock().profiles.clone()
    }

    pub fn unified_library(&self) -> FederationSettings {
        self.lock().links.clone()
    }

    /// Check a server's addresses and save it. `other_address` is its remote address when
    /// `address` is on the local network, or the other way round.
    pub async fn add_server(
        &self,
        address: &str,
        other_address: &str,
        name: &str,
    ) -> anyhow::Result<JellyfinServer> {
        self.save_server(None, address, other_address, name).await
    }

    pub async fn edit_server(
        &self,
        server_id: &str,
        address: &str,
        other_address: &str,
        name: &str,
    ) -> anyhow::Result<JellyfinServer> {
        let server = self.server(server_id)?;
        self.save_server(Some(server), address, other_address, name)
            .await
    }

    async fn save_server(
        &self,
        existing: Option<JellyfinServer>,
        address: &str,
        other_address: &str,
        name: &str,
    ) -> anyhow::Result<JellyfinServer> {
        let (local, remote) =
            validate_dual_endpoints(address, other_address).map_err(anyhow::Error::msg)?;
        self.refuse_lookalike(existing.as_ref(), [local.as_deref(), remote.as_deref()])?;
        let cache = self.0.cache.clone();
        let expected = match &existing {
            Some(server) => cache.jellyfin_id(server)?,
            None => cache.expected_identity(local.as_deref(), remote.as_deref())?,
        };
        let found = self
            .0
            .jf
            .resolve_verified_endpoint(local.as_deref(), remote.as_deref(), expected.as_deref())
            .await?;
        let candidate = JellyfinServer {
            id: existing
                .as_ref()
                .map_or_else(|| server_endpoint_id(&found.url), |s| s.id.clone()),
            name: Some(name.trim())
                .filter(|n| !n.is_empty())
                .unwrap_or(&found.info.server_name)
                .to_owned(),
            url: found.url,
            local_url: local,
            remote_url: remote,
            last_connected: Some(chrono::Utc::now().to_rfc3339()),
            last_user_id: existing.as_ref().and_then(|s| s.last_user_id.clone()),
            last_username: existing.as_ref().and_then(|s| s.last_username.clone()),
            ping_ms: Some(found.ping_ms),
            version: Some(found.info.version.clone()),
        };
        let saved = match &existing {
            Some(server) => cache.update_server_by_id(&server.id, &candidate, &found.info.id),
            None => cache.upsert_server_endpoints(&candidate, Some(&found.info.id), false),
        }
        .context(tr(
            "Could not save this server. Check its identity and addresses.",
        ))?;
        let loads = self.update(|st, events| {
            let signed_in_here = existing.is_some_and(|s| st.is_signed_in_to(&s));
            if signed_in_here && let Some(session) = &mut st.active {
                session.server_url = saved.url.clone();
                session.server_name = Some(saved.name.clone());
                session.local_url = saved.local_url.clone();
                session.remote_url = saved.remote_url.clone();
                let _ = cache.set_active_session(Some(session));
            }
            self.accounts_changed(st, signed_in_here, events)
        });
        self.run_loads(loads);
        Ok(saved)
    }

    /// Use only this address of a server from now on, or with `None` the first that answers.
    pub fn choose_address(&self, server_id: &str, address: Option<&str>) -> anyhow::Result<()> {
        let server = self.server(server_id)?;
        let key = address_key(&server.id);
        match address {
            Some(address) => {
                ensure!(
                    server.matches_url(address),
                    tr("This server isn't saved any more")
                );
                self.0
                    .cache
                    .set_setting(&key, &normalize_server_url(address))
            }
            None => self.0.cache.delete_setting(&key),
        }
        .context(tr("Could not save this setting"))?;
        let takes_part = self.update(|st, events| {
            st.addresses = chosen_addresses(&self.0.cache, &st.servers);
            events.push(StoreEvent::MemberStatus);
            st.member(&server.id).is_some()
        });
        if takes_part {
            self.refresh();
        }
        Ok(())
    }

    /// Two addresses that differ only in the case of their path look like one server to the
    /// saved list but not to the server, so the header lookup couldn't tell them apart.
    fn refuse_lookalike(
        &self,
        editing: Option<&JellyfinServer>,
        addresses: [Option<&str>; 2],
    ) -> anyhow::Result<()> {
        let st = self.lock();
        for server in &st.servers {
            if editing.is_some_and(|e| e.id == server.id) {
                continue;
            }
            for (_, known) in server.endpoints_prioritized() {
                for address in addresses.into_iter().flatten() {
                    let path = |url: &str| {
                        reqwest::Url::parse(url).map(|u| u.path().trim_end_matches('/').to_owned())
                    };
                    ensure!(
                        !server_urls_equal(&known, address)
                            || path(&known).ok() == path(address).ok(),
                        trf(
                            "This address differs from {}'s only in upper and lower case",
                            &[&server.name],
                        )
                    );
                }
            }
        }
        Ok(())
    }

    /// Forget a server and every profile on it. Signs out when it is the signed-in one.
    pub fn remove_server(&self, server_id: &str) -> anyhow::Result<()> {
        let server = self.server(server_id)?;
        self.0
            .cache
            .remove_server(&server.id)
            .context(tr("Could not remove this server"))?;
        let _ = self.0.cache.delete_setting(&address_key(&server.id));
        self.0.progress.forget_server(&server.id);
        let loads = self.update(|st, events| {
            if st.is_signed_in_to(&server) {
                self.forget_active(st, events);
                Vec::new()
            } else {
                self.accounts_changed(st, false, events)
            }
        });
        self.run_loads(loads);
        Ok(())
    }

    /// The people a server lists on its own sign-in page.
    pub async fn public_users(&self, server_id: &str) -> anyhow::Result<Vec<JellyfinPublicUser>> {
        let (url, _) = self.reach(&self.server(server_id)?).await?;
        self.0.jf.get_public_users(&url).await
    }

    /// Sign in with a password. With `link`, the profile joins the Unified Library and the
    /// signed-in one stays; otherwise this becomes the signed-in profile.
    pub async fn sign_in(
        &self,
        server_id: &str,
        username: &str,
        password: &str,
        link: bool,
    ) -> anyhow::Result<()> {
        let generation = self.generation();
        let server = self.server(server_id)?;
        let (url, instance) = self.reach(&server).await?;
        let auth = self.0.jf.authenticate(&url, username, password).await?;
        self.signed_in(&server, url, &instance, auth, link, generation)
            .await
    }

    pub async fn quick_connect_start(&self, server_id: &str) -> anyhow::Result<QuickConnect> {
        let server = self.server(server_id)?;
        let (url, instance) = self.reach(&server).await?;
        let QuickConnectState { secret, code, .. } = self.0.jf.quick_connect_initiate(&url).await?;
        Ok(QuickConnect {
            code,
            secret,
            server_id: server.id,
            url,
            instance,
        })
    }

    /// Wait for the code to be approved, then sign in. Drop the future to give up.
    pub async fn quick_connect_finish(
        &self,
        request: &QuickConnect,
        link: bool,
    ) -> anyhow::Result<()> {
        let generation = self.generation();
        let server = self.server(&request.server_id)?;
        let jf = &self.0.jf;
        for _ in 0..QUICK_CONNECT_POLLS {
            let status = jf
                .quick_connect_status(&request.url, &request.secret)
                .await?;
            if status.authenticated {
                let auth = jf
                    .authenticate_with_quick_connect(&request.url, &request.secret)
                    .await?;
                return self
                    .signed_in(
                        &server,
                        request.url.clone(),
                        &request.instance,
                        auth,
                        link,
                        generation,
                    )
                    .await;
            }
            tokio::time::sleep(QUICK_CONNECT_POLL).await;
        }
        bail!(tr(
            "The Quick Connect code expired. Start again for a new one."
        ))
    }

    async fn signed_in(
        &self,
        server: &JellyfinServer,
        url: String,
        instance: &str,
        mut auth: JellyfinAuthResponse,
        link: bool,
        generation: u64,
    ) -> anyhow::Result<()> {
        auth.bind_server(instance)?;
        let (local_url, remote_url) = server.normalized_endpoints();
        let session = JellyfinSession {
            server_url: url,
            user_id: auth.user.id,
            username: auth.user.name,
            token: auth.access_token,
            server_name: Some(server.name.clone()),
            server_id: auth.server_id,
            primary_image_tag: auth.user.primary_image_tag,
            local_url,
            remote_url,
        };
        ensure!(self.generation() == generation, super::another_profile());
        let store = self.clone();
        let server = server.clone();
        tokio::task::spawn_blocking(move || {
            if link && !store.lock().is_signed_in_to(&server) && store.active_session().is_some() {
                let user = session.user_id.clone();
                store.save_profile(session)?;
                store.link_profile(&server.id, Some(&user))
            } else {
                store.activate(session)
            }
        })
        .await?
    }

    /// Save the server's addresses and the profile on it. Returns the session as saved.
    fn save_profile(&self, mut session: JellyfinSession) -> anyhow::Result<JellyfinSession> {
        let cache = &self.0.cache;
        session.server_url = normalize_server_url(&session.server_url);
        let server = JellyfinServer {
            id: session
                .server_id
                .clone()
                .unwrap_or_else(|| session.server_url.clone()),
            name: session
                .server_name
                .clone()
                .unwrap_or_else(|| tr("Jellyfin Server").to_owned()),
            url: session.server_url.clone(),
            local_url: session.local_url.clone(),
            remote_url: session.remote_url.clone(),
            last_connected: Some(chrono::Utc::now().to_rfc3339()),
            last_user_id: Some(session.user_id.clone()),
            last_username: Some(session.username.clone()),
            ping_ms: None,
            version: None,
        };
        let saved = cache
            .upsert_server_endpoints(&server, session.server_id.as_deref(), true)
            .context(tr(
                "Could not verify the saved server. Check its addresses.",
            ))?;
        session.server_name = Some(saved.name);
        session.local_url = saved.local_url;
        session.remote_url = saved.remote_url;
        cache
            .save_profile(
                &session.server_url,
                &session.user_id,
                &session.username,
                &session.token,
                session.server_name.as_deref(),
                session.server_id.as_deref(),
                session.primary_image_tag.as_deref(),
            )
            .context(tr("Could not save the signed-in profile"))?;
        self.update(|st, _| self.read_accounts(st));
        Ok(session)
    }

    /// Make `session` the signed-in profile and load its library.
    fn activate(&self, session: JellyfinSession) -> anyhow::Result<()> {
        let session = self.save_profile(session)?;
        self.0
            .cache
            .set_active_session(Some(&session))
            .context(tr("Could not save the signed-in profile"))?;
        let loads = self.update(|st, events| {
            self.clear_content(st, events);
            st.active = Some(session);
            st.expired = false;
            self.read_accounts(st);
            events.push(StoreEvent::AccountChanged);
            self.begin_load(st, events)
        });
        self.run_loads(loads);
        Ok(())
    }

    /// Switch to a saved profile.
    pub fn switch_profile(&self, server_id: &str, user_id: &str) -> anyhow::Result<()> {
        let server = self.server(server_id)?;
        let mut session = linked_profile(&self.profiles(), &server, user_id)
            .context(tr("Sign in to this profile again"))?
            .clone();
        (session.local_url, session.remote_url) = server.normalized_endpoints();
        self.activate(session)
    }

    /// Forget a saved profile that isn't the signed-in one. With `keep` what its server hasn't
    /// heard of waits until the same user signs in again.
    pub fn forget_profile(&self, server_id: &str, user_id: &str, keep: bool) -> anyhow::Result<()> {
        let server = self.server(server_id)?;
        let profiles = self.profiles();
        let profile = profiles
            .iter()
            .find(|p| p.user_id == user_id && server.matches_url(&p.server_url))
            .context(tr("This profile isn't saved any more"))?;
        self.0
            .cache
            .delete_profile(Some(&profile.server_url), user_id)
            .context(tr("Could not remove this profile"))?;
        if !keep {
            self.0.progress.forget_user(&server.id, user_id);
        }
        let loads = self.update(|st, events| self.accounts_changed(st, false, events));
        self.run_loads(loads);
        Ok(())
    }

    /// Sign out here and on the server, and forget the profile. `keep` is as for
    /// [`Self::forget_profile`].
    pub fn sign_out(&self, keep: bool) -> anyhow::Result<()> {
        let Some(session) = self.active_session() else {
            return Ok(());
        };
        let reachable = self
            .members()
            .iter()
            .any(|m| m.is_primary && m.health == Health::Online);
        if reachable {
            let (jf, session) = (self.0.jf.clone(), session.clone());
            crate::tokio_rt::runtime().spawn(async move {
                crate::reporter::wait_for_stops(&session.token).await;
                if let Err(err) = jf.logout_session(&session.server_url, &session.token).await {
                    log::warn!("The server kept the session: {err:#}");
                }
            });
        }
        let deleted = self
            .0
            .cache
            .delete_profile(Some(&session.server_url), &session.user_id);
        let server_id = origin_tag_for_session(&self.lock().servers, &session).server_id;
        if !keep {
            self.0.progress.forget_user(&server_id, &session.user_id);
        }
        self.update(|st, events| self.forget_active(st, events));
        deleted.context(tr("Could not remove the saved sign-in from this device"))
    }

    pub fn set_unified_library(&self, enabled: bool) -> anyhow::Result<()> {
        self.change_links(true, |links, _| {
            links.enabled = enabled;
            Ok(())
        })
    }

    /// Choose the profile that shows `server_id` in the Unified Library; `None` takes it out.
    pub fn link_profile(&self, server_id: &str, user_id: Option<&str>) -> anyhow::Result<()> {
        let server = self.server(server_id)?;
        let in_use = self.unified_library().enabled;
        self.change_links(in_use, |links, st| {
            ensure!(
                !st.is_signed_in_to(&server),
                tr("The signed-in server always takes part")
            );
            links.members.retain(|m| m.server_id != server.id);
            if let Some(user_id) = user_id {
                linked_profile(&st.profiles, &server, user_id)
                    .context(tr("Sign in to this profile again"))?;
                links.members.push(FederationMember {
                    server_id: server.id.clone(),
                    server_url: normalize_server_url(&server.url),
                    user_id: user_id.to_owned(),
                });
            }
            Ok(())
        })
    }

    /// Whether marks are copied to the other servers' copies of a title.
    pub fn set_sync(&self, watched: bool, favorites: bool) -> anyhow::Result<()> {
        self.change_links(false, |links, _| {
            links.sync_watched = watched;
            links.sync_favorites = favorites;
            Ok(())
        })
    }

    /// How the Unified Library puts titles together: all libraries of a kind in one tab, and only
    /// the best copy of each title.
    pub fn set_combining(&self, by_kind: bool, best_only: bool) -> anyhow::Result<()> {
        let in_use = self.unified_library().enabled;
        self.change_links(in_use, |links, _| {
            links.combine_libraries_by_type = by_kind;
            links.best_copy_only = best_only;
            Ok(())
        })
    }

    fn change_links(
        &self,
        reload: bool,
        change: impl FnOnce(&mut FederationSettings, &State) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let loads = self.update(|st, events| {
            let user = st
                .active
                .as_ref()
                .context(super::sign_in_first())?
                .user_id
                .clone();
            let mut links = st.links.clone();
            change(&mut links, st)?;
            if links == st.links {
                return Ok(Vec::new());
            }
            self.0
                .cache
                .set_federation_settings(&st.primary_id, &user, &links)
                .context(tr("Could not save Unified Library settings"))?;
            if someone_left(&st.links, &links) {
                events.push(StoreEvent::AccountChanged);
            }
            st.links = links;
            st.apply_copy_choice();
            anyhow::Ok(if reload {
                self.clear_content(st, events);
                self.begin_load(st, events)
            } else {
                Vec::new()
            })
        })?;
        self.run_loads(loads);
        Ok(())
    }

    /// Saved servers or profiles changed. The library reloads only when that can change what it
    /// shows, dropping work that may still hold old sign-ins.
    fn accounts_changed(
        &self,
        st: &mut State,
        signed_in_server_changed: bool,
        events: &mut Vec<StoreEvent>,
    ) -> Vec<(crate::library::MemberTarget, super::Epoch)> {
        let unified = st.members.len() > 1;
        let links = st.links.clone();
        self.read_accounts(st);
        events.push(StoreEvent::MemberStatus);
        if someone_left(&links, &st.links) {
            events.push(StoreEvent::AccountChanged);
        }
        if st.active.is_none() || !(unified || signed_in_server_changed) {
            return Vec::new();
        }
        self.clear_content(st, events);
        self.begin_load(st, events)
    }

    fn forget_active(&self, st: &mut State, events: &mut Vec<StoreEvent>) {
        if self.0.cache.set_active_session(None).is_err() {
            events.push(StoreEvent::error(tr(
                "Could not remove the saved sign-in from this device",
            )));
        }
        st.active = None;
        st.expired = false;
        self.clear_content(st, events);
        self.read_accounts(st);
        events.push(StoreEvent::AccountChanged);
    }

    pub(super) fn server(&self, server_id: &str) -> anyhow::Result<JellyfinServer> {
        self.lock()
            .servers
            .iter()
            .find(|s| s.id == server_id)
            .cloned()
            .context(tr("This server isn't saved any more"))
    }

    /// The address where `server` answers as itself, and its identity. A password is only sent
    /// after this.
    pub(super) async fn reach(&self, server: &JellyfinServer) -> anyhow::Result<(String, String)> {
        let (local, remote) = self
            .lock()
            .addresses_to_try(&server.id, server.normalized_endpoints());
        let expected = self
            .0
            .cache
            .jellyfin_id(server)
            .context(tr("Could not read the saved server identity"))?;
        let found = self
            .0
            .jf
            .resolve_verified_endpoint(local.as_deref(), remote.as_deref(), expected.as_deref())
            .await?;
        Ok((found.url, found.info.id))
    }
}

impl State {
    /// The address to use for a server, when one of the two it has was chosen.
    fn chosen_address(
        &self,
        server_id: &str,
        (local, remote): &(Option<String>, Option<String>),
    ) -> Option<&str> {
        let chosen = self.addresses.get(server_id)?;
        let mut both = [local, remote].into_iter().flatten();
        both.any(|a| server_urls_equal(a, chosen))
            .then_some(chosen.as_str())
    }

    /// A server's local and remote address, or just the chosen one. That goes second, where it is
    /// given more time to answer.
    pub(super) fn addresses_to_try(
        &self,
        server_id: &str,
        both: (Option<String>, Option<String>),
    ) -> (Option<String>, Option<String>) {
        match self.chosen_address(server_id, &both) {
            Some(chosen) => (None, Some(chosen.to_owned())),
            None => both,
        }
    }

    fn is_signed_in_to(&self, server: &JellyfinServer) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| server.matches_url(&a.server_url))
    }
}

/// Whether a linked profile doesn't take part any more. What still plays from it would go on with
/// the sign-in of the one that takes its place.
fn someone_left(before: &FederationSettings, after: &FederationSettings) -> bool {
    let who = |m: &FederationMember| (m.server_id.clone(), m.user_id.clone());
    let now: Vec<_> = after.members.iter().map(who).collect();
    before.members.iter().any(|m| !now.contains(&who(m)))
}

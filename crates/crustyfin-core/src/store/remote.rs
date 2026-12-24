//! Remote control. A TV lets the account's other devices control it; a phone finds those devices
//! and tells them what to do.

use anyhow::{Context as _, ensure};
use futures::future::join_all;

use super::play::{Choice, PlayRequest, Playback};
use super::{Health, ItemRef, LibraryStore, State, StoreEvent};
use crate::federation;
use crate::i18n::tr;
use crate::library::PoolView;
use crate::models::MediaItem;
use crate::playback::DeviceCaps;
pub use crate::remote::TitleAt;
use crate::remote::control::{self, DeviceSession};
use crate::remote::{
    self, LinkAddress, RemoteAction, RemoteCapabilities, RemoteCommand, RemoteEvent, RemoteTarget,
};

/// Another device of this account with CrustyFin open.
#[derive(Debug, Clone)]
pub struct RemoteDevice {
    pub id: String,
    pub name: String,
    /// One for each server that both are signed in to.
    pub sessions: Vec<DeviceSession>,
}

impl RemoteDevice {
    /// The session in which something plays; the one heard from last, if that is several.
    pub fn playing(&self) -> Option<&DeviceSession> {
        let playing = self.sessions.iter().filter(|s| s.playing.is_some());
        playing.max_by(|a, b| a.reported.cmp(&b.reported))
    }

    /// The session a title from `server_id` can be sent to.
    fn takes_from(&self, server_id: &str) -> Option<&DeviceSession> {
        let mut sessions = self.sessions.iter();
        sessions.find(|s| s.server_id == server_id && s.can_play)
    }
}

/// What the servers said about devices.
#[derive(Debug, Clone, Default)]
pub struct RemoteDevices {
    pub devices: Vec<RemoteDevice>,
    /// Some server didn't answer, so a device that isn't here may still be there.
    pub incomplete: bool,
}

/// Why a title can't be sent to a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// It isn't signed in to a server that has the title.
    NotOnItsServers,
    /// Another player is open there, or its own is missing.
    CantPlayNow,
}

/// What a device was asked to play, to recognise it once it does.
#[derive(Debug, Clone)]
pub struct SentTitle {
    pub server_id: String,
    pub session_id: String,
    pub item: MediaItem,
    pub source_id: String,
    pub start_secs: f64,
}

/// The TV being controlled.
impl LibraryStore {
    /// Let other devices control this one while the app is on screen and the setting is on.
    /// `on_command` is called from the network threads and must return at once; `on_ready` tells
    /// it that a server forgot what plays here, so it has to be told again.
    pub fn start_remote(
        &self,
        capabilities: RemoteCapabilities,
        on_command: impl Fn(RemoteCommand) + Send + Sync + 'static,
        on_ready: impl Fn(String) + Send + Sync + 'static,
    ) {
        let store = self.weak();
        let on_event = move |event| match event {
            RemoteEvent::Command(command) => on_command(command),
            RemoteEvent::Ready { server_id } => {
                on_ready(server_id);
                if let Some(inner) = store.upgrade() {
                    LibraryStore(inner).introduce_remote();
                }
            }
            RemoteEvent::StatusChanged => {
                if let Some(inner) = store.upgrade() {
                    LibraryStore(inner).update(|_, events| events.push(StoreEvent::MemberStatus));
                }
            }
            RemoteEvent::SignInRefused { server_id, token } => {
                if let Some(inner) = store.upgrade() {
                    LibraryStore(inner).refused(&server_id, &token);
                }
            }
        };
        let target = RemoteTarget::new(self.0.jf.clone(), capabilities, on_event);
        let _ = self.0.remote.set(target);
        self.relink(&self.lock());
    }

    /// Whether this device lets itself be controlled.
    pub fn remote_control(&self) -> bool {
        remote::enabled(&self.0.cache)
    }

    pub fn set_remote_control(&self, on: bool) -> anyhow::Result<()> {
        // Under the lock, so that a check of the servers can't link up again in between.
        let st = self.lock();
        remote::set_enabled(&self.0.cache, on)?;
        match self.0.remote.get() {
            Some(target) if !on => target.turn_off(),
            _ => self.relink(&st),
        }
        Ok(())
    }

    /// The names of the servers remote control doesn't get through to.
    pub fn remote_blocked(&self) -> Vec<String> {
        let blocked = self.0.remote.get().map(RemoteTarget::blocked);
        let st = self.lock();
        let names = blocked.into_iter().flatten().filter_map(|id| {
            let member = st.member(&id)?;
            Some(member.tag.server_name.clone())
        });
        names.collect()
    }

    /// Keep the links in line with who is signed in, the setting, and whether the app is shown.
    pub(super) fn relink(&self, st: &State) {
        let Some(target) = self.0.remote.get() else {
            return;
        };
        let on = self.0.foreground.load(std::sync::atomic::Ordering::Acquire)
            && remote::enabled(&self.0.cache);
        let online = st.members.iter().filter(|m| m.health == Health::Online);
        let wanted = online.filter(|_| on).map(|m| LinkAddress {
            server_id: m.tag.server_id.clone(),
            url: m.session.server_url.clone(),
            user_id: m.session.user_id.clone(),
            token: m.session.token.clone(),
        });
        target.set_servers(wanted.collect());
    }

    fn introduce_remote(&self) {
        if remote::introduce(&self.0.cache) {
            self.update(|_, events| {
                events.push(StoreEvent::info(tr(
                    "Your phone can now control CrustyFin here. You can turn this off in Settings.",
                )));
            });
        }
    }

    /// The server turned `token` down twice. It counts unless another one is used by now.
    fn refused(&self, server_id: &str, token: &str) {
        self.update(|st, events| {
            let same = |m: &super::Member| m.session.token == token;
            if st.member(server_id).is_some_and(same) {
                self.reject(st, server_id, events);
            }
        });
    }
}

/// Playing a title that no screen has opened.
impl LibraryStore {
    pub async fn play_by_id(&self, title: &TitleAt, caps: DeviceCaps) -> anyhow::Result<Playback> {
        let generation = self.generation();
        let pool = self.pool_at(generation)?;
        let (tag, session) = pool
            .get(Some(&title.server_id))
            .context(tr("The server this title is on isn't connected"))?;
        let mut found = title
            .fetch(&self.0.jf, tag, session)
            .await
            .inspect_err(|err| self.sink(generation).report(&title.server_id, err))?;
        // Its other copies are marked too when it has been watched.
        if let Some(known) = self.lock().find(&ItemRef::of(&found.item)) {
            found.item.merged_origins = known.merged_origins.clone();
        }
        let mut choice = self.choose_file(found.item, Some(&found.source), &pool)?;
        choice.start_secs = title.start_secs;
        self.open(choice, generation, found.tracks, caps).await
    }
}

/// The phone.
impl LibraryStore {
    /// The account's other devices with CrustyFin open.
    pub async fn remote_devices(&self) -> RemoteDevices {
        self.ask_for_devices(None, None).await
    }

    /// One device, on `server_id` or on every server.
    pub async fn remote_device(&self, device_id: &str, server_id: Option<&str>) -> RemoteDevices {
        self.ask_for_devices(Some(device_id), server_id).await
    }

    async fn ask_for_devices(
        &self,
        device_id: Option<&str>,
        server_id: Option<&str>,
    ) -> RemoteDevices {
        let (pool, generation) = self.pool();
        let asked = pool
            .members()
            .iter()
            .filter(|(tag, _)| server_id.is_none_or(|id| id == tag.server_id));
        let answers = join_all(asked.map(|(tag, session)| async move {
            let sessions = control::sessions(&self.0.jf, &tag.server_id, session, device_id).await;
            (tag, sessions)
        }))
        .await;
        let mut found = RemoteDevices::default();
        for (tag, sessions) in answers {
            let sessions = match sessions {
                Ok(sessions) => sessions,
                Err(err) => {
                    log::debug!("Couldn't ask {} for devices: {err:#}", tag.server_name);
                    self.sink(generation).report(&tag.server_id, &err);
                    found.incomplete = true;
                    continue;
                }
            };
            for mut session in sessions {
                if let Some(playing) = &mut session.playing {
                    federation::tag_item(&mut playing.item, tag);
                }
                let mut devices = found.devices.iter_mut();
                match devices.find(|d| d.id == session.device_id) {
                    Some(device) => device.sessions.push(session),
                    None => found.devices.push(RemoteDevice {
                        id: session.device_id.clone(),
                        name: session.device_name.clone(),
                        sessions: vec![session],
                    }),
                }
            }
        }
        found
    }

    /// Tell a device what to do. The server taking it doesn't mean that the device does it.
    pub async fn remote_send(
        &self,
        server_id: &str,
        session_id: &str,
        action: &RemoteAction,
    ) -> anyhow::Result<()> {
        let (pool, generation) = self.pool();
        let (_, session) = pool
            .get(Some(server_id))
            .context(tr("That server isn't connected"))?;
        control::send(&self.0.jf, session, session_id, action)
            .await
            .inspect_err(|err| self.sink(generation).report(server_id, err))
    }

    /// Why `item` can't be sent to `device`, if it can't.
    pub fn remote_refusal(&self, device: &RemoteDevice, item: &ItemRef) -> Option<Refusal> {
        let st = self.lock();
        let origins = match st.find(item) {
            Some(card) => federation::item_origins(st.full_card(card)),
            None => Vec::new(),
        };
        let on = |server: &str| {
            server == item.server_id || origins.iter().any(|copy| copy.server_id == server)
        };
        let mut shared = device
            .sessions
            .iter()
            .filter(|s| on(&s.server_id))
            .peekable();
        if shared.peek().is_none() {
            Some(Refusal::NotOnItsServers)
        } else if !shared.any(|s| s.can_play) {
            Some(Refusal::CantPlayNow)
        } else {
            None
        }
    }

    /// Play a title on `device` as it would play here: a show goes on with its next episode, and
    /// a film where it was left.
    pub async fn remote_play(
        &self,
        request: &PlayRequest,
        device: &RemoteDevice,
    ) -> anyhow::Result<SentTitle> {
        let pool = self.pool_on(device, request.generation)?;
        let mut request = request.clone();
        // A version that isn't on a server of the device makes way for the usual one.
        let there = |key: &crate::models::SourceKey| pool.get(key.server_id.as_deref()).is_some();
        request.source = request.source.filter(there);
        let choice = self.choose(&request, &pool).await?;
        self.send_title(choice, None, None, device).await
    }

    /// The servers a title can be sent to `device` from.
    fn pool_on(&self, device: &RemoteDevice, generation: u64) -> anyhow::Result<PoolView> {
        let pool = self.pool_at(generation)?;
        Ok(pool.only(|server| device.takes_from(server).is_some()))
    }

    async fn send_title(
        &self,
        choice: Choice,
        audio: Option<i32>,
        subtitle: Option<Option<i32>>,
        device: &RemoteDevice,
    ) -> anyhow::Result<SentTitle> {
        let there = device
            .takes_from(&choice.server_id)
            .context(tr("The server this title is on isn't connected"))?;
        let action = RemoteAction::Play {
            item_id: choice.item.id.clone(),
            start_secs: choice.start_secs,
            source_id: Some(choice.source.id.clone()),
            audio,
            subtitle,
        };
        self.remote_send(&there.server_id, &there.session_id, &action)
            .await?;
        Ok(SentTitle {
            server_id: there.server_id.clone(),
            session_id: there.session_id.clone(),
            item: choice.item,
            source_id: choice.source.id,
            start_secs: choice.start_secs,
        })
    }
}

impl Playback {
    /// Go on with this title on `device`, from `position_secs`: with the same file and tracks if
    /// the device is signed in to its server, else with another copy.
    pub async fn play_on(
        &self,
        device: &RemoteDevice,
        position_secs: f64,
    ) -> anyhow::Result<SentTitle> {
        let pool = self.store.pool_on(device, self.generation)?;
        ensure!(
            !pool.members().is_empty(),
            tr("The server this title is on isn't connected")
        );
        let same_server = pool.get(Some(&self.server_id)).is_some();
        let (card, source) = if same_server {
            (self.item.clone(), Some(self.source.key()))
        } else {
            let st = self.store.lock();
            (st.full_card(&self.card).clone(), None)
        };
        let mut choice = self.store.choose_file(card, source.as_ref(), &pool)?;
        choice.start_secs = position_secs;
        let now = self.tracks();
        let (audio, subtitle) = match same_server {
            true => (now.audio, Some(now.subtitle)),
            false => (None, None),
        };
        self.store.send_title(choice, audio, subtitle, device).await
    }
}

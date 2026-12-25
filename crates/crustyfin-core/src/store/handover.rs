//! Starting a title on another device, and moving what plays from one device to another. The
//! server taking a command doesn't mean that the device does it, and nobody says who caused a
//! change. So each step waits until the device is the way it should be.

use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context as _, ensure};
use tokio::sync::{Mutex, MutexGuard, watch};

use super::play::{Choice, PlayRequest, Playback};
use super::{ItemRef, LibraryStore, RemoteDevice, StoreEvent, TitleAt};
use crate::i18n::{tr, trf};
use crate::models::{MediaItem, SourceKey};
use crate::playback::DeviceCaps;
use crate::remote::RemoteAction;
use crate::remote::control::{DeviceSession, NowPlaying};

/// How long a device may take to pause or stop, and to start a title.
const ANSWER_LIMIT: Duration = Duration::from_millis(if cfg!(test) { 700 } else { 4_000 });
const START_LIMIT: Duration = Duration::from_millis(if cfg!(test) { 1_500 } else { 15_000 });
const ASK_EVERY: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 300 });

/// One title is handed over at a time.
#[derive(Default)]
pub(super) struct HandOvers {
    turn: Mutex<()>,
    /// The number of the newest one. Raising it calls off the others.
    newest: watch::Sender<u64>,
}

/// It lasts until the old device has stopped, so that this can't end what the next one starts.
struct Turn<'a> {
    order: u64,
    newest: watch::Receiver<u64>,
    _held: MutexGuard<'a, ()>,
}

impl HandOvers {
    fn call_off(&self) -> u64 {
        let mut order = 0;
        self.newest.send_modify(|newest| {
            *newest += 1;
            order = *newest;
        });
        order
    }

    /// Call off the ones before and wait for their end. `None`: this one was called off too.
    async fn turn(&self) -> Option<Turn<'_>> {
        let order = self.call_off();
        let held = self.turn.lock().await;
        let newest = self.newest.subscribe();
        let still = *newest.borrow() == order;
        still.then_some(Turn {
            order,
            newest,
            _held: held,
        })
    }
}

impl Turn<'_> {
    /// Do `work`. `None`: it was called off, and is dropped where it was.
    async fn unless_called_off<T>(&mut self, work: impl Future<Output = T>) -> Option<T> {
        let order = self.order;
        tokio::select! {
            biased;
            _ = self.newest.wait_for(|newest| *newest != order) => None,
            done = work => Some(done),
        }
    }
}

/// A title on its way to a device.
struct Outgoing {
    choice: Choice,
    audio: Option<i32>,
    subtitle: Option<Option<i32>>,
}

/// What a device was asked to play, to recognise it there and to take it back.
struct Sent {
    /// The device's session as it was before.
    before: DeviceSession,
    item_id: String,
}

fn plays<'a>(session: Option<&'a DeviceSession>, item_id: &str) -> Option<&'a NowPlaying> {
    let playing = session?.playing.as_ref()?;
    (playing.item.id == item_id).then_some(playing)
}

/// Each of these answers `false` when it was called off.
impl LibraryStore {
    /// Call off the title that is on its way to another device. That device stops, and the one it
    /// was taken from stays paused.
    pub fn call_off_hand_over(&self) {
        self.0.hand_overs.call_off();
    }

    /// Play a title on a device as it would play here: a show goes on with its next episode, and
    /// a film where it was left. It is done once it plays there.
    pub async fn remote_play(
        &self,
        request: &PlayRequest,
        device_id: &str,
    ) -> anyhow::Result<bool> {
        let Some(mut turn) = self.0.hand_overs.turn().await else {
            return Ok(false);
        };
        let sent = OnceLock::new();
        let work = async {
            let device = self.device_there(device_id).await?;
            ensure!(
                self.remote_refusal(&device, &request.item).is_none(),
                cannot(&device)
            );
            let pool = self.pool_at(request.generation)?;
            let pool = pool.only(|server| device.takes_from(server).is_some());
            let mut request = request.clone();
            // A version that isn't on a server of the device makes way for the usual one.
            let there = |key: &SourceKey| pool.get(key.server_id.as_deref()).is_some();
            request.source = request.source.filter(there);
            let title = Outgoing {
                choice: self.choose(&request, &pool).await?,
                audio: None,
                subtitle: None,
            };
            self.start_on(&device, title, &sent).await
        };
        match turn.unless_called_off(work).await {
            Some(started) => started.map(|()| true),
            None => {
                self.take_back(sent.get(), true).await;
                Ok(false)
            }
        }
    }

    /// Go on with what plays on one device on another, from the same spot. The old one stops only
    /// once the new one plays; until then it is paused.
    pub async fn remote_move(&self, from: &str, to: &str) -> anyhow::Result<bool> {
        let Some(mut turn) = self.0.hand_overs.turn().await else {
            return Ok(false);
        };
        let sent = OnceLock::new();
        let work = async {
            let generation = self.generation();
            let (from, to) = tokio::try_join!(self.device_there(from), self.device_there(to))?;
            let (at, title) = playing_there(&from)?;
            // Looked up first: when it can't play there, nothing is paused.
            let mut title = self.title_for(&title, &to, generation).await?;
            let paused = self.pause_there(&from, &at, &title_id(&at)).await?;
            title.choice.start_secs = paused.position_secs;
            self.start_on(&to, title, &sent).await?;
            Ok((from, at))
        };
        self.end_move(turn.unless_called_off(work).await, &sent)
            .await
    }

    /// Go on here with what plays on a device. `None`: it was called off.
    pub async fn remote_take(
        &self,
        from: &str,
        caps: DeviceCaps,
    ) -> anyhow::Result<Option<Playback>> {
        let Some(mut turn) = self.0.hand_overs.turn().await else {
            return Ok(None);
        };
        let work = async {
            let from = self.device_there(from).await?;
            let (at, mut title) = playing_there(&from)?;
            let paused = self.pause_there(&from, &at, &title.item_id).await?;
            title.start_secs = paused.position_secs;
            let playback = self.play_by_id(&title, caps).await?;
            anyhow::Ok((from, at, playback))
        };
        let Some(done) = turn.unless_called_off(work).await else {
            return Ok(None);
        };
        let (from, at, playback) = done?;
        self.stop_there(&from, &at).await;
        Ok(Some(playback))
    }

    /// The old device stops when the new one plays. Otherwise the new one gives the title back.
    async fn end_move(
        &self,
        ended: Option<anyhow::Result<(RemoteDevice, DeviceSession)>>,
        sent: &OnceLock<Sent>,
    ) -> anyhow::Result<bool> {
        match ended {
            Some(Ok((from, at))) => {
                self.stop_there(&from, &at).await;
                Ok(true)
            }
            Some(Err(err)) => {
                self.take_back(sent.get(), false).await;
                Err(err)
            }
            None => {
                self.take_back(sent.get(), true).await;
                Ok(false)
            }
        }
    }

    async fn device_there(&self, id: &str) -> anyhow::Result<RemoteDevice> {
        let found = self.remote_device(id, None).await;
        let device = found.devices.into_iter().next();
        device.context(tr("That device can't be reached right now"))
    }

    /// What plays on another device, as `to` can go on with it.
    async fn title_for(
        &self,
        title: &TitleAt,
        to: &RemoteDevice,
        generation: u64,
    ) -> anyhow::Result<Outgoing> {
        let (item, source) = {
            let pool = self.pool_at(generation)?;
            let (tag, session) = pool
                .get(Some(&title.server_id))
                .context(tr("The server this title is on isn't connected"))?;
            let found = title.fetch(&self.0.jf, tag, session).await?;
            (found.item, found.source)
        };
        let card = {
            let st = self.lock();
            let known = st.find(&ItemRef::of(&item)).unwrap_or(&item);
            st.full_card(known).clone()
        };
        let choice = self.copy_for(to, generation, (item, source), card)?;
        Ok(match choice.server_id == title.server_id {
            true => Outgoing {
                choice,
                audio: title.audio,
                subtitle: title.subtitle,
            },
            false => Outgoing {
                choice,
                audio: None,
                subtitle: None,
            },
        })
    }

    /// The same file when `device` is signed in to its server, else another copy of the title.
    fn copy_for(
        &self,
        device: &RemoteDevice,
        generation: u64,
        same: (MediaItem, SourceKey),
        card: MediaItem,
    ) -> anyhow::Result<Choice> {
        let pool = self.pool_at(generation)?;
        let pool = pool.only(|server| device.takes_from(server).is_some());
        let (item, source) = same;
        match pool.get(source.server_id.as_deref()).is_some() {
            true => self.choose_file(item, Some(&source), &pool),
            false => self.choose_file(card, None, &pool),
        }
        .with_context(|| cannot(device))
    }

    /// Send a title and wait until it plays there. `sent` holds it from the moment it may arrive.
    async fn start_on(
        &self,
        device: &RemoteDevice,
        title: Outgoing,
        sent: &OnceLock<Sent>,
    ) -> anyhow::Result<()> {
        let choice = title.choice;
        let (item_id, start) = (choice.item.id, choice.start_secs);
        let there = device.takes_from(&choice.server_id);
        let before = there.with_context(|| cannot(device))?.clone();
        let action = RemoteAction::Play {
            item_id: item_id.clone(),
            start_secs: start,
            source_id: Some(choice.source.id),
            audio: title.audio,
            subtitle: title.subtitle,
        };
        let _ = sent.set(Sent {
            before: before.clone(),
            item_id: item_id.clone(),
        });
        self.remote_send(&before.server_id, &before.session_id, &action)
            .await?;
        // The same title at another spot isn't the one that was sent.
        let again = plays(Some(&before), &item_id).is_some();
        let started = self.until(&before, START_LIMIT, |now| {
            let at = plays(now, &item_id)?.position_secs;
            let new = now.is_some_and(|s| s.reported != before.reported);
            let near = (start - 15.0..start + 30.0).contains(&at);
            (!again || new && near).then_some(())
        });
        let started = started.await;
        started.with_context(|| trf("{} didn't start it", &[&device.name]))
    }

    /// Pause what plays there, and say where it stands.
    async fn pause_there(
        &self,
        device: &RemoteDevice,
        at: &DeviceSession,
        item_id: &str,
    ) -> anyhow::Result<NowPlaying> {
        self.remote_send(&at.server_id, &at.session_id, &RemoteAction::Pause)
            .await?;
        let answer = self.until(at, ANSWER_LIMIT, |now| match plays(now, item_id) {
            Some(playing) => playing.paused.then(|| Some(playing.clone())),
            None => Some(None),
        });
        match answer.await {
            Some(Some(paused)) => Ok(paused),
            Some(None) => anyhow::bail!(tr("Something else is playing there by now")),
            None => anyhow::bail!(no_answer(device)),
        }
    }

    /// Stop the old device, unless someone went on with the title there, or with another one.
    async fn stop_there(&self, device: &RemoteDevice, at: &DeviceSession) {
        let item_id = title_id(at);
        let waits = self.until(at, ANSWER_LIMIT, |now| {
            Some(plays(now, &item_id).is_some_and(|p| p.paused))
        });
        let stopped = match waits.await {
            Some(false) => return,
            Some(true) => {
                let stop = self.remote_send(&at.server_id, &at.session_id, &RemoteAction::Stop);
                let gone = |now: Option<&DeviceSession>| plays(now, &item_id).is_none();
                stop.await.is_ok()
                    && self
                        .until(at, ANSWER_LIMIT, |now| gone(now).then_some(()))
                        .await
                        .is_some()
            }
            None => false,
        };
        if !stopped {
            let message = no_answer(device);
            self.update(|_, events| events.push(StoreEvent::error(message)));
        }
    }

    /// The title isn't wanted on the new device any more. When nobody called it off, that device
    /// may just not have taken it, and still show someone the title it had before.
    async fn take_back(&self, sent: Option<&Sent>, called_off: bool) {
        let Some(Sent { before, item_id }) = sent else {
            return;
        };
        let another = |s: &DeviceSession| s.playing.as_ref().is_some_and(|p| p.item.id != *item_id);
        if !called_off {
            let now = self.until(before, ANSWER_LIMIT, |now| Some(now.is_some_and(another)));
            if now.await.unwrap_or(another(before)) {
                return;
            }
        }
        let stop = self.remote_send(&before.server_id, &before.session_id, &RemoteAction::Stop);
        if let Err(err) = stop.await {
            log::debug!("Couldn't take a title back: {err:#}");
        }
    }

    /// Ask how a device is doing until `settled` has an answer. It is given `None` when the
    /// device is gone. The result is `None` when `limit` has passed.
    async fn until<T>(
        &self,
        at: &DeviceSession,
        limit: Duration,
        settled: impl Fn(Option<&DeviceSession>) -> Option<T>,
    ) -> Option<T> {
        let asking = async {
            loop {
                let found = self.remote_device(&at.device_id, Some(&at.server_id));
                let found = found.await;
                // A server that doesn't answer says nothing about the device.
                if !found.incomplete {
                    let mut sessions = found.devices.iter().flat_map(|d| &d.sessions);
                    let session = sessions.find(|s| s.session_id == at.session_id);
                    if let Some(answer) = settled(session) {
                        return answer;
                    }
                }
                tokio::time::sleep(ASK_EVERY).await;
            }
        };
        tokio::time::timeout(limit, asking).await.ok()
    }
}

impl Playback {
    /// Go on with this title on a device, from `position_secs`. Pause it here first, and stop it
    /// once this is done. `false`: it was called off.
    pub async fn hand_over(&self, device_id: &str, position_secs: f64) -> anyhow::Result<bool> {
        let store = &self.store;
        let Some(mut turn) = store.0.hand_overs.turn().await else {
            return Ok(false);
        };
        let sent = OnceLock::new();
        let work = async {
            let device = store.device_there(device_id).await?;
            let card = store.lock().full_card(&self.card).clone();
            let same = (self.item.clone(), self.source.key());
            let mut choice = store.copy_for(&device, self.generation, same, card)?;
            choice.start_secs = position_secs;
            let now = self.tracks();
            let same_server = choice.server_id == self.server_id;
            let title = Outgoing {
                choice,
                audio: now.audio.filter(|_| same_server),
                subtitle: same_server.then_some(now.subtitle),
            };
            store.start_on(&device, title, &sent).await
        };
        match turn.unless_called_off(work).await {
            Some(Ok(())) => Ok(true),
            Some(Err(err)) => {
                store.take_back(sent.get(), false).await;
                Err(err)
            }
            None => {
                store.take_back(sent.get(), true).await;
                Ok(false)
            }
        }
    }
}

fn cannot(device: &RemoteDevice) -> String {
    trf("{} can't play it right now", &[&device.name])
}

fn no_answer(device: &RemoteDevice) -> String {
    trf("{} didn't respond", &[&device.name])
}

fn title_id(at: &DeviceSession) -> String {
    let playing = at.playing.as_ref();
    playing.map(|p| p.item.id.clone()).unwrap_or_default()
}

/// The title a device plays, with its file, tracks and position.
fn playing_there(device: &RemoteDevice) -> anyhow::Result<(DeviceSession, TitleAt)> {
    let at = device.playing();
    let at = at.context(tr("Nothing is playing there any more"))?.clone();
    let playing = at.playing.as_ref().expect("it is the one that plays");
    let title = TitleAt {
        server_id: at.server_id.clone(),
        item_id: playing.item.id.clone(),
        start_secs: playing.position_secs,
        source_id: playing.source_id.clone(),
        audio: playing.audio,
        // -1 stands for off.
        subtitle: playing.subtitle.map(|i| (i >= 0).then_some(i)),
    };
    Ok((at, title))
}

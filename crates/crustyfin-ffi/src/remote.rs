//! The phone as a remote: the account's other devices, what they play, telling them what to do,
//! and moving a title from one to another.

use std::sync::Arc;

use crustyfin_core::remote::{RemoteAction, control};
use crustyfin_core::store::{self, PlayRequest, Refusal, TitleAt};

use crate::play::{subtitle, tracks};
use crate::{
    CrustyCore, DeviceCaps, ItemKey, PlayTrack, Playback, Result, VersionKey, finish, run,
};

/// Where to send what a device should do.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RemoteSession {
    pub server_id: String,
    pub session_id: String,
}

/// What another device plays.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct RemotePlaying {
    pub session: RemoteSession,
    pub item: ItemKey,
    pub version: Option<String>,
    pub title: String,
    /// The show and number of an episode, or a film's year.
    pub subtitle: String,
    /// The show's for an episode.
    pub poster: Option<String>,
    pub is_episode: bool,
    pub is_channel: bool,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub paused: bool,
    pub muted: bool,
    /// 0 to 100. `None` when it can't be changed from here.
    pub volume: Option<i32>,
    pub audio: Option<i32>,
    /// -1: off. `None`: the device doesn't say.
    pub subtitles: Option<i32>,
    pub can_seek: bool,
    pub can_fullscreen: bool,
    /// False while it plays in another player.
    pub controllable: bool,
    /// Another one after each report from the device.
    pub reported: String,
}

/// Why a title can't be played on a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RemoteRefusal {
    /// It isn't signed in to a server that has the title.
    NotOnItsServers,
    /// Another player is open there, or its own is missing.
    CantPlayNow,
}

/// Another device of this account with CrustyFin open.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct RemoteDevice {
    pub id: String,
    pub name: String,
    pub playing: Option<RemotePlaying>,
    /// Why the title that was asked about can't be played there, if it can't.
    pub refusal: Option<RemoteRefusal>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct RemoteDevices {
    /// By name.
    pub devices: Vec<RemoteDevice>,
    /// Some server didn't answer, so a device that isn't here may still be there.
    pub incomplete: bool,
}

/// What a device can be told.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum RemoteCommand {
    Resume,
    Pause,
    Stop,
    Next,
    SkipBack,
    SkipForward,
    SeekTo {
        secs: f64,
    },
    Volume {
        percent: f64,
    },
    Mute {
        on: bool,
    },
    Audio {
        index: i32,
    },
    /// `None` turns them off.
    Subtitles {
        index: Option<i32>,
    },
    ToggleFullscreen,
}

impl From<RemoteCommand> for RemoteAction {
    fn from(command: RemoteCommand) -> Self {
        match command {
            RemoteCommand::Resume => Self::Resume,
            RemoteCommand::Pause => Self::Pause,
            RemoteCommand::Stop => Self::Stop,
            RemoteCommand::Next => Self::Next,
            RemoteCommand::SkipBack => Self::SkipBack,
            RemoteCommand::SkipForward => Self::SkipForward,
            RemoteCommand::SeekTo { secs } => Self::SeekTo(secs),
            RemoteCommand::Volume { percent } => Self::Volume(percent),
            RemoteCommand::Mute { on } => Self::Mute(Some(on)),
            RemoteCommand::Audio { index } => Self::Audio(index),
            RemoteCommand::Subtitles { index } => Self::Subtitle(index),
            RemoteCommand::ToggleFullscreen => Self::ToggleFullscreen,
        }
    }
}

/// The tracks of the version a device plays.
#[derive(Debug, Clone, uniffi::Record)]
pub struct RemoteTracks {
    pub audio: Vec<PlayTrack>,
    pub subtitles: Vec<PlayTrack>,
}

fn playing(session: &control::DeviceSession) -> Option<RemotePlaying> {
    let now = session.playing.as_ref()?;
    let is = |kind: &str| {
        let actual = now.item.media_type.as_deref();
        actual.is_some_and(|t| t.eq_ignore_ascii_case(kind))
    };
    Some(RemotePlaying {
        session: RemoteSession {
            server_id: session.server_id.clone(),
            session_id: session.session_id.clone(),
        },
        item: store::ItemRef::of(&now.item).into(),
        version: now.source_id.clone(),
        title: now.item.title.clone(),
        subtitle: subtitle(&now.item),
        poster: Some(now.poster_url.clone()).filter(|url| !url.is_empty()),
        is_episode: is("Episode"),
        is_channel: is("TvChannel"),
        position_secs: now.position_secs,
        duration_secs: now.item.total_duration_seconds.unwrap_or(0) as f64,
        paused: now.paused,
        muted: now.muted,
        volume: now.volume.filter(|_| session.volume),
        audio: now.audio,
        subtitles: now.subtitle,
        can_seek: now.can_seek,
        can_fullscreen: session.fullscreen,
        controllable: session.can_play,
        reported: session.reported.clone(),
    })
}

fn devices(
    found: store::RemoteDevices,
    refusal: impl Fn(&store::RemoteDevice) -> Option<Refusal>,
) -> RemoteDevices {
    let device = |device: &store::RemoteDevice| RemoteDevice {
        refusal: refusal(device).map(|why| match why {
            Refusal::NotOnItsServers => RemoteRefusal::NotOnItsServers,
            Refusal::CantPlayNow => RemoteRefusal::CantPlayNow,
        }),
        id: device.id.clone(),
        name: device.name.clone(),
        playing: device.playing().and_then(playing),
    };
    let mut devices: Vec<_> = found.devices.iter().map(device).collect();
    devices.sort_by_cached_key(|d| (d.name.to_lowercase(), d.id.clone()));
    RemoteDevices {
        devices,
        incomplete: found.incomplete,
    }
}

#[uniffi::export]
impl CrustyCore {
    /// The account's other devices with CrustyFin open, and whether they can play `item`.
    pub async fn remote_devices(&self, item: Option<ItemKey>) -> Result<RemoteDevices> {
        let store = self.store.clone();
        run(async move {
            let item = item.map(store::ItemRef::from);
            let found = store.remote_devices().await;
            Ok(devices(found, |device| {
                store.remote_refusal(device, item.as_ref()?)
            }))
        })
        .await
    }

    /// How one device is doing, on `server_id` or on every server. None in the list: it is gone.
    pub async fn remote_device(
        &self,
        id: String,
        server_id: Option<String>,
    ) -> Result<RemoteDevices> {
        let store = self.store.clone();
        run(async move {
            let found = store.remote_device(&id, server_id.as_deref()).await;
            Ok(devices(found, |_| None))
        })
        .await
    }

    /// Tell a device what to do. That this works only means that the server passed it on.
    pub async fn remote_send(&self, to: RemoteSession, command: RemoteCommand) -> Result<()> {
        let store = self.store.clone();
        finish(async move {
            let RemoteSession {
                server_id,
                session_id,
            } = to;
            store
                .remote_send(&server_id, &session_id, &command.into())
                .await
        })
        .await
    }

    pub async fn remote_tracks(
        &self,
        item: ItemKey,
        version: Option<String>,
    ) -> Result<RemoteTracks> {
        let store = self.store.clone();
        run(async move {
            let title = TitleAt {
                server_id: item.server_id,
                item_id: item.item_id,
                start_secs: 0.0,
                source_id: version,
                audio: None,
                subtitle: None,
            };
            let streams = store.remote_tracks(&title).await?;
            Ok(RemoteTracks {
                audio: tracks(&streams, "Audio"),
                subtitles: tracks(&streams, "Subtitle"),
            })
        })
        .await
    }

    /// Play a title on a device, as [`Self::play`] would here. It is done once it plays there;
    /// `false` when it was called off.
    pub async fn remote_play(
        &self,
        item: ItemKey,
        version: Option<VersionKey>,
        page: Option<u64>,
        device_id: String,
    ) -> Result<bool> {
        let store = self.store.clone();
        finish(async move {
            let request = PlayRequest {
                item: item.into(),
                source: version.map(Into::into),
                generation: page.unwrap_or_else(|| store.generation()),
                from_start: false,
            };
            store.remote_play(&request, &device_id).await
        })
        .await
    }

    /// Go on with what plays on one device on another.
    pub async fn remote_move(&self, from: String, to: String) -> Result<bool> {
        let store = self.store.clone();
        finish(async move { store.remote_move(&from, &to).await }).await
    }

    /// Go on here with what plays on a device. `None` when it was called off.
    pub async fn remote_take(
        &self,
        from: String,
        device: DeviceCaps,
    ) -> Result<Option<Arc<Playback>>> {
        let store = self.store.clone();
        run(async move {
            let playing = store.remote_take(&from, device.into()).await?;
            Ok(playing.map(|playing| Playback::new(store, playing)))
        })
        .await
    }

    /// A device is done with `item`: show here how far it got there.
    pub async fn remote_ended(&self, item: ItemKey) -> Result<()> {
        let store = self.store.clone();
        run(async move {
            store.remote_ended(&item.into()).await;
            Ok(())
        })
        .await
    }

    /// Call off the title that is on its way to another device.
    pub fn call_off_hand_over(&self) {
        self.store.call_off_hand_over();
    }
}

#[uniffi::export]
impl Playback {
    /// Go on with this title on a device, from `position_secs`. Pause it before, and stop it once
    /// this is done.
    pub async fn hand_over(&self, device_id: String, position_secs: f64) -> Result<bool> {
        let playing = self.playing();
        finish(async move { playing.hand_over(&device_id, position_secs).await }).await
    }
}

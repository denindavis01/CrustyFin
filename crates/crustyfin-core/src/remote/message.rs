//! What the server's socket messages ask for. No I/O.

use serde::Deserialize;
use serde_json::Value;

use super::ticks_to_secs;

/// How far one press of a volume button goes, in percent.
const VOLUME_STEP: f64 = 5.0;

/// What a remote asks the player to do.
#[derive(Debug, Clone, PartialEq)]
pub enum RemoteAction {
    Play {
        item_id: String,
        start_secs: f64,
        source_id: Option<String>,
        /// `None`: as this device prefers.
        audio: Option<i32>,
        /// `Some(None)`: off.
        subtitle: Option<Option<i32>>,
    },
    Resume,
    Pause,
    PlayPause,
    Stop,
    Next,
    Previous,
    SeekTo(f64),
    SkipBack,
    SkipForward,
    /// 0 to 100.
    Volume(f64),
    VolumeBy(f64),
    /// `None`: the other way round.
    Mute(Option<bool>),
    Audio(i32),
    Subtitle(Option<i32>),
    ToggleFullscreen,
}

#[derive(Debug, PartialEq)]
pub(super) enum Message {
    Action(RemoteAction),
    /// Sent for another account, or without one.
    NotOurs,
    /// Something this app doesn't do.
    Ignored,
}

#[derive(Deserialize)]
struct Kind {
    #[serde(rename = "MessageType")]
    kind: String,
}

/// Reads one message for the account `user_id`. The server also lets administrators control
/// other people's devices; those commands are [`Message::NotOurs`].
pub(super) fn read(text: &str, user_id: &str) -> Message {
    // Other kinds can be large, and nothing here needs what is in them.
    let Ok(Kind { kind }) = serde_json::from_str::<Kind>(text) else {
        return Message::Ignored;
    };
    let read: fn(&Value) -> Option<RemoteAction> = match kind.as_str() {
        "Play" => play,
        "Playstate" => playstate,
        "GeneralCommand" => general,
        _ => return Message::Ignored,
    };
    let Ok(message) = serde_json::from_str::<Value>(text) else {
        return Message::Ignored;
    };
    let data = &message["Data"];
    let sender = data["ControllingUserId"].as_str().and_then(guid);
    if sender.is_none() || sender != guid(user_id) {
        return Message::NotOurs;
    }
    let Some(action) = read(data) else {
        log::debug!("Ignored a {kind} command this app doesn't know");
        return Message::Ignored;
    };
    Message::Action(action)
}

fn play(data: &Value) -> Option<RemoteAction> {
    if data["PlayCommand"].as_str() != Some("PlayNow") {
        return None;
    }
    let index = int(&data["StartIndex"])
        .and_then(|i| usize::try_from(i).ok())
        .unwrap_or(0);
    let item_id = data["ItemIds"].as_array()?.get(index)?.as_str()?;
    Some(RemoteAction::Play {
        item_id: guid(item_id)?,
        start_secs: ticks_to_secs(int(&data["StartPositionTicks"]).unwrap_or(0)),
        source_id: data["MediaSourceId"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        audio: index_of(&data["AudioStreamIndex"]).flatten(),
        subtitle: index_of(&data["SubtitleStreamIndex"]),
    })
}

fn playstate(data: &Value) -> Option<RemoteAction> {
    Some(match data["Command"].as_str()? {
        "Unpause" => RemoteAction::Resume,
        "Pause" => RemoteAction::Pause,
        "PlayPause" => RemoteAction::PlayPause,
        "Stop" => RemoteAction::Stop,
        "NextTrack" => RemoteAction::Next,
        "PreviousTrack" => RemoteAction::Previous,
        "Seek" => RemoteAction::SeekTo(ticks_to_secs(int(&data["SeekPositionTicks"])?)),
        "Rewind" => RemoteAction::SkipBack,
        "FastForward" => RemoteAction::SkipForward,
        _ => return None,
    })
}

fn general(data: &Value) -> Option<RemoteAction> {
    let arguments = &data["Arguments"];
    Some(match data["Name"].as_str()? {
        "SetVolume" => RemoteAction::Volume(int(&arguments["Volume"])?.clamp(0, 100) as f64),
        "VolumeUp" => RemoteAction::VolumeBy(VOLUME_STEP),
        "VolumeDown" => RemoteAction::VolumeBy(-VOLUME_STEP),
        "Mute" => RemoteAction::Mute(Some(true)),
        "Unmute" => RemoteAction::Mute(Some(false)),
        "ToggleMute" => RemoteAction::Mute(None),
        "SetAudioStreamIndex" => RemoteAction::Audio(index_of(&arguments["Index"])??),
        "SetSubtitleStreamIndex" => RemoteAction::Subtitle(index_of(&arguments["Index"])?),
        "ToggleFullscreen" => RemoteAction::ToggleFullscreen,
        _ => return None,
    })
}

/// A track. The inner `None` is the server's -1: no track.
fn index_of(value: &Value) -> Option<Option<i32>> {
    let index = i32::try_from(int(value)?).ok()?;
    Some((index >= 0).then_some(index))
}

/// Arguments come as text, everything else as numbers.
fn int(value: &Value) -> Option<i64> {
    match value {
        Value::String(text) => text.trim().parse().ok(),
        other => other.as_i64(),
    }
}

/// The one way of writing an id that can go into a request's path. `None` when it isn't an id.
pub(super) fn guid(text: &str) -> Option<String> {
    let id = without_dashes(text);
    (id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())).then_some(id)
}

/// Servers write ids with and without dashes.
pub(super) fn without_dashes(id: &str) -> String {
    id.replace('-', "").to_ascii_lowercase()
}

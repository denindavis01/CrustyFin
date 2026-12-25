//! The phone's side: which devices can be controlled, what they play, and telling them what to
//! do. It asks when it needs to know, so there is no connection to look after.

use serde_json::{Value, json};

use super::message::without_dashes;
use super::{RemoteAction, ticks_to_secs};
use crate::jellyfin::JellyfinService;
use crate::models::{JellyfinSession, MediaItem};
use crate::normalizer::{build_image_url, client_device_id, normalize_jellyfin_item};

/// A device as one server sees it.
#[derive(Debug, Clone)]
pub struct DeviceSession {
    /// The id the server is saved under.
    pub server_id: String,
    pub session_id: String,
    pub device_id: String,
    pub device_name: String,
    /// It takes films now. Not while another player is open there, or without its own player.
    pub can_play: bool,
    pub volume: bool,
    pub fullscreen: bool,
    pub playing: Option<NowPlaying>,
    /// When it last said something about playing. It only means something compared to an earlier
    /// one from the same server.
    pub reported: String,
}

/// What a device plays.
#[derive(Debug, Clone)]
pub struct NowPlaying {
    pub item: MediaItem,
    /// The show's for an episode, so it stays the same when the next one begins.
    pub poster_url: String,
    pub source_id: Option<String>,
    pub position_secs: f64,
    pub paused: bool,
    pub muted: bool,
    /// 0 to 100, when the device says.
    pub volume: Option<i32>,
    pub audio: Option<i32>,
    /// -1: off. `None`: the device doesn't say.
    pub subtitle: Option<i32>,
    pub can_seek: bool,
}

/// This account's other CrustyFin devices on one server, or only `device_id`.
pub async fn sessions(
    jf: &JellyfinService,
    server_id: &str,
    at: &JellyfinSession,
    device_id: Option<&str>,
) -> anyhow::Result<Vec<DeviceSession>> {
    let answer = jf
        .controllable_sessions(&at.server_url, &at.user_id, device_id, &at.token)
        .await?;
    let this = client_device_id(&at.server_url);
    let devices = answer
        .iter()
        .filter_map(|session| read_session(session, server_id, at))
        .filter(|session| session.device_id != this)
        .filter(|session| device_id.is_none_or(|id| id == session.device_id))
        .collect();
    Ok(devices)
}

fn read_session(session: &Value, server_id: &str, at: &JellyfinSession) -> Option<DeviceSession> {
    let text = |key: &str| {
        session[key]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    // An administrator is shown everyone's devices, and this server's other apps too.
    if without_dashes(&text("UserId")?) != without_dashes(&at.user_id)
        || text("Client")? != crate::platform().identity.client
    {
        return None;
    }
    let lists = |key: &str, value: &str| {
        session[key]
            .as_array()
            .is_some_and(|list| list.iter().any(|v| v == value))
    };
    let device_id = text("DeviceId")?;
    Some(DeviceSession {
        server_id: server_id.to_owned(),
        session_id: text("Id")?,
        device_name: text("DeviceName").unwrap_or_else(|| device_id.clone()),
        device_id,
        can_play: lists("PlayableMediaTypes", "Video"),
        volume: lists("SupportedCommands", "SetVolume"),
        fullscreen: lists("SupportedCommands", "ToggleFullscreen"),
        playing: now_playing(session, &at.server_url),
        reported: text("LastPlaybackCheckIn").unwrap_or_default(),
    })
}

fn now_playing(session: &Value, server_url: &str) -> Option<NowPlaying> {
    let item = session.get("NowPlayingItem").filter(|i| i.is_object())?;
    // Music isn't controlled.
    if item["MediaType"].as_str().is_some_and(|t| t != "Video") {
        return None;
    }
    let state = &session["PlayState"];
    let index = |key: &str| state[key].as_i64().and_then(|i| i32::try_from(i).ok());
    let item = normalize_jellyfin_item(item, server_url);
    let poster_url = match &item.series_id {
        Some(show) => build_image_url(server_url, show, "Primary", None, Some(340), Some(90)),
        None => item.poster_url.clone(),
    };
    Some(NowPlaying {
        item,
        poster_url,
        source_id: state["MediaSourceId"].as_str().map(str::to_owned),
        position_secs: ticks_to_secs(state["PositionTicks"].as_i64().unwrap_or(0)),
        paused: state["IsPaused"].as_bool().unwrap_or(false),
        muted: state["IsMuted"].as_bool().unwrap_or(false),
        volume: index("VolumeLevel"),
        audio: index("AudioStreamIndex"),
        subtitle: index("SubtitleStreamIndex"),
        can_seek: state["CanSeek"].as_bool().unwrap_or(false),
    })
}

/// Ask a device to do something. The server answering only means that it passed it on.
pub async fn send(
    jf: &JellyfinService,
    at: &JellyfinSession,
    session_id: &str,
    action: &RemoteAction,
) -> anyhow::Result<()> {
    let Request { path, query, body } = request(action);
    let path = format!("/Sessions/{}{path}", urlencoding::encode(session_id));
    jf.post_to_session(&at.server_url, &path, &query, body.as_ref(), &at.token)
        .await
}

#[derive(Debug, PartialEq)]
struct Request {
    path: String,
    query: Vec<(&'static str, String)>,
    body: Option<Value>,
}

fn request(action: &RemoteAction) -> Request {
    let ticks = |secs: f64| ((secs.max(0.0) * 10_000_000.0).round() as i64).to_string();
    let playstate = |command: &str, query| Request {
        path: format!("/Playing/{command}"),
        query,
        body: None,
    };
    let general = |name: &str, arguments: Value| Request {
        path: "/Command".into(),
        query: Vec::new(),
        body: Some(json!({ "Name": name, "Arguments": arguments })),
    };
    let index = |track: Option<i32>| track.unwrap_or(-1).to_string();
    match action {
        RemoteAction::Play {
            item_id,
            start_secs,
            source_id,
            audio,
            subtitle,
        } => {
            let mut query = vec![
                ("playCommand", "PlayNow".to_owned()),
                ("itemIds", item_id.clone()),
                ("startPositionTicks", ticks(*start_secs)),
            ];
            query.extend(source_id.iter().map(|id| ("mediaSourceId", id.clone())));
            query.extend(audio.map(|i| ("audioStreamIndex", i.to_string())));
            query.extend(subtitle.map(|track| ("subtitleStreamIndex", index(track))));
            Request {
                path: "/Playing".into(),
                query,
                body: None,
            }
        }
        RemoteAction::Resume => playstate("Unpause", vec![]),
        RemoteAction::Pause => playstate("Pause", vec![]),
        RemoteAction::PlayPause => playstate("PlayPause", vec![]),
        RemoteAction::Stop => playstate("Stop", vec![]),
        RemoteAction::Next => playstate("NextTrack", vec![]),
        RemoteAction::Previous => playstate("PreviousTrack", vec![]),
        RemoteAction::SeekTo(secs) => playstate("Seek", vec![("seekPositionTicks", ticks(*secs))]),
        RemoteAction::SkipBack => playstate("Rewind", vec![]),
        RemoteAction::SkipForward => playstate("FastForward", vec![]),
        RemoteAction::Volume(volume) => general(
            "SetVolume",
            json!({ "Volume": (volume.clamp(0.0, 100.0).round() as i64).to_string() }),
        ),
        RemoteAction::VolumeBy(by) if *by < 0.0 => general("VolumeDown", json!({})),
        RemoteAction::VolumeBy(_) => general("VolumeUp", json!({})),
        RemoteAction::Mute(Some(true)) => general("Mute", json!({})),
        RemoteAction::Mute(Some(false)) => general("Unmute", json!({})),
        RemoteAction::Mute(None) => general("ToggleMute", json!({})),
        RemoteAction::Audio(track) => {
            general("SetAudioStreamIndex", json!({ "Index": track.to_string() }))
        }
        RemoteAction::Subtitle(track) => {
            general("SetSubtitleStreamIndex", json!({ "Index": index(*track) }))
        }
        RemoteAction::ToggleFullscreen => general("ToggleFullscreen", json!({})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::message::{Message, read};

    const ME: &str = "0a1b2c3d4e5f60718293a4b5c6d7e8f9";
    const FILM: &str = "ffeeddccbbaa99887766554433221100";

    /// What the server makes of a request, as measured on Jellyfin 12.4.
    fn as_the_device_gets_it(sent: &Request) -> String {
        let of = |key: &str| {
            let found = sent.query.iter().find(|(k, _)| *k == key);
            found.map(|(_, v)| v.clone())
        };
        let number = |key: &str| of(key).map(|v| v.parse::<i64>().unwrap());
        let (kind, mut data) = match sent.path.as_str() {
            "/Playing" => (
                "Play",
                json!({
                    "ItemIds": [of("itemIds")],
                    "PlayCommand": of("playCommand"),
                    "StartPositionTicks": number("startPositionTicks"),
                    "MediaSourceId": of("mediaSourceId"),
                    "AudioStreamIndex": number("audioStreamIndex"),
                    "SubtitleStreamIndex": number("subtitleStreamIndex"),
                }),
            ),
            "/Command" => ("GeneralCommand", sent.body.clone().unwrap()),
            path => (
                "Playstate",
                json!({
                    "Command": path.strip_prefix("/Playing/").unwrap(),
                    "SeekPositionTicks": number("seekPositionTicks"),
                }),
            ),
        };
        data["ControllingUserId"] = ME.into();
        json!({ "MessageType": kind, "Data": data }).to_string()
    }

    #[test]
    fn a_device_reads_what_the_phone_sends() {
        use RemoteAction::*;
        let play = |source: Option<&str>, audio, subtitle| Play {
            item_id: FILM.into(),
            start_secs: 754.5,
            source_id: source.map(str::to_owned),
            audio,
            subtitle,
        };
        for action in [
            play(None, None, None),
            play(Some("file"), Some(2), Some(None)),
            play(Some("file"), None, Some(Some(3))),
            Resume,
            Pause,
            PlayPause,
            Stop,
            Next,
            Previous,
            SeekTo(12.25),
            SkipBack,
            SkipForward,
            Volume(40.0),
            VolumeBy(5.0),
            VolumeBy(-5.0),
            Mute(Some(true)),
            Mute(Some(false)),
            Mute(None),
            Audio(1),
            Subtitle(None),
            Subtitle(Some(4)),
            ToggleFullscreen,
        ] {
            let got = read(&as_the_device_gets_it(&request(&action)), ME);
            assert_eq!(got, Message::Action(action));
        }
    }
}

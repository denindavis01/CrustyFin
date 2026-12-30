//! Working out with a server how a video gets to this device: as the file it is, or as a stream
//! the server makes from it.

use anyhow::{Context as _, bail, ensure};
use reqwest::Url;
use serde_json::{Value, json};

use crate::host_policy::is_under;
use crate::i18n::{tr, trf};
use crate::models::MediaStreamTrack;
use crate::normalizer::{
    build_stream_url_with_options, encode_path_segment, normalize_server_url, strip_url_api_key,
};
use crate::reporter::PlayMethod;

/// More than any file has: 4K discs come to 150 million. Without it the server assumes 8 million.
const MAX_BITRATE: u32 = 1_000_000_000;
const TICKS_PER_SECOND: f64 = 10_000_000.0;

/// A kind of video this device can decode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoDecoder {
    /// As Jellyfin names it: "h264", "hevc", "av1"…
    pub codec: String,
    pub bit_depth: u32,
    /// The highest level, in the codec's own numbers, which limits size and frame rate together.
    pub max_level: Option<u32>,
    /// The longest side of the picture, in pixels.
    pub max_side: Option<u32>,
}

/// What this device can play.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceCaps {
    pub video: Vec<VideoDecoder>,
    /// The sound it can decode, as Jellyfin names it.
    pub audio: Vec<String>,
    /// It decodes and shows Dolby Vision. Files that also work without it play either way.
    pub dolby_vision: bool,
}

/// What to ask the server for.
#[derive(Debug, Clone, Default)]
pub struct StreamRequest {
    pub media_source_id: String,
    pub audio: Option<i32>,
    pub subtitle: Option<i32>,
    pub start_secs: f64,
    /// Have the subtitles drawn into the picture, whatever the player could do itself.
    pub burn_in: bool,
    /// Have the video converted: the file itself didn't play.
    pub convert: bool,
    /// The most bits per second it may have, when the viewer picked a limit.
    pub max_bitrate: Option<u32>,
}

/// How the player gets one subtitle track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubtitleDelivery {
    /// It is in the file being played.
    Embedded,
    /// On its own, from `url`.
    External { url: String, mime: &'static str },
    /// Only drawn into the picture, so the server has to be asked for another stream.
    BurnedIn,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VideoStream {
    pub url: String,
    pub method: PlayMethod,
    pub play_session_id: String,
    pub audio: Option<i32>,
    pub subtitle: Option<i32>,
    /// Each subtitle track by its index.
    pub subtitles: Vec<(i32, SubtitleDelivery)>,
}

fn at_most(property: &str, value: u32) -> Value {
    json!({ "Condition": "LessThanEqual", "Property": property, "Value": value.to_string(), "IsRequired": false })
}

fn one_of(property: &str, values: &str) -> Value {
    json!({ "Condition": "EqualsAny", "Property": property, "Value": values, "IsRequired": false })
}

impl VideoDecoder {
    fn conditions(&self, dolby_vision: bool) -> Vec<Value> {
        let mut out = vec![at_most("VideoBitDepth", self.bit_depth)];
        let profiles = match self.codec.as_str() {
            "h264" => Some("high|main|baseline|constrained baseline|constrained high|high 10"),
            "hevc" => Some("main|main 10"),
            "av1" => Some("main"),
            _ => None,
        };
        // The others hold twice or four times the colour, which phones and TVs don't decode.
        out.extend(profiles.map(|p| one_of("VideoProfile", p)));
        out.extend(self.max_level.map(|level| at_most("VideoLevel", level)));
        if let Some(side) = self.max_side {
            out.extend([at_most("Width", side), at_most("Height", side)]);
        }
        let mut ranges = vec!["SDR"];
        if self.bit_depth >= 10 {
            // The system fits HDR to a screen without it. Dolby Vision over one of these is
            // played as that one.
            ranges.extend(["HDR10", "HDR10Plus", "HLG"]);
            ranges.extend([
                "DOVIWithHDR10",
                "DOVIWithHDR10Plus",
                "DOVIWithHLG",
                "DOVIWithSDR",
                // The app leaves out the second layer.
                "DOVIWithEL",
                "DOVIWithELHDR10Plus",
                // Not as Dolby specifies it, but what is under it is one of the above.
                "DOVIInvalid",
            ]);
            if dolby_vision {
                ranges.push("DOVI");
            }
        }
        out.push(one_of("VideoRangeType", &ranges.join("|")));
        out
    }
}

/// What the device can play, as Jellyfin's `DeviceProfile`.
pub fn device_profile(caps: &DeviceCaps, burn_in: bool) -> Value {
    let video: Vec<_> = caps.video.iter().map(|d| d.codec.as_str()).collect();
    // Uncompressed sound needs no decoder.
    let mut audio: Vec<_> = caps.audio.iter().map(String::as_str).collect();
    audio.extend(["pcm_s16le", "pcm_s24le", "pcm_bluray"]);
    // The first of each is what the server makes; it may copy the others from the file.
    let and_copied = |made: &'static str, copied: &[&'static str], known: &dyn Fn(&str) -> bool| {
        let copied = copied.iter().copied().filter(|c| known(c));
        std::iter::once(made)
            .chain(copied)
            .collect::<Vec<_>>()
            .join(",")
    };
    let made_video = and_copied("h264", &["hevc"], &|c| video.contains(&c));
    let made_audio = and_copied("aac", &["mp3", "ac3", "eac3"], &|c| audio.contains(&c));
    let codec_profiles: Vec<_> = caps
        .video
        .iter()
        .map(|d| json!({ "Type": "Video", "Codec": d.codec, "Conditions": d.conditions(caps.dolby_vision) }))
        .collect();
    let mut subtitles = Vec::new();
    if !burn_in {
        for format in TEXTS {
            for method in ["Embed", "External"] {
                subtitles.push(json!({ "Format": format, "Method": method }));
            }
        }
        for format in TEXTS_INSIDE {
            subtitles.push(json!({ "Format": format, "Method": "Embed" }));
        }
    }
    json!({
        "Name": "CrustyFin Android",
        "MaxStreamingBitrate": MAX_BITRATE,
        "MaxStaticBitrate": MAX_BITRATE,
        "DirectPlayProfiles": [{
            "Type": "Video",
            "Container": "mp4,m4v,mov,mkv,webm,ts,mpegts,m2ts,avi",
            "VideoCodec": video.join(","),
            "AudioCodec": audio.join(","),
        }],
        "TranscodingProfiles": [{
            "Type": "Video", "Context": "Streaming", "Protocol": "hls", "Container": "ts",
            "VideoCodec": made_video, "AudioCodec": made_audio, "MaxAudioChannels": "2",
            "MinSegments": 1, "BreakOnNonKeyFrames": true,
        }],
        "CodecProfiles": codec_profiles,
        "SubtitleProfiles": subtitles,
        "ContainerProfiles": [],
    })
}

/// What the desktop's player takes when the viewer picked a limit. It plays any file, and every
/// computer decodes H.264.
pub fn desktop_profile() -> Value {
    let subtitles = ["srt", "subrip", "vtt", "webvtt", "ass", "ssa"];
    json!({
        "Name": "CrustyFin",
        "MaxStreamingBitrate": MAX_BITRATE,
        "MaxStaticBitrate": MAX_BITRATE,
        "DirectPlayProfiles": [{ "Type": "Video" }],
        "TranscodingProfiles": [{
            "Type": "Video", "Context": "Streaming", "Protocol": "hls", "Container": "ts",
            "VideoCodec": "h264", "AudioCodec": "aac,ac3,eac3", "MaxAudioChannels": "6",
            "MinSegments": 1, "BreakOnNonKeyFrames": false,
        }],
        "CodecProfiles": [],
        "SubtitleProfiles": subtitles.map(|f| json!({ "Format": f, "Method": "External" })),
        "ContainerProfiles": [],
    })
}

/// The body of a `PlaybackInfo` request.
pub fn playback_info_body(user_id: &str, request: &StreamRequest, caps: &DeviceCaps) -> Value {
    playback_body(user_id, request, device_profile(caps, request.burn_in))
}

/// The same for a player that `profile` describes.
pub(crate) fn playback_body(user_id: &str, request: &StreamRequest, mut profile: Value) -> Value {
    if let Some(limit) = request.max_bitrate {
        profile["MaxStreamingBitrate"] = limit.into();
    }
    let direct = !request.convert;
    json!({
        "UserId": user_id,
        "MediaSourceId": request.media_source_id,
        // Without it the server doesn't check whether the device can play the sound.
        "AudioStreamIndex": request.audio,
        // Without it the server picks one itself. -1: none.
        "SubtitleStreamIndex": request.subtitle.unwrap_or(-1),
        "StartTimeTicks": (request.start_secs.max(0.0) * TICKS_PER_SECOND) as i64,
        "EnableDirectPlay": direct,
        "EnableDirectStream": direct,
        "EnableTranscoding": true,
        // Copying the picture would only fail again.
        "AllowVideoStreamCopy": direct,
        "AllowAudioStreamCopy": direct,
        "AutoOpenLiveStream": false,
        "DeviceProfile": profile,
    })
}

/// The body of a `PlaybackInfo` request that only asks whether the server streams `audio`, a
/// sound file stored next to the video, to this account. It never plays one as it is: the server
/// has to read it with the video's own, which it does only for an account it may convert for.
pub fn audio_file_question(user_id: &str, media_source_id: &str, audio: i32) -> Value {
    json!({
        "UserId": user_id,
        "MediaSourceId": media_source_id,
        "AudioStreamIndex": audio,
        "SubtitleStreamIndex": -1,
        "EnableDirectPlay": true,
        "EnableDirectStream": true,
        "EnableTranscoding": true,
        "AllowVideoStreamCopy": true,
        "AllowAudioStreamCopy": true,
        "AutoOpenLiveStream": false,
        "DeviceProfile": {
            "Name": "CrustyFin",
            "MaxStreamingBitrate": MAX_BITRATE,
            "MaxStaticBitrate": MAX_BITRATE,
            // Any file plays as it is, so the sound file is all the server is asked about.
            "DirectPlayProfiles": [{ "Type": "Video" }],
            "TranscodingProfiles": [{
                "Type": "Video", "Context": "Streaming", "Protocol": "hls", "Container": "ts",
                "VideoCodec": "h264", "AudioCodec": "aac",
            }],
            "CodecProfiles": [],
            "SubtitleProfiles": [],
            "ContainerProfiles": [],
        },
    })
}

/// The server's answer to [`audio_file_question`]: whether it streams that sound file.
pub fn streams_audio_file(answer: &Value, media_source_id: &str) -> bool {
    if answer["ErrorCode"]
        .as_str()
        .is_some_and(|code| !code.is_empty())
    {
        return false;
    }
    let sources = answer["MediaSources"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let Some(source) = sources
        .iter()
        .find(|s| s["Id"] == media_source_id)
        .or(sources.first())
    else {
        return false;
    };
    // False when the account may not have anything converted.
    let converts = source["SupportsTranscoding"] == true;
    let offered = source["TranscodingUrl"]
        .as_str()
        .is_some_and(|u| !u.is_empty());
    converts || offered
}

/// Where the server streams `track`, a sound file stored next to the video, on its own: as HLS,
/// which can be sought in, under `play_session_id`, so the server ends it when the playback reported
/// under that id stops. The sound is copied when HLS can hold it as it is, and made AC-3 otherwise.
pub fn audio_file_url(
    server_url: &str,
    item_id: &str,
    media_source_id: &str,
    track: &MediaStreamTrack,
    play_session_id: &str,
    device_id: &str,
) -> String {
    let codec = track.codec.trim().to_ascii_lowercase();
    let copied = matches!(codec.as_str(), "aac" | "ac3" | "eac3" | "mp3");
    let mut query = vec![
        format!("MediaSourceId={}", urlencoding::encode(media_source_id)),
        format!("AudioStreamIndex={}", track.index),
        format!("AudioCodec={}", if copied { "copy" } else { "ac3" }),
    ];
    if !copied {
        query.push("TranscodingMaxAudioChannels=6".into());
    }
    query.extend([
        "SegmentContainer=ts".into(),
        format!("PlaySessionId={}", urlencoding::encode(play_session_id)),
        format!("DeviceId={}", urlencoding::encode(device_id)),
    ]);
    format!(
        "{}/Audio/{}/master.m3u8?{}",
        normalize_server_url(server_url),
        encode_path_segment(item_id),
        query.join("&")
    )
}

/// The file would have to be converted, and the server doesn't. Holds what to tell the viewer.
#[derive(Debug)]
pub struct NotConverted(&'static str);

impl std::fmt::Display for NotConverted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for NotConverted {}

/// What to play, from the server's answer to `request`. An error says what to tell the viewer.
pub fn choose_stream(
    server_url: &str,
    item_id: &str,
    request: &StreamRequest,
    answer: &Value,
) -> anyhow::Result<VideoStream> {
    match answer["ErrorCode"].as_str().unwrap_or("") {
        "" => {}
        "NotAllowed" => bail!(tr("Your account isn't allowed to play this")),
        "RateLimitExceeded" => {
            bail!(tr(
                "The server's limit of streams for your account is reached"
            ))
        }
        "NoCompatibleStream" => {
            bail!(NotConverted(tr(
                "This device can't play this file, and the server can't convert it"
            )))
        }
        code => bail!(trf("The server can't play this ({})", &[&code])),
    }
    let sources = answer["MediaSources"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let source = sources
        .iter()
        .find(|s| s["Id"] == request.media_source_id.as_str())
        .or(sources.first())
        .context(tr("The server has no file for this title"))?;
    let (url, method) = if source["SupportsDirectPlay"] == true && !request.convert {
        let id = source["Id"].as_str().unwrap_or(&request.media_source_id);
        let url = build_stream_url_with_options(server_url, item_id, Some(id), false);
        (url, PlayMethod::DirectPlay)
    } else {
        // A sound file stored next to the video is never played as it is.
        let index = request.audio.map(i64::from);
        let mut streams = source["MediaStreams"].as_array().into_iter().flatten();
        let audio_file = streams.any(|t| {
            t["Type"] == "Audio" && t["IsExternal"] == true && t["Index"].as_i64() == index
        });
        let refused = if audio_file {
            tr(
                "This sound track is a separate file, and the server won't stream it to your account",
            )
        } else {
            tr("This device can't play this file, and the server didn't offer to convert it")
        };
        let raw = source["TranscodingUrl"]
            .as_str()
            .ok_or(NotConverted(refused))?;
        (resolve_server_url(server_url, raw)?, PlayMethod::Transcode)
    };
    let mut subtitles = Vec::new();
    for track in source["MediaStreams"].as_array().into_iter().flatten() {
        let Some(index) = track["Index"]
            .as_i64()
            .filter(|_| track["Type"] == "Subtitle")
        else {
            continue;
        };
        let delivery = match track["DeliveryMethod"].as_str() {
            Some("Embed") if method == PlayMethod::DirectPlay => SubtitleDelivery::Embedded,
            Some("External") => {
                let raw = track["DeliveryUrl"].as_str().unwrap_or("");
                match external_subtitle(server_url, raw) {
                    Ok(delivery) => delivery,
                    Err(err) => {
                        log::warn!("Subtitle {index} can't be loaded: {err:#}");
                        continue;
                    }
                }
            }
            _ => SubtitleDelivery::BurnedIn,
        };
        subtitles.push((index as i32, delivery));
    }
    Ok(VideoStream {
        url,
        method,
        play_session_id: answer["PlaySessionId"].as_str().unwrap_or("").to_owned(),
        audio: request.audio,
        subtitle: request.subtitle,
        subtitles,
    })
}

impl VideoStream {
    /// The player shows this subtitle track by itself. `None`: they are off.
    pub(crate) fn player_shows(&self, subtitle: Option<i32>) -> bool {
        subtitle.is_none_or(|index| {
            let way = self.subtitles.iter().find(|(i, _)| *i == index);
            way.is_some_and(|(_, way)| *way != SubtitleDelivery::BurnedIn)
        })
    }
}

/// Subtitle formats the player reads in a file and on their own, and those only in a file.
const TEXTS: [&str; 6] = ["srt", "subrip", "vtt", "webvtt", "ass", "ssa"];
const TEXTS_INSIDE: [&str; 3] = ["mov_text", "pgssub", "dvdsub"];

/// Whether the player reads subtitles of this format in the file it plays.
pub(crate) fn player_reads(format: &str) -> bool {
    let mut known = TEXTS.iter().chain(&TEXTS_INSIDE);
    known.any(|f| f.eq_ignore_ascii_case(format))
}

/// What the player calls a subtitle file with this ending.
pub(crate) fn subtitle_mime(ending: &str) -> Option<&'static str> {
    Some(match ending.to_ascii_lowercase().as_str() {
        "srt" | "subrip" => "application/x-subrip",
        "vtt" | "webvtt" => "text/vtt",
        "ass" | "ssa" => "text/x-ssa",
        _ => return None,
    })
}

fn external_subtitle(server_url: &str, raw: &str) -> anyhow::Result<SubtitleDelivery> {
    let url = resolve_server_url(server_url, raw)?;
    let path = url.split('?').next().unwrap_or("");
    // The server sends every format as "a file", so the player has to be told.
    let ending = path.rsplit('.').next().unwrap_or("");
    let mime = subtitle_mime(ending).with_context(|| format!("unknown format {ending}"))?;
    Ok(SubtitleDelivery::External { url, mime })
}

/// A path the server sent, on the address it is reached at. Jellyfin leaves out the path it lives
/// under and puts the sign-in token in the query; the first is added, the second taken out.
/// Anything that would lead off that address is refused.
pub fn resolve_server_url(server_url: &str, raw: &str) -> anyhow::Result<String> {
    let path = raw.split(['?', '#']).next().unwrap_or("");
    ensure!(
        path.starts_with('/') && !path.starts_with("//") && !path.contains('\\'),
        tr("The server sent an address that isn't its own")
    );
    let base = normalize_server_url(server_url);
    let url =
        Url::parse(&format!("{base}{raw}")).context(tr("The server sent a broken address"))?;
    ensure!(
        is_under(&Url::parse(&base)?, &url),
        tr("The server sent an address that isn't its own")
    );
    Ok(strip_url_api_key(url.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::goldens;

    fn decoder(codec: &str, bit_depth: u32, max_level: u32, max_side: u32) -> VideoDecoder {
        VideoDecoder {
            codec: codec.into(),
            bit_depth,
            max_level: Some(max_level).filter(|l| *l > 0),
            max_side: Some(max_side),
        }
    }

    /// Three kinds of device. `capture_playbackinfo.py` asks the real server with their profiles.
    fn devices() -> [(&'static str, DeviceCaps); 3] {
        let audio = |codecs: &[&str]| codecs.iter().map(|c| c.to_string()).collect();
        let phone = DeviceCaps {
            video: vec![
                decoder("h264", 8, 52, 4096),
                decoder("hevc", 10, 156, 4096),
                decoder("vp9", 10, 0, 4096),
                decoder("av1", 10, 13, 4096),
            ],
            audio: audio(&["aac", "mp3", "opus", "flac", "vorbis"]),
            dolby_vision: false,
        };
        let tv_dolby = DeviceCaps {
            video: vec![
                decoder("h264", 8, 51, 4096),
                decoder("hevc", 10, 153, 4096),
                decoder("vp9", 10, 0, 4096),
            ],
            audio: audio(&["aac", "mp3", "opus", "flac", "ac3", "eac3"]),
            dolby_vision: true,
        };
        let old_tv = DeviceCaps {
            video: vec![decoder("h264", 8, 41, 1920)],
            audio: audio(&["aac", "mp3"]),
            dolby_vision: false,
        };
        [("phone", phone), ("tv_dolby", tv_dolby), ("old_tv", old_tv)]
    }

    #[test]
    fn profiles_say_what_each_device_plays() {
        for (name, caps) in devices() {
            goldens::check(
                &format!("device_profile_{name}"),
                &device_profile(&caps, false),
            );
        }
        let (_, phone) = &devices()[0];
        assert_eq!(device_profile(phone, true)["SubtitleProfiles"], json!([]));
    }

    #[test]
    fn the_request_names_its_tracks_and_a_retry_wants_everything_converted() {
        let (_, caps) = &devices()[0];
        let mut request = StreamRequest {
            media_source_id: "file".into(),
            audio: Some(2),
            start_secs: 1.5,
            ..Default::default()
        };
        let body = playback_info_body("viewer", &request, caps);
        assert_eq!(body["AudioStreamIndex"], 2);
        assert_eq!(body["SubtitleStreamIndex"], -1, "off, not up to the server");
        assert_eq!(body["StartTimeTicks"], 15_000_000);
        assert_eq!(body["EnableDirectPlay"], true);
        request.convert = true;
        request.subtitle = Some(4);
        let body = playback_info_body("viewer", &request, caps);
        assert_eq!(body["SubtitleStreamIndex"], 4);
        for key in [
            "EnableDirectPlay",
            "EnableDirectStream",
            "AllowVideoStreamCopy",
            "AllowAudioStreamCopy",
        ] {
            assert_eq!(body[key], false, "{key}");
        }
    }

    #[test]
    fn server_urls_keep_the_base_path_and_lose_tokens() {
        let ok = |base: &str, raw: &str| resolve_server_url(base, raw).unwrap();
        assert_eq!(
            ok(
                "http://h:8098/jf/",
                "/videos/1/master.m3u8?A=1&ApiKey=s&b=x%20y"
            ),
            "http://h:8098/jf/videos/1/master.m3u8?A=1&b=x+y"
        );
        for key in ["ApiKey", "api_key", "apikey", "TOKEN"] {
            assert_eq!(ok("http://h/", &format!("/v?{key}=s")), "http://h/v");
        }
    }

    #[test]
    fn urls_that_leave_the_server_are_refused() {
        for raw in [
            "//evil/x",
            "http://evil/x",
            "https://h/jf/x",
            "\\\\evil\\x",
            "/\\evil/x",
            "/../x",
            "/%2e%2e/x",
            "/a/../../x",
            "x",
            "",
            "@evil/x",
        ] {
            assert!(resolve_server_url("http://h/jf", raw).is_err(), "{raw}");
        }
        assert!(resolve_server_url("http://h/jf", "/jfx/../ok").is_ok());
    }

    /// Every answer captured from two real servers, one of which lives under `/jf`.
    #[test]
    fn captured_answers_lead_to_the_right_stream() {
        let root = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tools/test-servers/fixtures/playbackinfo"
        );
        let mut out = serde_json::Map::new();
        for (server, base) in [
            ("a", "http://10.0.2.2:8097"),
            ("b", "http://10.0.2.2:8098/jf"),
        ] {
            for entry in std::fs::read_dir(format!("{root}/{server}")).unwrap() {
                let path = entry.unwrap().path();
                let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
                let answer: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                let request = StreamRequest {
                    media_source_id: answer["MediaSources"][0]["Id"].as_str().unwrap().into(),
                    convert: name.ends_with(".convert"),
                    ..Default::default()
                };
                let stream = choose_stream(base, "item", &request, &answer).unwrap();
                let external = stream.subtitles.iter().filter_map(|(_, d)| match d {
                    SubtitleDelivery::External { url, .. } => Some(url),
                    _ => None,
                });
                for url in std::iter::once(&stream.url).chain(external) {
                    assert!(url.starts_with(&format!("{base}/")), "{name}: {url}");
                    assert!(
                        !url.contains("REDACTED") && !url.to_lowercase().contains("apikey"),
                        "{name}: {url}"
                    );
                }
                assert!(!stream.play_session_id.is_empty(), "{name}");
                let ways: Vec<_> = stream
                    .subtitles
                    .iter()
                    .map(|(i, d)| match d {
                        SubtitleDelivery::Embedded => format!("{i} embedded"),
                        SubtitleDelivery::External { mime, .. } => format!("{i} {mime}"),
                        SubtitleDelivery::BurnedIn => format!("{i} burned in"),
                    })
                    .collect();
                let path = Url::parse(&stream.url)
                    .unwrap()
                    .path()
                    .replace(|c: char| c.is_ascii_digit(), "0");
                let result =
                    json!({ "method": stream.method.name(), "path": path, "subtitles": ways });
                out.insert(format!("{server} {name}"), result);
            }
        }
        assert_eq!(out.len(), 84);
        goldens::check("captured_streams", &Value::Object(out));
    }

    #[test]
    fn answers_without_a_stream_say_why() {
        let request = StreamRequest {
            media_source_id: "file".into(),
            ..Default::default()
        };
        let said = |answer: Value| {
            let err = choose_stream("http://h/jf", "item", &request, &answer).unwrap_err();
            err.to_string()
        };
        let source = |url: Value| json!({ "MediaSources": [{ "Id": "file", "SupportsDirectPlay": false, "TranscodingUrl": url }] });
        let cannot = "This device can't play this file, and the server can't convert it";
        assert_eq!(
            said(json!({ "ErrorCode": "NoCompatibleStream", "MediaSources": [] })),
            cannot
        );
        assert!(said(json!({ "ErrorCode": "NotAllowed" })).contains("isn't allowed"));
        assert!(said(json!({ "MediaSources": [] })).contains("no file"));
        assert!(said(json!({})).contains("no file"));
        assert!(said(source(Value::Null)).contains("didn't offer"));
        assert!(said(source(json!("//evil/master.m3u8"))).contains("isn't its own"));

        // A sound file beside the video, which only an account the server converts for gets.
        let request = StreamRequest {
            audio: Some(0),
            ..request
        };
        let answer = json!({ "MediaSources": [{ "Id": "file", "SupportsDirectPlay": false, "MediaStreams": [
            { "Type": "Audio", "Index": 0, "IsExternal": true }, { "Type": "Audio", "Index": 2 },
        ] }] });
        let err = choose_stream("http://h/jf", "item", &request, &answer).unwrap_err();
        assert!(err.is::<NotConverted>());
        assert!(err.to_string().contains("separate file"), "{err}");
        let inside = StreamRequest {
            audio: Some(2),
            ..request
        };
        let err = choose_stream("http://h/jf", "item", &inside, &answer).unwrap_err();
        assert!(err.to_string().contains("didn't offer"), "{err}");
    }

    /// What Jellyfin 12.4 answered for a film with a dub in a `.mka` beside it, asked for the dub.
    #[test]
    fn a_sound_file_is_streamed_only_to_an_account_the_server_converts_for() {
        let body = audio_file_question("viewer", "file", 0);
        assert_eq!(
            (&body["AudioStreamIndex"], &body["SubtitleStreamIndex"]),
            (&json!(0), &json!(-1))
        );
        assert_eq!(
            body["DeviceProfile"]["DirectPlayProfiles"],
            json!([{ "Type": "Video" }])
        );
        assert_eq!(body["AutoOpenLiveStream"], false);

        let may = json!({ "PlaySessionId": "p", "MediaSources": [{ "Id": "file", "SupportsDirectPlay": false,
            "SupportsTranscoding": true, "TranscodingUrl": "/videos/item/master.m3u8?TranscodeReasons=AudioIsExternal" }] });
        assert!(streams_audio_file(&may, "file"));
        let may_not = json!({ "PlaySessionId": "p", "MediaSources": [{ "Id": "file", "SupportsDirectPlay": false,
            "SupportsTranscoding": false }] });
        assert!(!streams_audio_file(&may_not, "file"));
        let refused = json!({ "ErrorCode": "NotAllowed", "MediaSources": may["MediaSources"] });
        assert!(!streams_audio_file(&refused, "file"));
        assert!(!streams_audio_file(&json!({}), "file"));
    }

    #[test]
    fn a_sound_file_is_copied_when_it_can_be_and_made_ac3_otherwise() {
        let track = |codec: &str| MediaStreamTrack {
            index: 0,
            stream_type: "Audio".into(),
            codec: codec.into(),
            language: Some("ukr".into()),
            display_title: None,
            title: None,
            is_default: None,
            is_forced: None,
            channels: Some(8),
            channel_layout: None,
            bit_rate: None,
            width: None,
            height: None,
            is_external: true,
        };
        let url = |codec| {
            audio_file_url(
                "http://h/jf/",
                "it em",
                "file",
                &track(codec),
                "cf-1",
                "dev",
            )
        };
        assert_eq!(
            url("AC3"),
            "http://h/jf/Audio/it%20em/master.m3u8?MediaSourceId=file&AudioStreamIndex=0\
             &AudioCodec=copy&SegmentContainer=ts&PlaySessionId=cf-1&DeviceId=dev"
        );
        let dts = url("dts");
        assert!(
            dts.contains("&AudioCodec=ac3&TranscodingMaxAudioChannels=6&"),
            "{dts}"
        );
        assert!(!dts.to_lowercase().contains("apikey") && !dts.contains("Token"));
    }
}

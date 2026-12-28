//! A lower quality than the file's: the server converts the video while it is watched. Nothing
//! here happens unless the viewer picked a limit, and whatever goes wrong, the file itself plays.

use std::time::Duration;

use anyhow::{Context as _, ensure};
use reqwest::Url;
use serde_json::Value;

use crate::host_policy::is_under;
use crate::i18n::{tr, trf};
use crate::jellyfin::JellyfinService;
use crate::models::JellyfinSession;
use crate::normalizer::{normalize_server_url, strip_url_api_key};
use crate::playback::{StreamRequest, VideoStream, choose_stream, playback_body};
use crate::reporter::PlayMethod;

/// What the viewer can pick besides the file itself, in bits per second.
pub const QUALITY_LEVELS: [u32; 5] = [40_000_000, 20_000_000, 10_000_000, 5_000_000, 3_000_000];

/// How long the server may take until it sends video.
pub const PATIENCE: Duration = Duration::from_secs(20);
/// The same for a title a phone sent here, which takes it back after 15 seconds.
pub const PATIENCE_WHEN_SENT: Duration = Duration::from_secs(8);

/// `limit` if it is one of the levels. Anything else means the file itself.
pub fn known_level(limit: Option<u32>) -> Option<u32> {
    limit.filter(|l| QUALITY_LEVELS.contains(l))
}

/// The limit to ask the server for, or `None` when the file plays as it is: no limit was picked,
/// or the file is within it. A file whose bitrate isn't known may be over any limit.
pub fn limit_for(file_bitrate: Option<i64>, limit: Option<u32>) -> Option<u32> {
    let known = file_bitrate.filter(|b| *b > 0);
    known_level(limit).filter(|l| known.is_none_or(|b| b > i64::from(*l)))
}

/// The levels that would change anything for a file.
pub fn levels_for(file_bitrate: Option<i64>) -> impl Iterator<Item = u32> {
    let levels = QUALITY_LEVELS.into_iter();
    levels.filter(move |l| limit_for(file_bitrate, Some(*l)).is_some())
}

/// A level as the menus name it.
pub fn level_name(limit: Option<u32>) -> String {
    match limit {
        Some(limit) => trf("{} Mbit/s", &[&(limit / 1_000_000)]),
        None => tr("Original").to_owned(),
    }
}

/// Why the file itself plays although a limit was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeepOriginal {
    /// The server finds it within the limit.
    WithinLimit,
    /// The server converts no video for this account.
    NotAllowed,
    /// It didn't offer a stream, or the stream didn't work.
    Refused,
    TooSlow,
}

impl KeepOriginal {
    /// What to tell the viewer, if anything.
    pub fn message(self) -> Option<&'static str> {
        match self {
            Self::WithinLimit => None,
            Self::NotAllowed => Some(tr(
                "This server doesn't let your account convert video, so the original plays",
            )),
            Self::Refused => Some(tr(
                "The server couldn't convert this video, so the original plays",
            )),
            Self::TooSlow => Some(tr(
                "The server took too long to convert this video, so the original plays",
            )),
        }
    }
}

/// A conversion no playback has taken over yet. Dropped, it ends: the player was closed
/// meanwhile, something else was picked, or the stream didn't work.
struct Conversion {
    jf: JellyfinService,
    server_url: String,
    token: String,
    play_session_id: String,
    taken: bool,
}

impl Drop for Conversion {
    fn drop(&mut self) {
        if self.taken {
            return;
        }
        let (jf, server) = (self.jf.clone(), std::mem::take(&mut self.server_url));
        let (token, id) = (
            std::mem::take(&mut self.token),
            std::mem::take(&mut self.play_session_id),
        );
        crate::tokio_rt::runtime().spawn(async move {
            if let Err(err) = jf.stop_encoding(&server, &id, &token).await {
                log::warn!("Couldn't end a conversion: {err:#}");
            }
        });
    }
}

/// A stream the server makes within the limit, and has begun to send.
pub struct LimitedStream {
    stream: VideoStream,
    conversion: Conversion,
}

impl std::fmt::Debug for LimitedStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("LimitedStream").field(&self.stream).finish()
    }
}

impl LimitedStream {
    /// A playback goes on with it. From now on its reporter ends the conversion.
    pub fn take(mut self) -> VideoStream {
        self.conversion.taken = true;
        self.stream.clone()
    }
}

/// Ask the server for a stream within `request.max_bitrate`, and make sure it sends one.
///
/// `player_agent` is the `User-Agent` of the player that will fetch it. Jellyfin tells
/// conversions apart by it, so checking under another one would start a second conversion.
pub async fn limited_stream(
    jf: &JellyfinService,
    session: &JellyfinSession,
    item_id: &str,
    request: &StreamRequest,
    profile: Value,
    player_agent: &str,
    patience: Duration,
) -> Result<LimitedStream, KeepOriginal> {
    // Dropped when the time is up, along with a conversion it holds.
    let asking = ask(jf, session, item_id, request, profile, player_agent);
    tokio::time::timeout(patience, asking)
        .await
        .unwrap_or(Err(KeepOriginal::TooSlow))
        .inspect_err(|why| log::info!("The original plays instead of a conversion: {why:?}"))
}

async fn ask(
    jf: &JellyfinService,
    session: &JellyfinSession,
    item_id: &str,
    request: &StreamRequest,
    profile: Value,
    player_agent: &str,
) -> Result<LimitedStream, KeepOriginal> {
    let (server, token) = (&session.server_url, &session.token);
    let refused = |err: anyhow::Error| {
        log::warn!("No conversion: {err:#}");
        KeepOriginal::Refused
    };
    let body = playback_body(&session.user_id, request, profile);
    let (user, answer) = tokio::join!(
        jf.validate_session(server, token),
        jf.playback_info(server, item_id, &body, token),
    );
    // Without this permission Jellyfin offers a stream all the same, says it is within the limit,
    // and sends the picture at its full size.
    if let Ok(Some(user)) = user
        && user.can_convert() == Some(false)
    {
        return Err(KeepOriginal::NotAllowed);
    }
    let answer = answer.map_err(refused)?;
    let stream = choose_stream(server, item_id, request, &answer).map_err(refused)?;
    if stream.method == PlayMethod::DirectPlay {
        return Err(KeepOriginal::WithinLimit);
    }
    // Without its id it couldn't be ended.
    let id = &stream.play_session_id;
    let mut sources = answer["MediaSources"].as_array().into_iter().flatten();
    if id.is_empty() || !sources.any(|s| s["Id"] == request.media_source_id.as_str()) {
        return Err(refused(anyhow::anyhow!(
            "the answer is about something else"
        )));
    }
    let limited = LimitedStream {
        conversion: Conversion {
            jf: jf.clone(),
            server_url: server.clone(),
            token: token.clone(),
            play_session_id: id.clone(),
            taken: false,
        },
        stream,
    };
    sends_video(jf, session, &limited.stream.url, player_agent)
        .await
        .map_err(refused)?;
    Ok(limited)
}

/// Fetch what the player is about to: the list of qualities, the list of pieces and the start of
/// the first piece. Players skip a piece that fails, and so would run through the whole film.
async fn sends_video(
    jf: &JellyfinService,
    session: &JellyfinSession,
    url: &str,
    agent: &str,
) -> anyhow::Result<()> {
    let mut url = url.to_owned();
    for _ in 0..2 {
        let list = jf.get_media(&url, agent, &session.token).await?;
        url = next_url(&session.server_url, &url, &first_link(list).await?)?;
    }
    let mut piece = jf.get_media(&url, agent, &session.token).await?;
    let start = piece.chunk().await?;
    ensure!(
        start.is_some_and(|c| !c.is_empty()),
        "the first piece is empty"
    );
    Ok(())
}

/// The first address in a playlist. The rest isn't waited for: a long film has thousands.
async fn first_link(mut list: reqwest::Response) -> anyhow::Result<String> {
    let mut text = Vec::new();
    loop {
        let chunk = list.chunk().await?;
        let ended = chunk.is_none();
        text.extend(chunk.into_iter().flatten());
        let whole = if ended {
            text.len()
        } else {
            text.iter().rposition(|b| *b == b'\n').unwrap_or(0)
        };
        let mut lines = std::str::from_utf8(&text[..whole])?.lines().map(str::trim);
        if let Some(link) = lines.find(|l| !l.is_empty() && !l.starts_with('#')) {
            return Ok(link.to_owned());
        }
        ensure!(!ended && text.len() < 1 << 20, "a playlist without entries");
    }
}

/// `link` as found in the playlist at `from`. It has to stay on the server, and the sign-in goes
/// in a header rather than in the address.
fn next_url(server_url: &str, from: &str, link: &str) -> anyhow::Result<String> {
    let url = Url::parse(from)?
        .join(link)
        .context("a broken address in a playlist")?;
    let base = Url::parse(&normalize_server_url(server_url))?;
    ensure!(is_under(&base, &url), "a playlist leads to another server");
    Ok(strip_url_api_key(url.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_file_over_the_limit_is_asked_about() {
        let ten = Some(10_000_000);
        assert_eq!(limit_for(Some(25_000_000), ten), ten);
        assert_eq!(limit_for(Some(10_000_000), ten), None);
        assert_eq!(limit_for(Some(25_000_000), None), None);
        assert_eq!(limit_for(None, ten), ten, "it may be over");
        assert_eq!(limit_for(Some(0), ten), ten);
        assert_eq!(limit_for(Some(25_000_000), Some(7)), None, "no such level");
        let offered: Vec<_> = levels_for(Some(12_000_000)).collect();
        assert_eq!(offered, [10_000_000, 5_000_000, 3_000_000]);
        assert_eq!(levels_for(None).count(), QUALITY_LEVELS.len());
    }

    #[test]
    fn a_playlist_stays_on_its_server_and_keeps_the_sign_in_out() {
        let list = "http://h/jf/videos/1/master.m3u8?a=1";
        let next = |link| next_url("http://h/jf", list, link);
        assert_eq!(
            next("hls1/main/0.ts?b=2&ApiKey=s").unwrap(),
            "http://h/jf/videos/1/hls1/main/0.ts?b=2"
        );
        for link in [
            "http://evil/0.ts",
            "//evil/0.ts",
            "/other/0.ts",
            "../../../x",
        ] {
            assert!(next(link).is_err(), "{link}");
        }
    }
}

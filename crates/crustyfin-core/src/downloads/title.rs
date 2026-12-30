//! What is kept of a title besides its video: everything its page and the player show, and the
//! small files that go with it. None of it says where the server is.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{EpisodeAfter, Reason, files};
use crate::chapters::{self, Chapter};
use crate::jellyfin::{ItemMarks, JellyfinService, is_unauthorized, never_arrived};
use crate::models::{
    FederatedItemRef, JellyfinSession, MediaItem, MediaSegment, MediaSourceItem, TrickplayInfo,
};
use crate::normalizer::{build_subtitle_stream_url, normalize_jellyfin_item};

/// As wide as the players show the pictures for seeking.
const PREVIEW_WIDTH: u32 = 320;
const MAX_PICTURE: usize = 32 * 1024 * 1024;
const MAX_SUBTITLES: usize = 128 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedTitle {
    /// Its picture addresses are empty: [`Extras`] has the pictures.
    pub item: MediaItem,
    /// The version that was downloaded.
    pub source: MediaSourceItem,
    /// `None` until the download has begun.
    pub extras: Option<Extras>,
    /// Every copy of the title, on whichever server, as it was known when it was asked for.
    #[serde(default)]
    pub copies: Vec<FederatedItemRef>,
}

/// Files are named from the download's folder on.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Extras {
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    pub thumb: Option<String>,
    pub logo: Option<String>,
    /// The subtitle files that are beside the video on the server.
    pub subtitles: Vec<SavedSubtitle>,
    pub segments: Vec<MediaSegment>,
    pub chapters: Vec<Chapter>,
    /// The pictures for seeking, in `trickplay/0.jpg` and on.
    pub trickplay: Option<TrickplayInfo>,
    /// `None` also when the server had no later episode.
    #[serde(default)]
    pub after: Option<EpisodeAfter>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSubtitle {
    /// The track's number in [`MediaSourceItem::media_streams`].
    pub index: i32,
    pub file: String,
}

impl SavedTitle {
    /// `item` without what only its server can give.
    pub(super) fn of(mut item: MediaItem, mut source: MediaSourceItem) -> Self {
        item.stream_url = None;
        item.backdrop_url.clear();
        item.poster_url.clear();
        item.thumb_url = None;
        item.logo_url = None;
        item.merged_origins.clear();
        // The other versions aren't here.
        item.media_sources = None;
        item.media_streams = None;
        for person in item.people.iter_mut().flatten() {
            person.image_url = None;
            person.fallback_image_url = None;
        }
        // Where the server keeps it is the server's business.
        source.path = None;
        Self {
            item,
            source,
            extras: None,
            copies: Vec::new(),
        }
    }

    pub(super) fn files(&self) -> impl Iterator<Item = &str> {
        let extras = self.extras.iter();
        extras.flat_map(|e| {
            let pictures = [&e.poster, &e.backdrop, &e.thumb, &e.logo];
            let pictures = pictures.into_iter().flatten();
            pictures
                .chain(e.subtitles.iter().map(|s| &s.file))
                .map(String::as_str)
        })
    }
}

/// A title as the server has it now.
pub(super) struct Found {
    pub item: MediaItem,
    pub source: MediaSourceItem,
    /// Another one when the file changed.
    pub tag: String,
    pub marks: ItemMarks,
}

fn raw_source<'a>(raw: &'a Value, source_id: &str) -> Option<&'a Value> {
    let mut sources = raw["MediaSources"].as_array()?.iter();
    sources.find(|s| s["Id"].as_str() == Some(source_id))
}

/// Jellyfin makes a file's ETag from its date. What is said about the title isn't in it.
fn tag(raw_source: &Value) -> String {
    let etag = raw_source["ETag"].as_str().unwrap_or_default();
    format!("{etag}-{}", raw_source["Size"].as_i64().unwrap_or(0))
}

/// The tag of a version of the title in the server's answer, if it still has that.
pub(super) fn tag_of(raw: &Value, source_id: &str) -> Option<String> {
    raw_source(raw, source_id).map(tag)
}

/// Read the server's answer, and tell whether that version can be downloaded.
pub(super) fn found(raw: &Value, server_url: &str, source_id: &str) -> Result<Found, Reason> {
    let item = normalize_jellyfin_item(raw, server_url);
    let sources = item.media_sources.as_deref().unwrap_or_default();
    let source = sources.iter().find(|s| s.id == source_id).cloned();
    let source = source.ok_or(Reason::Gone)?;
    let raw_source = raw_source(raw, source_id).unwrap_or(&Value::Null);
    let is_disc = matches!(raw_source["VideoType"].as_str(), Some("Dvd" | "BluRay"));
    let is_link = matches!(raw_source["Protocol"].as_str(), Some(p) if p != "File");
    // A film in several files would come without its end.
    let in_parts = raw["PartCount"].as_i64().is_some_and(|n| n > 1);
    if is_disc || is_link || in_parts {
        return Err(Reason::NotAFile);
    }
    let tag = tag(raw_source);
    let marks = ItemMarks::deserialize(&raw["UserData"]).unwrap_or_default();
    Ok(Found {
        item,
        source,
        tag,
        marks,
    })
}

pub(super) enum Trouble {
    Server(anyhow::Error),
    Disk(io::Error),
}

/// Fetch what goes with the video into `folder`. The video plays without any of it, so what the
/// server doesn't have is left out. Only when the server is gone does it end, to be tried again.
pub(super) async fn fetch(
    jf: &JellyfinService,
    session: &JellyfinSession,
    found: Found,
    folder: &Path,
) -> Result<(SavedTitle, String, ItemMarks), Trouble> {
    let (url, user, token) = (&session.server_url, &session.user_id, &session.token);
    let Found {
        item,
        source,
        tag,
        marks,
    } = found;
    let duration = source.runtime_secs(&item);
    let mut extras = Extras::default();

    let segments = optional(
        jf.fetch_media_segments(url, &item.id, token).await,
        "the parts to skip",
    )?;
    extras.segments = segments.unwrap_or_default();
    let chapters = jf.fetch_chapters(url, user, &source.id, token).await;
    let (chapters, length) = optional(chapters, "the chapters")?.unwrap_or_default();
    if item.series_id.is_some() {
        let length = length.unwrap_or(duration);
        chapters::add_skips(&mut extras.segments, &chapters, length);
    }
    extras.chapters = chapters;
    if let Some(show) = &item.series_id {
        let after = jf.episode_after(url, user, show, &item.id, token).await;
        extras.after = optional(after, "the next episode")?.flatten();
    }

    let get = Files {
        jf,
        session,
        folder,
    };
    let some = |url: &str| (!url.is_empty()).then(|| url.to_owned());
    let picture = async |address: Option<String>, name: &str| match address {
        Some(address) => get.save(&address, format!("art/{name}"), MAX_PICTURE).await,
        None => Ok(None),
    };
    extras.poster = picture(some(&item.poster_url), "poster.jpg").await?;
    extras.backdrop = picture(some(&item.backdrop_url), "backdrop.jpg").await?;
    extras.thumb = picture(item.thumb_url.as_deref().and_then(some), "thumb.jpg").await?;
    extras.logo = picture(item.logo_url.as_deref().and_then(some), "logo.png").await?;

    let subtitles = source
        .media_streams
        .iter()
        .filter(|t| t.is_external && t.stream_type.eq_ignore_ascii_case("Subtitle"));
    for track in subtitles {
        let source_id = Some(source.id.as_str());
        let address =
            build_subtitle_stream_url(url, &item.id, source_id, track.index, &track.codec);
        let Some(address) = address else {
            continue;
        };
        // The address ends in the format it is asked for.
        let format = address.rsplit('.').next().unwrap_or("srt");
        let name = format!("subs/{}.{format}", track.index);
        if let Some(file) = get.save(&address, name, MAX_SUBTITLES).await? {
            extras.subtitles.push(SavedSubtitle {
                index: track.index,
                file,
            });
        }
    }

    let source_id = Some(source.id.as_str());
    let pictures = jf
        .fetch_trickplay_info(url, user, &item.id, source_id, PREVIEW_WIDTH, token)
        .await;
    if let Some(info) = optional(pictures, "the seek pictures")?.flatten()
        && get.save_sheets(&item.id, &source.id, &info).await?
    {
        extras.trickplay = Some(info);
    }

    let mut title = SavedTitle::of(item, source);
    title.extras = Some(extras);
    Ok((title, tag, marks))
}

struct Files<'a> {
    jf: &'a JellyfinService,
    session: &'a JellyfinSession,
    folder: &'a Path,
}

impl Files<'_> {
    /// Fetch `address` into the file `name`. Returns the name, unless the server has no such file.
    async fn save(
        &self,
        address: &str,
        name: String,
        max: usize,
    ) -> Result<Option<String>, Trouble> {
        let (url, token) = (&self.session.server_url, &self.session.token);
        let bytes = self.jf.get_file(url, address, token, max).await;
        match optional(bytes, "a file beside the video")? {
            Some(bytes) if !bytes.is_empty() => {
                self.write(&name, &bytes)?;
                Ok(Some(name))
            }
            _ => Ok(None),
        }
    }

    /// Fetch all pictures for seeking. Returns false when one is missing: they come in one piece.
    async fn save_sheets(
        &self,
        item_id: &str,
        source_id: &str,
        info: &TrickplayInfo,
    ) -> Result<bool, Trouble> {
        let per_sheet = u64::from(info.tile_width) * u64::from(info.tile_height);
        let sheets = u64::from(info.thumbnail_count).div_ceil(per_sheet.max(1));
        let (url, token) = (&self.session.server_url, &self.session.token);
        for n in 0..u32::try_from(sheets).unwrap_or(0) {
            let sheet = self
                .jf
                .fetch_trickplay_sheet(url, item_id, Some(source_id), info.width, n, token)
                .await;
            match optional(sheet, "the seek pictures")? {
                Some(bytes) => self.write(&format!("trickplay/{n}.jpg"), &bytes)?,
                None => return Ok(false),
            }
        }
        Ok(sheets > 0)
    }

    fn write(&self, name: &str, bytes: &[u8]) -> Result<(), Trouble> {
        let path = self.folder.join(name);
        // Not in a task of its own: that would go on after the download was stopped, and could
        // put a file where everything was just deleted.
        tokio::task::block_in_place(|| files::write_whole(&path, bytes)).map_err(Trouble::Disk)
    }
}

/// `None` when the server doesn't have it, an error when the server can't be asked.
fn optional<T>(result: anyhow::Result<T>, what: &str) -> Result<Option<T>, Trouble> {
    match result {
        Ok(found) => Ok(Some(found)),
        Err(err) if never_arrived(&err) || is_unauthorized(&err) => Err(Trouble::Server(err)),
        Err(err) => {
            log::warn!("A download goes without {what}: {err:#}");
            Ok(None)
        }
    }
}

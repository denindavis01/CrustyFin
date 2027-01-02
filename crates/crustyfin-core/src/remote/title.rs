//! A title asked for by its id on one server: from a remote, or to go on with here.

use anyhow::{Context as _, ensure};

use super::{RemoteAction, RemoteCommand};
use crate::federation::{self, OriginTag};
use crate::i18n::tr;
use crate::jellyfin::JellyfinService;
use crate::library::TrackOverrides;
use crate::models::{JellyfinSession, MediaItem, SourceKey};
use crate::normalizer::normalize_jellyfin_item;

/// What to play, and how.
#[derive(Debug, Clone, PartialEq)]
pub struct TitleAt {
    /// The id the server is saved under.
    pub server_id: String,
    pub item_id: String,
    pub start_secs: f64,
    pub source_id: Option<String>,
    /// `None`: as this device prefers.
    pub audio: Option<i32>,
    /// `Some(None)`: off.
    pub subtitle: Option<Option<i32>>,
}

impl RemoteCommand {
    /// What to play, if that is what the command is about.
    pub fn title(&self) -> Option<TitleAt> {
        let RemoteAction::Play {
            item_id,
            start_secs,
            source_id,
            audio,
            subtitle,
        } = self.action.clone()
        else {
            return None;
        };
        Some(TitleAt {
            server_id: self.server_id.clone(),
            item_id,
            start_secs,
            source_id,
            audio,
            subtitle,
        })
    }
}

/// A title with the file to play and the tracks that were asked for and exist.
#[derive(Debug, Clone)]
pub struct FoundTitle {
    pub item: MediaItem,
    pub source: SourceKey,
    pub tracks: TrackOverrides,
}

impl TitleAt {
    /// Get the title from its server. A version or track the server doesn't have is left out.
    pub async fn fetch(
        &self,
        jf: &JellyfinService,
        tag: &OriginTag,
        session: &JellyfinSession,
    ) -> anyhow::Result<FoundTitle> {
        let (url, user, token) = (&session.server_url, &session.user_id, &session.token);
        let raw = jf.get_item_details(url, user, &self.item_id, token).await?;
        ensure!(
            !crate::upcoming::is_virtual(&raw),
            tr("There is no file to play")
        );
        let mut item = normalize_jellyfin_item(&raw, url);
        ensure!(is_video(&item), tr("This can't be played here"));
        federation::tag_item(&mut item, tag);
        let sources = item.media_sources.as_deref().unwrap_or_default();
        let named = |id: &String| sources.iter().find(|s| &s.id == id);
        let asked = self.source_id.as_ref().map(named);
        let source = asked
            .flatten()
            .or(sources.first())
            .context(tr("There is no file to play"))?;
        let has = |kind: &str, index: i32| {
            let mut tracks = source.media_streams.iter();
            tracks.any(|t| t.index == index && t.stream_type.eq_ignore_ascii_case(kind))
        };
        // Track numbers mean nothing in another version.
        let tracks = if asked.is_some_and(|found| found.is_none()) {
            TrackOverrides::default()
        } else {
            TrackOverrides {
                audio: self.audio.filter(|&i| has("Audio", i)),
                subtitle: self
                    .subtitle
                    .filter(|track| track.is_none_or(|i| has("Subtitle", i))),
                ..Default::default()
            }
        };
        Ok(FoundTitle {
            source: source.key(),
            tracks,
            item,
        })
    }
}

/// Films, episodes and other videos. Not channels, music, or a whole show.
fn is_video(item: &MediaItem) -> bool {
    let kinds = ["Movie", "Episode", "Video", "MusicVideo", "Trailer"];
    let kind = item.media_type.as_deref().unwrap_or_default();
    kinds.iter().any(|k| k.eq_ignore_ascii_case(kind))
}

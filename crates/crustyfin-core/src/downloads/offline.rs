//! Downloaded titles as the pages and the players know titles, made from what is on this device.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{Account, Download, Downloads, Held, State};
use crate::federation::{self, OriginTag};
use crate::i18n::{tr, trf};
use crate::library::{TrackOverrides, is_audio_file, playback_selection};
use crate::models::{
    MediaItem, MediaSegment, MediaSourceItem, MediaStreamTrack, SeasonItem, TrickplayInfo,
    UserMediaPreferences,
};

/// The episode after a downloaded one, as the server had them then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EpisodeAfter {
    pub item_id: String,
    pub season: Option<i32>,
    pub episode: Option<i32>,
}

/// What comes after a downloaded episode when only downloads can be played.
#[derive(Debug, Clone)]
pub enum Next {
    Episode(Box<Download>),
    /// This one isn't downloaded, though a later one may be.
    Missing {
        season: Option<i32>,
        episode: Option<i32>,
    },
    /// Nothing is known to come after it.
    Nothing,
}

/// All a player needs to play a download, without any address.
#[derive(Debug, Clone, Default)]
pub struct LocalFiles {
    pub download_id: String,
    pub video: PathBuf,
    /// The subtitle files, by their track's number.
    pub subtitles: Vec<(i32, PathBuf)>,
    pub segments: Vec<MediaSegment>,
    pub trickplay: Option<TrickplayInfo>,
    /// The version's sound files beside the video, which aren't here.
    pub left_out: Vec<MediaStreamTrack>,
    folder: PathBuf,
    _held: Option<Arc<Held>>,
}

impl LocalFiles {
    /// Keep the files for as long as this is needed, also when a newer one comes.
    pub fn held(self, downloads: &Downloads) -> Self {
        let held = downloads.hold(&self.download_id);
        Self {
            _held: Some(held.into()),
            ..self
        }
    }

    pub fn trickplay_sheet(&self, sheet: u32) -> PathBuf {
        self.folder.join(format!("trickplay/{sheet}.jpg"))
    }

    /// The sound asked for, by hand or by the settings, is in a file that isn't here.
    pub fn lacks_sound(
        &self,
        item: &MediaItem,
        prefs: &UserMediaPreferences,
        overrides: TrackOverrides,
    ) -> bool {
        if self.left_out.is_empty() {
            return false;
        }
        let here = item.media_sources.iter().flatten().next();
        let mut tracks = here.map(|s| s.media_streams.clone()).unwrap_or_default();
        tracks.extend(self.left_out.iter().cloned());
        let wanted = playback_selection(item, &tracks, prefs, overrides).audio;
        self.left_out.iter().any(|t| Some(t.index) == wanted)
    }
}

impl Download {
    pub fn local_files(&self) -> LocalFiles {
        let extras = self.title.extras.clone().unwrap_or_default();
        let subtitles = extras.subtitles.iter();
        LocalFiles {
            download_id: self.id.clone(),
            video: self.media_file(),
            subtitles: subtitles.map(|s| (s.index, self.file(&s.file))).collect(),
            segments: extras.segments,
            trickplay: extras.trickplay,
            left_out: self.sound_files().cloned().collect(),
            folder: self.folder(),
            _held: None,
        }
    }

    fn sound_files(&self) -> impl Iterator<Item = &MediaStreamTrack> {
        let tracks = self.title.source.media_streams.iter();
        tracks.filter(|t| is_audio_file(t))
    }

    /// `item` is this title, on whichever server. A page can show another server's copy while this
    /// one's server is away.
    pub fn is_copy_of(&self, item: &MediaItem) -> bool {
        let own = &self.account;
        federation::item_origins(item).iter().any(|o| {
            let is_own = o.item_id == self.item_id && o.server_id == own.server_id;
            let mut others = self.title.copies.iter();
            is_own && o.user_id.as_ref().is_none_or(|id| *id == own.user_id)
                || others.any(|c| c.item_id == o.item_id && c.server_id == o.server_id)
        })
    }

    /// The version that is here. Sound files beside the video aren't.
    pub fn source(&self) -> MediaSourceItem {
        let mut source = self.title.source.clone();
        source.media_streams.retain(|t| !is_audio_file(t));
        source
    }

    /// The title with this version only and its saved pictures. `address` makes a picture's file
    /// something the app can show.
    pub fn item(&self, server_name: &str, address: impl Fn(&Path) -> String) -> MediaItem {
        let mut item = self.title.item.clone();
        item.media_sources = Some(vec![self.source()]);
        if let Some(extras) = &self.title.extras {
            let at = |name: &Option<String>| Some(address(&self.file(name.as_ref()?)));
            item.poster_url = at(&extras.poster).unwrap_or_default();
            item.backdrop_url = at(&extras.backdrop).unwrap_or_default();
            item.thumb_url = at(&extras.thumb);
            item.logo_url = at(&extras.logo);
        }
        let tag = OriginTag {
            server_id: self.account.server_id.clone(),
            user_id: self.account.user_id.clone(),
            server_name: server_name.to_owned(),
        };
        federation::tag_item(&mut item, &tag);
        item
    }

    fn order(&self) -> (i32, i32) {
        let item = &self.title.item;
        let of = |n: Option<i32>| n.unwrap_or(i32::MAX);
        (of(item.season_number), of(item.episode_number))
    }
}

/// `item` with its `downloads`, whose servers may be away while another one with the title
/// answered. With each goes whether something was done with it here that its server hasn't heard
/// of, which counts over what the server says.
pub fn with_downloads(
    item: MediaItem,
    downloads: impl IntoIterator<Item = (MediaItem, bool)>,
) -> MediaItem {
    downloads
        .into_iter()
        .fold(item, |item, (copy, knows_more)| {
            let (server, id) = (copy.origin_server_id.clone(), copy.id.clone());
            let here = copy.copy_state();
            let mut item = federation::with_copy(item, copy);
            if knows_more && let Some(server) = server {
                item.update_copy(&server, &id, |state| {
                    state.progress = here.progress;
                    state.played = here.played;
                    state.last_played = here.last_played;
                });
            }
            item
        })
}

/// Which of the downloads `found` of `item` plays when no version is picked. `item` has them all
/// ([`with_downloads`]). `None` when the title goes on in another copy, whose server `answers`:
/// what a title shows is what plays.
pub fn download_to_play(
    item: &MediaItem,
    found: Vec<Download>,
    answers: impl Fn(&str) -> bool,
) -> Option<Download> {
    let sources = || item.media_sources.iter().flatten();
    if let Some(begun) = item.copy_in_progress() {
        let is_begun =
            |d: &&Download| d.item_id == begun.item_id && d.account.server_id == begun.server_id;
        if !found.iter().any(|d| is_begun(&d))
            && answers(&begun.server_id)
            && sources().any(|s| s.is_of(begun))
        {
            return None;
        }
        if let Some(own) = found.iter().find(is_begun) {
            return Some(own.clone());
        }
    }
    // The best version comes first in the title's list.
    found.into_iter().min_by_key(|d| {
        sources()
            .position(|s| s.id == d.source_id)
            .unwrap_or(usize::MAX)
    })
}

/// What to say when the next episode isn't here.
pub fn missing_episode(season: Option<i32>, episode: Option<i32>) -> String {
    match (season, episode) {
        (Some(season), Some(episode)) => {
            let number = format!("S{season:02}E{episode:02}");
            trf("The next episode, {}, isn't downloaded", &[&number])
        }
        _ => tr("The next episode isn't downloaded").to_owned(),
    }
}

/// The season an episode is of, as far as the episode tells.
pub fn season_of(episode: &MediaItem) -> SeasonItem {
    let number = episode.season_number.unwrap_or(0);
    let id = episode.season_id.clone();
    SeasonItem {
        origin_user_id: episode.origin_user_id.clone(),
        id: id.unwrap_or_else(|| format!("season-{number}")),
        name: match number {
            0 => tr("Specials").to_owned(),
            _ => trf("Season {}", &[&number]),
        },
        series_id: episode.series_id.clone().unwrap_or_default(),
        series_name: episode.series_title.clone(),
        season_number: number,
        overview: None,
        poster_url: Some(episode.poster_url.clone()).filter(|p| !p.is_empty()),
        backdrop_url: None,
        is_played: episode.is_played.map(|_| episode.is_watched()),
        episode_count: Some(1),
        primary_image_tag: None,
        origin_server_id: episode.origin_server_id.clone(),
        merged_origins: Vec::new(),
    }
}

/// The seasons that `episodes`, which are in their order, belong to.
pub fn seasons_of(episodes: &[MediaItem]) -> Vec<SeasonItem> {
    let mut seasons: Vec<SeasonItem> = Vec::new();
    for season in episodes.iter().map(season_of) {
        match seasons.iter_mut().find(|s| s.key() == season.key()) {
            Some(known) => {
                let played = |s: &SeasonItem| s.is_played == Some(true);
                known.is_played = Some(played(known) && played(&season));
                known.episode_count = known.episode_count.map(|n| n + 1);
            }
            None => seasons.push(season),
        }
    }
    seasons
}

impl Downloads {
    /// Finished downloads of a title, whichever version, whose files are there.
    pub fn versions(&self, account: &Account, item_id: &str) -> Vec<Download> {
        let mut found = self.list(account);
        found.retain(|d| d.item_id == item_id && d.state == State::Done);
        found.retain(|d| self.is_there(d));
        found
    }

    /// The finished downloads of `item` that belong to one of `accounts`.
    pub fn copies(&self, accounts: &[Account], item: &MediaItem) -> Vec<Download> {
        let all = accounts.iter().flat_map(|account| self.list(account));
        all.filter(|d| d.state == State::Done && d.is_copy_of(item) && self.is_there(d))
            .collect()
    }

    /// A show's downloaded episodes, in their order.
    pub fn episodes(&self, account: &Account, series_id: &str) -> Vec<Download> {
        let mut found = self.list(account);
        found.retain(|d| {
            d.title.item.series_id.as_deref() == Some(series_id) && d.state == State::Done
        });
        found.retain(|d| self.is_there(d));
        found.sort_by_key(Download::order);
        found
    }

    /// The downloaded episode to go on with in a show: the first one not watched, else the first.
    pub fn next_in_show(&self, account: &Account, series_id: &str) -> Option<Download> {
        let mut episodes = self.episodes(account, series_id);
        let special = |d: &Download| d.title.item.season_number == Some(0);
        episodes.sort_by_key(|d| (d.title.item.is_watched(), special(d)));
        episodes.into_iter().next()
    }

    pub fn next_episode(&self, current: &Download) -> Next {
        let Some(series) = current.title.item.series_id.as_deref() else {
            return Next::Nothing;
        };
        let mut episodes = self.episodes(&current.account, series);
        let same_version = |d: &Download| d.title.source.name == current.title.source.name;
        let mut take = |id: &str| {
            let of_id = |d: &&Download| d.item_id == id;
            let best = episodes.iter().find(|d| of_id(d) && same_version(d));
            let best = best.or(episodes.iter().find(of_id))?.id.clone();
            let at = episodes.iter().position(|d| d.id == best)?;
            Some(episodes.swap_remove(at))
        };
        let after = current.title.extras.as_ref().and_then(|e| e.after.clone());
        if let Some(after) = after {
            return match take(&after.item_id) {
                Some(next) => Next::Episode(next.into()),
                None => Next::Missing {
                    season: after.season,
                    episode: after.episode,
                },
            };
        }
        // It was the last one when it was downloaded. Only the numbers tell what came since.
        let here = current.order();
        let later = episodes.iter().filter(|d| d.order() > here && here.0 != 0);
        let Some(next) = later.min_by_key(|d| d.order()).cloned() else {
            return Next::Nothing;
        };
        let there = next.order();
        let first_missing = if there.0 == here.0 {
            here.1.saturating_add(1)
        } else {
            1
        };
        if there.1 == first_missing || there.1 == i32::MAX {
            return Next::Episode(next.into());
        }
        Next::Missing {
            season: Some(there.0),
            episode: Some(first_missing),
        }
    }
}

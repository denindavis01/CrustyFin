//! Which audio and subtitle tracks a title starts with.

use crate::audio_ranker;
use crate::models::{MediaItem, MediaStreamTrack, UserMediaPreferences};

/// What the viewer picked, over the saved preferences.
#[derive(Debug, Clone, Copy, Default)]
pub struct TrackOverrides {
    pub audio: Option<i32>,
    /// `Some(None)` turns subtitles off.
    pub subtitle: Option<Option<i32>>,
    /// Playing only the sound of a video, so no subtitle is loaded ready to show.
    pub audio_only: bool,
}

/// The tracks to play, by Jellyfin stream index.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrackChoice {
    pub audio: Option<i32>,
    pub subtitle: Option<i32>,
    /// With subtitles off, the track to have ready in case the viewer turns them on.
    pub hidden_subtitle: Option<i32>,
}

pub fn playback_selection(
    item: &MediaItem,
    tracks: &[MediaStreamTrack],
    prefs: &UserMediaPreferences,
    overrides: TrackOverrides,
) -> TrackChoice {
    let is_audio = item
        .media_type
        .as_deref()
        .is_some_and(|t| t.eq_ignore_ascii_case("Audio"));
    let audio = overrides.audio.or_else(|| {
        audio_ranker::score_and_rank_audio_tracks(item, tracks, &prefs.preferred_audio_language)
            .first()
            .map(|r| r.track.index)
    });
    let audio_language = audio.and_then(|idx| {
        tracks
            .iter()
            .find(|t| t.index == idx)
            .and_then(|t| t.language.as_deref())
    });
    let subtitle = match overrides.subtitle {
        Some(explicit) => explicit,
        None => audio_ranker::select_preferred_subtitle_track(
            tracks,
            &prefs.default_subtitle_mode,
            &prefs.preferred_subtitle_language,
            audio_language,
        ),
    };
    let hidden_subtitle = if subtitle.is_none() && !is_audio && !overrides.audio_only {
        audio_ranker::select_hidden_subtitle_track(tracks, &prefs.preferred_subtitle_language)
    } else {
        None
    };
    TrackChoice {
        audio,
        subtitle,
        hidden_subtitle,
    }
}

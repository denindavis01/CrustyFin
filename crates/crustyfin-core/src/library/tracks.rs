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
    /// Sound files stored next to the video (a dub as its own `.mka`) can't play: the server
    /// streams them only to an account it may convert for. The best track inside it plays then.
    pub without_audio_files: bool,
}

/// The track `index` of `tracks` if it is a sound file stored next to the video. The server never
/// plays one as it is, only streamed on its own or joined to the video.
pub fn audio_file(tracks: &[MediaStreamTrack], index: Option<i32>) -> Option<&MediaStreamTrack> {
    let index = index?;
    tracks.iter().find(|t| t.index == index && is_audio_file(t))
}

pub fn is_audio_file(track: &MediaStreamTrack) -> bool {
    track.is_external && track.stream_type.eq_ignore_ascii_case("Audio")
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
    let playable: Vec<MediaStreamTrack>;
    let audio_tracks = if overrides.without_audio_files {
        playable = tracks
            .iter()
            .filter(|t| !is_audio_file(t))
            .cloned()
            .collect();
        &playable[..]
    } else {
        tracks
    };
    let picked = overrides
        .audio
        .filter(|&i| !overrides.without_audio_files || audio_file(tracks, Some(i)).is_none());
    let audio = picked.or_else(|| {
        let ranked = audio_ranker::score_and_rank_audio_tracks(
            item,
            audio_tracks,
            &prefs.preferred_audio_language,
        );
        ranked.first().map(|r| r.track.index)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::normalizer::normalize_jellyfin_item;
    use serde_json::json;

    /// As Jellyfin lists a film with a Ukrainian dub in a `.mka` beside it: files first.
    fn film() -> (MediaItem, Vec<MediaStreamTrack>) {
        let v = json!({ "Id": "t", "Name": "T", "Type": "Movie", "MediaSources": [{ "Id": "s", "MediaStreams": [
            { "Type": "Audio", "Index": 0, "Codec": "ac3", "Language": "ukr", "Channels": 6, "IsExternal": true },
            { "Type": "Video", "Index": 1, "Codec": "h264", "Height": 1080, "Width": 1920 },
            { "Type": "Audio", "Index": 2, "Codec": "aac", "Language": "eng", "Channels": 2, "IsDefault": true },
            { "Type": "Audio", "Index": 3, "Codec": "aac", "Language": "jpn", "Channels": 2 },
            { "Type": "Subtitle", "Index": 4, "Codec": "subrip", "Language": "ukr" }
        ] }] });
        let mut item = normalize_jellyfin_item(&v, "http://a.example.test");
        let tracks = item.media_sources.take().unwrap().remove(0).media_streams;
        (item, tracks)
    }

    fn prefs(audio: &str) -> UserMediaPreferences {
        UserMediaPreferences {
            preferred_audio_language: audio.into(),
            default_subtitle_mode: "always".into(),
            preferred_subtitle_language: "ukr".into(),
            ..Default::default()
        }
    }

    #[test]
    fn only_a_sound_file_beside_the_video_is_one() {
        let (_, tracks) = film();
        assert_eq!(audio_file(&tracks, Some(0)).map(|t| t.index), Some(0));
        for index in [None, Some(1), Some(2), Some(4), Some(9)] {
            assert!(audio_file(&tracks, index).is_none(), "{index:?}");
        }
    }

    #[test]
    fn a_dub_file_is_chosen_like_any_track() {
        let (item, tracks) = film();
        let choice = playback_selection(&item, &tracks, &prefs("ukr"), TrackOverrides::default());
        assert_eq!((choice.audio, choice.subtitle), (Some(0), Some(4)));
    }

    #[test]
    fn without_sound_files_the_best_track_inside_plays() {
        let (item, tracks) = film();
        let without = TrackOverrides {
            without_audio_files: true,
            ..Default::default()
        };
        let choice = playback_selection(&item, &tracks, &prefs("ukr"), without);
        assert_eq!(choice.audio, Some(2), "the default one");
        assert_eq!(choice.subtitle, Some(4), "the subtitles are still wanted");
        let choice = playback_selection(&item, &tracks, &prefs("jpn"), without);
        assert_eq!(choice.audio, Some(3));

        // Even one the viewer picked.
        let picked = |audio| TrackOverrides {
            audio: Some(audio),
            ..without
        };
        let choice = playback_selection(&item, &tracks, &prefs("jpn"), picked(0));
        assert_eq!(choice.audio, Some(3));
        let choice = playback_selection(&item, &tracks, &prefs("ukr"), picked(3));
        assert_eq!(choice.audio, Some(3));
    }
}

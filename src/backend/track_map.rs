//! Which of mpv's tracks is which of the server's. mpv counts the tracks of each kind inside the
//! stream from 1. The server numbers everything it knows of a version, files next to it included.

use super::inbuilt_player::{PlayerSnapshot, PlayerTrack};
use crate::library::TrackChoice;

/// The server's track numbers for one version of a title.
#[derive(Debug, Clone, Default)]
pub struct TrackMap {
    /// Of the tracks inside the stream, in mpv's order.
    pub audio: Vec<i32>,
    pub subtitles: Vec<i32>,
    /// Of the files next to it that mpv gets, by the address each is loaded from: subtitle files,
    /// and a sound file the server streams. A file that doesn't load gets no number from mpv, so
    /// their order says nothing.
    pub files: Vec<(String, i32)>,
    /// The subtitles the server draws into the picture. mpv has no track for them.
    pub drawn: Option<i32>,
}

/// What mpv plays when it starts, by its own ids.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartTracks {
    pub audio_id: Option<String>,
    pub subtitle_id: Option<String>,
    /// `subtitle_id` is loaded but hidden.
    pub subtitle_hidden: bool,
    /// The files that play, by address: mpv selects each as it is added, once the stream is in.
    pub audio_file: Option<String>,
    pub subtitle_file: Option<String>,
}

impl TrackMap {
    /// mpv's ids for the tracks of `choice`. A track the map doesn't know is mpv's first.
    pub fn start_tracks(&self, choice: &TrackChoice) -> StartTracks {
        let file = |index: i32| self.file(index).map(str::to_owned);
        let inside = |list: &[i32], index: i32| {
            let place = list.iter().position(|&i| i == index);
            place.map(|p| (p + 1).to_string())
        };
        let audio_file = choice.audio.and_then(file);
        let audio_id = match choice.audio {
            // None until the file is in, or the sound inside the stream would play meanwhile.
            Some(_) if audio_file.is_some() => Some("no".to_string()),
            Some(index) => Some(inside(&self.audio, index).unwrap_or_else(|| "1".into())),
            None => None,
        };
        let subtitle_file = choice.subtitle.and_then(file);
        let shown = match choice.subtitle {
            Some(_) if subtitle_file.is_some() => "no".to_string(),
            Some(index) => inside(&self.subtitles, index).unwrap_or_else(|| "1".into()),
            None => "no".to_string(),
        };
        // With subtitles off, a track inside the stream is loaded hidden, so that showing it later
        // doesn't make mpv read the stream again.
        let hidden = choice.hidden_subtitle.and_then(|i| inside(&self.subtitles, i));
        StartTracks {
            audio_id,
            subtitle_id: Some(hidden.unwrap_or(shown)),
            subtitle_hidden: choice.hidden_subtitle.is_some(),
            audio_file,
            subtitle_file,
        }
    }

    /// Where the file with the server's track `index` is loaded from, if it is one.
    pub fn file(&self, index: i32) -> Option<&str> {
        let mut files = self.files.iter();
        files.find(|(_, i)| *i == index).map(|(url, _)| url.as_str())
    }

    pub fn file_index(&self, url: &str) -> Option<i32> {
        let mut files = self.files.iter();
        files.find(|(u, _)| u == url).map(|(_, index)| *index)
    }

    pub fn server_index(&self, track: &PlayerTrack) -> Option<i32> {
        if let Some(file) = &track.external_file {
            return self.file_index(file);
        }
        let inside = match track.track_type.as_str() {
            "audio" => &self.audio,
            "sub" => &self.subtitles,
            _ => return None,
        };
        let place = usize::try_from(track.id).ok()?.checked_sub(1)?;
        inside.get(place).copied()
    }

    /// The tracks playing, by the server's numbers. Subtitles that are off or hidden are -1; a
    /// track the server doesn't know is left out.
    pub fn playing(&self, snap: &PlayerSnapshot) -> (Option<i32>, Option<i32>) {
        let selected = |kind: &str| {
            let mut tracks = snap.tracks.iter();
            tracks.find(|t| t.selected && t.track_type == kind)
        };
        let subtitle = match selected("sub").filter(|_| snap.sub_visible) {
            Some(track) => self.server_index(track),
            None => Some(self.drawn.unwrap_or(-1)),
        };
        (selected("audio").and_then(|t| self.server_index(t)), subtitle)
    }

    /// mpv's id for the server's track `index`, if it is loaded.
    pub fn mpv_id(&self, kind: &str, index: i32, tracks: &[PlayerTrack]) -> Option<String> {
        let mut tracks = tracks.iter().filter(|t| t.track_type == kind);
        let track = tracks.find(|t| self.server_index(t) == Some(index))?;
        Some(track.id.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(kind: &str, id: i64, file: Option<&str>, selected: bool) -> PlayerTrack {
        PlayerTrack {
            id,
            track_type: kind.into(),
            title: None,
            lang: None,
            selected,
            external_file: file.map(str::to_owned),
        }
    }

    /// The server lists two files first, then the picture, two sound tracks and two subtitles.
    fn map() -> TrackMap {
        TrackMap {
            audio: vec![3, 4],
            subtitles: vec![5, 6],
            files: vec![("http://s/0.srt".into(), 0), ("http://s/1.srt".into(), 1)],
            drawn: None,
        }
    }

    fn playing(tracks: Vec<PlayerTrack>, sub_visible: bool) -> PlayerSnapshot {
        PlayerSnapshot { tracks, sub_visible, ..PlayerSnapshot::default() }
    }

    #[test]
    fn tracks_translate_both_ways_when_a_subtitle_file_is_missing() {
        // The first file didn't load, so mpv numbered the second one 3 instead of 4.
        let tracks = |selected: i64| {
            vec![
                track("video", 1, None, true),
                track("audio", 1, None, false),
                track("audio", 2, None, true),
                track("sub", 1, None, selected == 1),
                track("sub", 2, None, selected == 2),
                track("sub", 3, Some("http://s/1.srt"), selected == 3),
            ]
        };
        let map = map();
        assert_eq!(map.playing(&playing(tracks(3), true)), (Some(4), Some(1)));
        assert_eq!(map.playing(&playing(tracks(1), true)), (Some(4), Some(5)));
        assert_eq!(map.playing(&playing(tracks(1), false)), (Some(4), Some(-1)), "hidden");
        assert_eq!(map.playing(&playing(tracks(0), true)), (Some(4), Some(-1)), "off");

        let id = |kind, index| map.mpv_id(kind, index, &tracks(1));
        assert_eq!(id("audio", 3).as_deref(), Some("1"));
        assert_eq!(id("sub", 6).as_deref(), Some("2"));
        assert_eq!(id("sub", 1).as_deref(), Some("3"));
        assert_eq!(id("sub", 0), None, "it didn't load");
        assert_eq!(id("sub", 3), None, "that is sound");
    }

    #[test]
    fn a_track_the_server_does_not_know_is_not_named() {
        let tracks = vec![track("audio", 3, None, true), track("sub", 1, Some("http://s/9"), true)];
        assert_eq!(map().playing(&playing(tracks, true)), (None, None));
    }

    fn choice(audio: Option<i32>, subtitle: Option<i32>, hidden: Option<i32>) -> TrackChoice {
        TrackChoice { audio, subtitle, hidden_subtitle: hidden }
    }

    #[test]
    fn tracks_inside_the_stream_start_by_their_place() {
        let map = map();
        let start = map.start_tracks(&choice(Some(4), Some(6), None));
        assert_eq!(start.audio_id.as_deref(), Some("2"));
        assert_eq!(start.subtitle_id.as_deref(), Some("2"));
        assert!(!start.subtitle_hidden && start.audio_file.is_none() && start.subtitle_file.is_none());

        // A subtitle file is selected once it is added; mpv shows none until then.
        let start = map.start_tracks(&choice(Some(3), Some(1), None));
        assert_eq!(start.subtitle_id.as_deref(), Some("no"));
        assert_eq!(start.subtitle_file.as_deref(), Some("http://s/1.srt"));

        // Subtitles off: one inside the stream is loaded hidden.
        let start = map.start_tracks(&choice(Some(3), None, Some(6)));
        assert_eq!(start.subtitle_id.as_deref(), Some("2"));
        assert!(start.subtitle_hidden);
        let start = map.start_tracks(&choice(None, None, None));
        assert_eq!((start.audio_id, start.subtitle_id.as_deref()), (None, Some("no")));
    }

    /// The server lists a Ukrainian dub saved as its own file first, then the picture and the
    /// English sound inside the file. mpv knows only the English one until the dub is added.
    #[test]
    fn a_sound_file_plays_once_it_is_added_and_not_the_sound_inside() {
        let map = TrackMap {
            audio: vec![2],
            subtitles: vec![],
            files: vec![("http://s/Audio/f/master.m3u8".into(), 0)],
            drawn: None,
        };
        let start = map.start_tracks(&choice(Some(0), None, None));
        assert_eq!(start.audio_id.as_deref(), Some("no"), "not the English sound meanwhile");
        assert_eq!(start.audio_file.as_deref(), Some("http://s/Audio/f/master.m3u8"));
        // Before, the dub wasn't among the stream's tracks, so mpv's first, English, played.
        assert_eq!(map.start_tracks(&choice(Some(2), None, None)).audio_id.as_deref(), Some("1"));

        // Once added, the dub is named by the server's number both ways.
        let tracks = vec![
            track("audio", 1, None, false),
            track("audio", 2, Some("http://s/Audio/f/master.m3u8"), true),
        ];
        assert_eq!(map.playing(&playing(tracks.clone(), false)), (Some(0), Some(-1)));
        assert_eq!(map.mpv_id("audio", 0, &tracks).as_deref(), Some("2"));
        assert_eq!(map.mpv_id("audio", 2, &tracks).as_deref(), Some("1"));
    }
}

//! Which of mpv's tracks is which of the server's. mpv counts the tracks of each kind inside the
//! stream from 1. The server numbers everything it knows of a version, subtitle files included.

use super::inbuilt_player::{PlayerSnapshot, PlayerTrack};

/// The server's track numbers for one version of a title.
#[derive(Debug, Clone, Default)]
pub struct TrackMap {
    /// Of the tracks inside the stream, in mpv's order.
    pub audio: Vec<i32>,
    pub subtitles: Vec<i32>,
    /// Of the subtitle files next to it, by the address each is loaded from. A file that doesn't
    /// load gets no number from mpv, so their order says nothing.
    pub files: Vec<(String, i32)>,
}

impl TrackMap {
    fn server_index(&self, track: &PlayerTrack) -> Option<i32> {
        if let Some(file) = &track.external_file {
            let mut files = self.files.iter();
            return files.find(|(url, _)| url == file).map(|(_, index)| *index);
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
            None => Some(-1),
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
}

//! The volume the next video starts at: the one the last video was left at, also after a restart.
//!
//! It is read off the player, so it doesn't matter whether the keys, the slider, the mouse wheel,
//! picture-in-picture, the desktop's media controls or a phone turned it. Silence isn't kept: a
//! video that is muted, or turned down to nothing, doesn't leave the next one without sound.

use std::time::{Duration, Instant};

use super::CrustyFinState;
use crate::backend::cache::CacheManager;
use crate::backend::inbuilt_player::PlayerSnapshot;

const VIDEO_VOLUME_KEY: &str = "video_volume";

/// How long the volume stays put before it counts. On the way down to nothing it passes every
/// quieter one, and none of those was chosen.
const SETTLES_AFTER: Duration = Duration::from_millis(700);

/// Up to here, the player's button shows that there is no sound.
const SILENT: f64 = 0.5;

/// mpv is told the volume with one decimal, and says it back that way.
const SAME: f64 = 0.1;

#[derive(Default)]
pub(super) struct VideoVolume {
    /// `None`: nobody has changed it yet, so mpv's own 100% it is.
    kept: Option<f64>,
    /// A volume that was just set, and since when.
    settling: Option<(f64, Instant)>,
}

impl VideoVolume {
    pub(super) fn saved(cache: &CacheManager) -> Self {
        let saved = cache.get_setting(VIDEO_VOLUME_KEY).ok().flatten();
        let kept = saved
            .and_then(|text| text.parse::<f64>().ok())
            .filter(|volume| *volume > SILENT && *volume <= 100.0);
        Self { kept, settling: None }
    }

    pub(super) fn for_next_video(&self) -> Option<f64> {
        self.kept
    }

    /// A video plays at `volume`. Whether that is a new one to save.
    fn plays_at(&mut self, volume: f64, now: Instant) -> bool {
        if !self.is_new(volume) {
            self.settling = None;
            return false;
        }
        match self.settling {
            Some((set, since)) if (set - volume).abs() < SAME => {
                now.duration_since(since) >= SETTLES_AFTER && self.left_at(volume)
            }
            _ => {
                self.settling = Some((volume, now));
                false
            }
        }
    }

    /// A video ends at `volume`, however short a time ago it was set.
    fn left_at(&mut self, volume: f64) -> bool {
        self.settling = None;
        let is_new = self.is_new(volume);
        if is_new {
            self.kept = Some(volume.min(100.0));
        }
        is_new
    }

    fn is_new(&self, volume: f64) -> bool {
        volume > SILENT && (volume - self.kept.unwrap_or(100.0)).abs() >= SAME
    }
}

impl CrustyFinState {
    /// Called over and over while a video plays.
    pub fn video_plays_at(&mut self, snap: &PlayerSnapshot) {
        if self.video_volume.plays_at(snap.volume, Instant::now()) {
            self.save_video_volume();
        }
    }

    /// The video closes, or makes way for the next.
    pub fn video_left_at(&mut self, snap: &PlayerSnapshot) {
        if self.video_volume.left_at(snap.volume) {
            self.save_video_volume();
        }
    }

    fn save_video_volume(&self) {
        let Some(volume) = self.video_volume.kept else {
            return;
        };
        if let Err(err) = self.cache.set_setting(VIDEO_VOLUME_KEY, &format!("{volume:.1}")) {
            log::warn!("could not save the volume of videos: {err:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays at each volume for that many milliseconds, looked at as often as the player does.
    fn play(volume: &mut VideoVolume, steps: &[(f64, u64)]) -> Vec<f64> {
        let (mut now, mut saved) = (Instant::now(), Vec::new());
        for &(at, millis) in steps {
            for _ in 0..millis / 50 {
                if volume.plays_at(at, now) {
                    saved.extend(volume.kept);
                }
                now += Duration::from_millis(50);
            }
        }
        saved
    }

    #[test]
    fn an_untouched_volume_is_never_kept() {
        let mut volume = VideoVolume::default();
        assert!(play(&mut volume, &[(100.0, 5000)]).is_empty());
        assert!(!volume.left_at(100.0));
        assert_eq!(volume.for_next_video(), None);
    }

    #[test]
    fn a_volume_is_saved_once_it_stays() {
        let mut volume = VideoVolume::default();
        let steps = [(100.0, 1000), (80.0, 100), (60.0, 100), (40.0, 5000)];
        assert_eq!(play(&mut volume, &steps), [40.0]);
        assert_eq!(volume.for_next_video(), Some(40.0));
        // Back to 100% is a choice too.
        assert_eq!(play(&mut volume, &[(100.0, 5000)]), [100.0]);
        assert_eq!(volume.for_next_video(), Some(100.0));
    }

    #[test]
    fn turned_down_to_nothing_the_volume_before_stays() {
        let mut volume = VideoVolume::default();
        let steps = [(60.0, 2000), (30.0, 100), (5.0, 100), (0.0, 5000)];
        assert_eq!(play(&mut volume, &steps), [60.0]);
        assert!(!volume.left_at(0.0));
        assert_eq!(volume.for_next_video(), Some(60.0));
    }

    #[test]
    fn a_video_closed_right_after_a_change_still_counts() {
        let mut volume = VideoVolume::default();
        assert!(play(&mut volume, &[(35.0, 100)]).is_empty());
        assert!(volume.left_at(35.0));
        assert_eq!(volume.for_next_video(), Some(35.0));
    }

    #[test]
    fn what_mpv_rounds_is_no_change() {
        let mut volume = VideoVolume::default();
        assert!(volume.left_at(66.66));
        assert!(play(&mut volume, &[(66.7, 5000)]).is_empty());
    }

    #[test]
    fn it_outlasts_the_app_and_a_damaged_value_is_ignored() {
        let folder = std::env::temp_dir().join(format!("crustyfin-volume-{}", std::process::id()));
        let cache = CacheManager::new(&folder).unwrap();
        assert_eq!(VideoVolume::saved(&cache).for_next_video(), None);
        for (text, expected) in [
            ("42.5", Some(42.5)),
            ("100.0", Some(100.0)),
            ("0", None),
            ("-5", None),
            ("150", None),
            ("NaN", None),
            ("loud", None),
            ("", None),
        ] {
            cache.set_setting(VIDEO_VOLUME_KEY, text).unwrap();
            assert_eq!(VideoVolume::saved(&cache).for_next_video(), expected, "{text:?}");
        }
        drop(cache);
        let _ = std::fs::remove_dir_all(&folder);
    }
}

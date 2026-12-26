//! How the Android app's player behaves on this device. The desktop's player has its own settings.

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::cache::CacheManager;
use crate::models::MediaSegmentKind;

const KEY: &str = "player_preferences";

/// How far one step back or ahead can go, in seconds.
pub const STEP_SECS: [u32; 6] = [5, 10, 15, 20, 30, 60];
/// How long a skip button can show by itself, in seconds.
pub const OFFER_SECS: [u32; 5] = [3, 5, 10, 15, 30];

/// The parts of a video that get a skip button.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SkipOffer {
    /// Also recaps, previews and ads.
    #[default]
    All,
    IntrosAndCredits,
    Intros,
    Nothing,
}

impl SkipOffer {
    pub fn covers(self, kind: MediaSegmentKind) -> bool {
        match self {
            Self::All => true,
            Self::IntrosAndCredits => {
                matches!(kind, MediaSegmentKind::Intro | MediaSegmentKind::Outro)
            }
            Self::Intros => kind == MediaSegmentKind::Intro,
            Self::Nothing => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlayerPreferences {
    /// Swiping up and down changes the brightness on the left and the volume on the right.
    pub swipe_levels: bool,
    pub swipe_seek: bool,
    pub pinch_zoom: bool,
    /// Holding a finger on one side goes to the chapter before or after.
    pub hold_chapters: bool,
    pub remember_brightness: bool,
    /// The one remembered, from 0 to 1.
    pub brightness: Option<f32>,
    /// Videos begin without black bars, cut off at the sides instead.
    pub start_filled: bool,
    pub back_secs: u32,
    pub forward_secs: u32,
    pub chapter_marks: bool,
    pub skip_offer: SkipOffer,
    pub skip_offer_secs: u32,
    /// Skip the credits without asking. Intros are in
    /// [`UserMediaPreferences`](crate::models::UserMediaPreferences), as on the desktop.
    pub skip_credits: bool,
    /// Small pictures of where a seek goes, and whether swipes show them too.
    pub seek_pictures: bool,
    pub swipe_pictures: bool,
}

impl Default for PlayerPreferences {
    fn default() -> Self {
        Self {
            swipe_levels: true,
            swipe_seek: true,
            pinch_zoom: true,
            hold_chapters: true,
            remember_brightness: false,
            brightness: None,
            start_filled: false,
            back_secs: 10,
            forward_secs: 10,
            chapter_marks: true,
            skip_offer: SkipOffer::All,
            skip_offer_secs: 10,
            skip_credits: false,
            seek_pictures: true,
            swipe_pictures: true,
        }
    }
}

impl PlayerPreferences {
    pub fn load(cache: &CacheManager) -> Self {
        let saved = cache.get_setting(KEY).ok().flatten();
        saved
            .and_then(|s| serde_json::from_str::<Self>(&s).ok())
            .unwrap_or_default()
            .normalized()
    }

    pub fn save(&self, cache: &CacheManager) -> Result<()> {
        cache.set_setting(KEY, &serde_json::to_string(&self.clone().normalized())?)
    }

    fn normalized(mut self) -> Self {
        let usual = Self::default();
        for (secs, usual, allowed) in [
            (&mut self.back_secs, usual.back_secs, &STEP_SECS[..]),
            (&mut self.forward_secs, usual.forward_secs, &STEP_SECS[..]),
            (
                &mut self.skip_offer_secs,
                usual.skip_offer_secs,
                &OFFER_SECS[..],
            ),
        ] {
            if !allowed.contains(secs) {
                *secs = usual;
            }
        }
        self.brightness = self
            .brightness
            .filter(|b| self.remember_brightness && b.is_finite())
            .map(|b| b.clamp(0.0, 1.0));
        self
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn memory_cache() -> CacheManager {
        let secrets = Arc::new(crate::secrets::PlainStore);
        CacheManager::new_in_memory_with_secrets(std::env::temp_dir(), secrets).unwrap()
    }

    #[test]
    fn choices_are_kept_and_what_makes_no_sense_isnt() {
        let cache = memory_cache();
        assert_eq!(PlayerPreferences::load(&cache), Default::default());
        let chosen = PlayerPreferences {
            forward_secs: 15,
            skip_offer: SkipOffer::IntrosAndCredits,
            remember_brightness: true,
            brightness: Some(0.3),
            ..Default::default()
        };
        chosen.save(&cache).unwrap();
        assert_eq!(PlayerPreferences::load(&cache), chosen);

        // Saved by another version: what it doesn't say or can't mean is as usual.
        cache
            .set_setting(KEY, r#"{"backSecs":0,"forwardSecs":5,"brightness":0.5}"#)
            .unwrap();
        let read = PlayerPreferences::load(&cache);
        assert_eq!((read.back_secs, read.forward_secs), (10, 5));
        assert_eq!(read.brightness, None, "it isn't to be remembered");
    }
}

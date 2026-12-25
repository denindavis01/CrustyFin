//! What the player offers while it plays: skipping an intro, the credits or a recap, and going on
//! to the next episode. It is told the position a few times a second and says what to show.

use crate::models::{
    CHOSEN_LEAD_SECS, MediaSegment, MediaSegmentKind, active_skip_segment, up_next_window,
};

/// How long after reaching a segment its button shows by itself. Later it comes with the controls.
const PROMPT_SECS: f64 = 10.0;
/// How long after an automatic skip it can be taken back.
const NOTICE_SECS: f64 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cue {
    /// A part that can be skipped, by going to `to_secs`.
    Skip {
        kind: MediaSegmentKind,
        to_secs: f64,
        /// It was just reached, so offer it even when the controls are hidden.
        fresh: bool,
    },
    /// It was skipped without asking. `back_to_secs` is where it began.
    Skipped {
        kind: MediaSegmentKind,
        back_to_secs: f64,
    },
    /// The next episode, and the seconds until it starts by itself, if it will.
    UpNext { starts_in: Option<f64> },
}

/// What to do at one moment.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Moment {
    pub cue: Option<Cue>,
    /// Go here: an intro is skipped on its own.
    pub seek_to: Option<f64>,
    /// The countdown is over: start the next episode.
    pub play_next: bool,
}

#[derive(Debug, Default)]
pub struct Cues {
    segments: Vec<MediaSegment>,
    /// Skip intros without asking.
    pub auto_skip: bool,
    /// Start the next episode without asking.
    pub auto_play: bool,
    pub has_next: bool,
    /// The viewer wants to see the end of this one.
    pub stay: bool,
    /// Where the viewer last went. What is there is what they want to see.
    chosen: Option<f64>,
    /// The segment the playhead is in, and where it was reached.
    entered: Option<(usize, f64)>,
    /// Segments skipped without asking. Going back to one doesn't skip it again.
    auto_skipped: Vec<usize>,
    /// The one skipped last, until the viewer goes back to it.
    notice: Option<usize>,
}

impl Cues {
    /// The parts to skip are known now.
    pub fn know(&mut self, segments: Vec<MediaSegment>) {
        self.segments = segments;
        self.entered = None;
    }

    /// The viewer went here, other than by skipping a part.
    pub fn went_to(&mut self, pos: f64) {
        self.chosen = Some(pos);
    }

    /// What to show at `pos`, and what to do if the player `may_move` by itself now. It may not
    /// while it is paused or the viewer is seeking.
    pub fn at(&mut self, pos: f64, duration: f64, may_move: bool) -> Moment {
        let active = active_skip_segment(&self.segments, pos);
        if self.entered.map(|(i, _)| i) != active {
            self.entered = active.map(|i| (i, pos));
        }
        self.notice.take_if(|i| Some(*i) == active);
        if let Some(i) = active
            && let Some(segment) = self.segments.get(i).copied()
            && self.auto_skip
            && may_move
            && segment.kind == MediaSegmentKind::Intro
            && !self.auto_skipped.contains(&i)
            && !self.chosen.is_some_and(|at| {
                at >= segment.start_secs - CHOSEN_LEAD_SECS && at < segment.end_secs
            })
        {
            self.auto_skipped.push(i);
            self.notice = Some(i);
            self.entered = None;
            return Moment {
                cue: Some(skipped(segment)),
                seek_to: Some(segment.end_secs),
                play_next: false,
            };
        }
        if let Some(moment) = self.up_next(pos, duration, may_move) {
            return moment;
        }
        let just_skipped = self
            .notice
            .map(|i| self.segments[i])
            .filter(|s| pos >= s.end_secs - 0.5 && pos < s.end_secs + NOTICE_SECS);
        let cue = match (self.entered, just_skipped) {
            (Some((i, since)), _) => Some(Cue::Skip {
                kind: self.segments[i].kind,
                to_secs: self.segments[i].end_secs,
                fresh: pos - since < PROMPT_SECS,
            }),
            (None, Some(segment)) => Some(skipped(segment)),
            (None, None) => None,
        };
        Moment {
            cue,
            ..Default::default()
        }
    }

    fn up_next(&self, pos: f64, duration: f64, may_move: bool) -> Option<Moment> {
        if !self.has_next || self.stay {
            return None;
        }
        let window = up_next_window(&self.segments, duration)?;
        if pos < window.show_at_secs {
            return None;
        }
        // Those who go there themselves want to see the rest, such as the preview after the credits.
        let starts_at = if self
            .chosen
            .is_some_and(|at| at >= window.show_at_secs - CHOSEN_LEAD_SECS)
        {
            duration
        } else {
            window.autoplay_at_secs
        };
        // A countdown that ends with the file is ended by the file.
        let ends_early = starts_at < duration - 0.5;
        Some(Moment {
            cue: Some(Cue::UpNext {
                starts_in: self.auto_play.then(|| (starts_at - pos).max(0.0)),
            }),
            seek_to: None,
            play_next: self.auto_play && may_move && ends_early && pos >= starts_at - 0.25,
        })
    }

    /// Whether the end of this one starts the next episode.
    pub fn goes_on(&self) -> bool {
        self.has_next && self.auto_play && !self.stay
    }
}

fn skipped(segment: MediaSegment) -> Cue {
    Cue::Skipped {
        kind: segment.kind,
        back_to_secs: segment.start_secs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use MediaSegmentKind::{Intro, Outro, Recap};

    fn segment(kind: MediaSegmentKind, start_secs: f64, end_secs: f64) -> MediaSegment {
        MediaSegment {
            kind,
            start_secs,
            end_secs,
        }
    }

    fn episode() -> Cues {
        Cues {
            segments: vec![
                segment(Recap, 0.0, 30.0),
                segment(Intro, 60.0, 150.0),
                segment(Outro, 1300.0, 1380.0),
            ],
            has_next: true,
            ..Default::default()
        }
    }

    fn skip(kind: MediaSegmentKind, to_secs: f64, fresh: bool) -> Option<Cue> {
        Some(Cue::Skip {
            kind,
            to_secs,
            fresh,
        })
    }

    /// Plays from `from` to `to`, and returns what was offered at the end.
    fn play(cues: &mut Cues, from: f64, to: f64) -> Moment {
        let mut last = Moment::default();
        let mut pos = from;
        while pos <= to {
            last = cues.at(pos, 1400.0, true);
            assert_eq!((last.seek_to, last.play_next), (None, false), "at {pos}");
            pos += 0.25;
        }
        last
    }

    #[test]
    fn a_skip_is_offered_in_a_segment_and_by_itself_only_at_first() {
        let mut cues = episode();
        assert_eq!(play(&mut cues, 0.0, 5.0).cue, skip(Recap, 30.0, true));
        assert_eq!(play(&mut cues, 5.25, 28.0).cue, skip(Recap, 30.0, false));
        assert_eq!(play(&mut cues, 28.25, 59.0).cue, None);
        assert_eq!(play(&mut cues, 59.25, 61.0).cue, skip(Intro, 150.0, true));
        // Jumping into the middle of it counts as reaching it.
        assert_eq!(cues.at(400.0, 1400.0, true).cue, None);
        assert_eq!(cues.at(100.0, 1400.0, true).cue, skip(Intro, 150.0, true));
    }

    #[test]
    fn an_intro_skips_itself_once_and_can_be_taken_back() {
        let mut cues = Cues {
            auto_skip: true,
            ..episode()
        };
        assert_eq!(
            play(&mut cues, 0.0, 59.75).cue,
            None,
            "only intros skip themselves"
        );
        let undo = Some(Cue::Skipped {
            kind: Intro,
            back_to_secs: 60.0,
        });
        let moment = cues.at(60.0, 1400.0, true);
        assert_eq!((moment.cue, moment.seek_to), (undo, Some(150.0)));
        assert_eq!(play(&mut cues, 150.0, 155.0).cue, undo);
        assert_eq!(play(&mut cues, 155.25, 157.0).cue, None);
        // Back to its start: it plays, and offers the button instead.
        assert_eq!(play(&mut cues, 60.0, 62.0).cue, skip(Intro, 150.0, true));
        // It wasn't skipped this time.
        play(&mut cues, 62.25, 149.75);
        assert_eq!(play(&mut cues, 150.0, 152.0).cue, None);
    }

    #[test]
    fn a_seek_into_an_intro_is_left_alone() {
        let mut cues = Cues {
            auto_skip: true,
            ..episode()
        };
        cues.went_to(90.0);
        let moment = cues.at(90.0, 1400.0, true);
        assert_eq!(
            (moment.seek_to, moment.cue),
            (None, skip(Intro, 150.0, true))
        );
    }

    #[test]
    fn choosing_the_intro_isnt_skipping_the_recap_before_it() {
        let recap = || Cues {
            segments: vec![segment(Recap, 0.0, 60.0), segment(Intro, 60.0, 150.0)],
            auto_skip: true,
            ..Default::default()
        };
        // Both lead to the same place.
        let mut cues = recap();
        play(&mut cues, 0.0, 5.0);
        assert_eq!(cues.at(60.0, 1400.0, true).seek_to, Some(150.0));

        let mut cues = recap();
        play(&mut cues, 0.0, 5.0);
        // Its chapter can begin a little before the server's mark.
        cues.went_to(58.5);
        assert_eq!(play(&mut cues, 58.5, 62.0).cue, skip(Intro, 150.0, true));
    }

    #[test]
    fn nothing_moves_while_paused_or_seeking() {
        let mut cues = Cues {
            auto_play: true,
            auto_skip: true,
            ..episode()
        };
        assert_eq!(cues.at(61.0, 1400.0, false).seek_to, None);
        assert_eq!(cues.at(61.0, 1400.0, true).seek_to, Some(150.0));
        assert!(!cues.at(1390.0, 1400.0, false).play_next);
    }

    #[test]
    fn a_preview_chosen_after_the_credits_plays() {
        let mut cues = Cues {
            auto_play: true,
            ..episode()
        };
        cues.went_to(1380.0);
        let moment = cues.at(1380.0, 1400.0, true);
        let cue = Some(Cue::UpNext {
            starts_in: Some(20.0),
        });
        assert_eq!((moment.cue, moment.play_next), (cue, false));
        assert!(cues.goes_on(), "at the end of the file");
    }

    #[test]
    fn an_intro_at_the_very_start_is_skipped_once_it_is_known() {
        let mut cues = Cues {
            auto_skip: true,
            ..Default::default()
        };
        assert_eq!(play(&mut cues, 0.0, 1.5), Moment::default());
        cues.know(vec![segment(Intro, 0.0, 90.0)]);
        assert_eq!(cues.at(1.75, 1400.0, true).seek_to, Some(90.0));
        // Going back to it doesn't skip it again.
        assert_eq!(cues.at(0.0, 1400.0, true).seek_to, None);
    }

    #[test]
    fn the_next_episode_counts_down_over_the_credits() {
        let mut cues = Cues {
            auto_play: true,
            ..episode()
        };
        assert_eq!(play(&mut cues, 1290.0, 1299.75).cue, None);
        let left = |m: Moment| match m.cue {
            Some(Cue::UpNext { starts_in }) => starts_in,
            other => panic!("{other:?}"),
        };
        assert_eq!(left(cues.at(1300.0, 1400.0, true)), Some(15.0));
        assert_eq!(left(cues.at(1310.0, 1400.0, true)), Some(5.0));
        assert!(cues.at(1314.8, 1400.0, true).play_next);
        assert!(cues.goes_on());

        // Staying gives the credits their own button back.
        cues.stay = true;
        assert_eq!(
            cues.at(1315.0, 1400.0, true).cue,
            skip(Outro, 1380.0, false)
        );
        assert!(!cues.goes_on());
    }

    #[test]
    fn without_credits_or_autoplay_the_next_episode_waits() {
        let mut cues = Cues {
            segments: vec![],
            auto_play: true,
            has_next: true,
            ..Default::default()
        };
        assert_eq!(cues.at(1370.0, 1400.0, true).cue, None);
        let moment = cues.at(1399.9, 1400.0, true);
        assert!(
            moment.cue.is_some() && !moment.play_next,
            "the end of the file starts it"
        );
        cues.auto_play = false;
        assert_eq!(
            cues.at(1390.0, 1400.0, true).cue,
            Some(Cue::UpNext { starts_in: None })
        );
        assert!(!cues.goes_on());
        cues.has_next = false;
        assert_eq!(cues.at(1390.0, 1400.0, true).cue, None);
    }
}

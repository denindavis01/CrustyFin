//! The chapters of a title. An episode's often say where its intro and credits are, which stands
//! in for the server when it doesn't know.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::i18n::trf;
use crate::models::{MediaSegment, MediaSegmentKind};

const TICKS_PER_SECOND: f64 = 10_000_000.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Chapter {
    pub name: String,
    pub start_secs: f64,
}

/// The chapters of an item as Jellyfin sends it. One alone says nothing and is left out.
pub fn parse_chapters(item: &Value) -> Vec<Chapter> {
    let mut chapters: Vec<_> = item["Chapters"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            Some(Chapter {
                name: c["Name"].as_str().unwrap_or_default().trim().to_owned(),
                start_secs: c["StartPositionTicks"].as_f64()?.max(0.0) / TICKS_PER_SECOND,
            })
        })
        .collect();
    chapters.sort_by(|a, b| a.start_secs.total_cmp(&b.start_secs));
    chapters.dedup_by(|b, a| b.start_secs - a.start_secs < 0.5);
    if chapters.len() < 2 {
        chapters.clear();
    }
    for (i, chapter) in chapters.iter_mut().enumerate() {
        if chapter.name.is_empty() {
            chapter.name = trf("Chapter {}", &[&(i + 1)]);
        }
    }
    chapters
}

/// What an episode's chapter is by its name, and how long such a part can be.
fn kind_of(name: &str) -> Option<(MediaSegmentKind, f64)> {
    use MediaSegmentKind::{Intro, Outro, Preview, Recap};
    let name = name.to_lowercase();
    // "03. Opening Credits"
    let name = name.trim_start_matches(|c: char| c.is_ascii_digit() || " .:-".contains(c));
    Some(match name.trim_end() {
        "intro" | "op" | "opening" | "opening credits" | "opening titles" | "opening theme"
        | "main title" | "main titles" | "title sequence" | "theme song" => (Intro, 240.0),
        "recap" | "previously" => (Recap, 300.0),
        n if n.starts_with("previously on") => (Recap, 300.0),
        // Alone this can also be how the story ends, which takes longer.
        "ed" | "ending" | "ending theme" => (Outro, 300.0),
        "outro" | "ending credits" | "end credits" | "end titles" | "closing credits"
        | "credits" => (Outro, 900.0),
        "preview" | "next episode" | "next episode preview" | "next time" => (Preview, 300.0),
        _ => return None,
    })
}

/// Adds the parts to skip that an episode's chapters name and the server didn't tell of.
pub fn add_skips(segments: &mut Vec<MediaSegment>, chapters: &[Chapter], duration_secs: f64) {
    if duration_secs <= 0.0 {
        return;
    }
    let late = |kind| matches!(kind, MediaSegmentKind::Outro | MediaSegmentKind::Preview);
    // The next episode starts during the credits, so no more of the story may follow them.
    let ends = chapters.iter().skip(1).map(|c| c.start_secs);
    let parts: Vec<_> = chapters.iter().zip(ends.chain([duration_secs])).collect();
    let story = parts.iter().rposition(|(c, end_secs)| {
        !kind_of(&c.name)
            .is_some_and(|(kind, longest)| late(kind) && end_secs - c.start_secs <= longest)
    });
    let mut named: Vec<_> = parts
        .into_iter()
        .enumerate()
        .filter_map(|(i, (chapter, end_secs))| {
            let (kind, longest) = kind_of(&chapter.name)?;
            let start_secs = chapter.start_secs;
            let late = late(kind);
            // "Credits" at the start aren't the ones at the end.
            let in_place =
                (start_secs >= duration_secs * 0.5) == late && (!late || Some(i) > story);
            let fits = (5.0..=longest).contains(&(end_secs - start_secs));
            let known = segments
                .iter()
                .any(|s| s.kind == kind || s.start_secs < end_secs && start_secs < s.end_secs);
            (in_place && fits && !known).then_some(MediaSegment {
                kind,
                start_secs,
                end_secs,
            })
        })
        .collect();
    // With an "Intro" before the "Opening", the first is a scene.
    let intro = |s: &MediaSegment| s.kind == MediaSegmentKind::Intro;
    if let Some(theme) = named.iter().rfind(|s| intro(s)).copied() {
        named.retain(|s| !intro(s) || *s == theme);
    }
    segments.extend(named);
    segments.sort_by(|a, b| a.start_secs.total_cmp(&b.start_secs));
}

#[cfg(test)]
mod tests {
    use super::*;
    use MediaSegmentKind::{Intro, Outro, Preview};
    use serde_json::json;

    fn chapters(all: &[(&str, f64)]) -> Vec<Chapter> {
        let ticks = |s: f64| (s * TICKS_PER_SECOND) as i64;
        let all: Vec<_> = all
            .iter()
            .map(|(name, at)| json!({ "Name": name, "StartPositionTicks": ticks(*at) }))
            .collect();
        parse_chapters(&json!({ "Chapters": all }))
    }

    fn skips(all: &[(&str, f64)], known: &[MediaSegment]) -> Vec<(MediaSegmentKind, f64, f64)> {
        let mut segments = known.to_vec();
        add_skips(&mut segments, &chapters(all), 1483.0);
        segments
            .iter()
            .map(|s| (s.kind, s.start_secs, s.end_secs))
            .collect()
    }

    const ANIME: [(&str, f64); 6] = [
        ("Prologue", 0.0),
        ("Opening Credits", 49.0),
        ("Part 1", 139.0),
        ("Part 2", 745.0),
        ("Ending Credits", 1357.0),
        ("Next Episode Preview", 1452.0),
    ];

    #[test]
    fn chapters_come_in_order_and_one_alone_says_nothing() {
        let found = chapters(&[("B", 60.0), ("A", 0.0), ("A again", 0.2), ("", 90.0)]);
        let names: Vec<_> = found.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["A", "B", "Chapter 3"]);
        assert!(chapters(&[("Chapter 1", 0.0)]).is_empty());
        assert!(parse_chapters(&json!({})).is_empty());
    }

    #[test]
    fn named_chapters_say_what_to_skip() {
        assert_eq!(
            skips(&ANIME, &[]),
            [
                (Intro, 49.0, 139.0),
                (Outro, 1357.0, 1452.0),
                (Preview, 1452.0, 1483.0)
            ]
        );
        let numbered = [("1. Start", 0.0), ("02 - Intro", 30.0), ("3. Then", 65.0)];
        assert_eq!(skips(&numbered, &[]), [(Intro, 30.0, 65.0)]);
    }

    #[test]
    fn of_two_intros_the_first_is_a_scene() {
        let all = [("Intro", 0.0), ("Opening", 95.0), ("Part A", 185.0)];
        assert_eq!(skips(&all, &[]), [(Intro, 95.0, 185.0)]);
    }

    #[test]
    fn credits_with_more_of_the_story_after_them_are_no_end() {
        let mut all = ANIME;
        all[5].0 = "Epilogue";
        assert_eq!(skips(&all, &[]), [(Intro, 49.0, 139.0)]);
        // This "Ending" is too long to be anything else.
        let all = [("Part A", 0.0), ("Credits", 900.0), ("Ending", 960.0)];
        assert_eq!(skips(&all, &[]), []);
    }

    #[test]
    fn what_the_server_knows_comes_first() {
        let intro = MediaSegment {
            kind: Intro,
            start_secs: 50.0,
            end_secs: 140.0,
        };
        let found = skips(&ANIME, &[intro]);
        assert_eq!(found[0], (Intro, 50.0, 140.0));
        assert_eq!(found.len(), 3, "{found:?}");
    }

    #[test]
    fn chapters_that_can_only_be_something_else_are_left_alone() {
        // Credits at the start, an "opening" of ten minutes, and names that only begin alike.
        let all = [
            ("Credits", 0.0),
            ("Opening", 60.0),
            ("Closing in", 700.0),
            ("The end of days", 900.0),
            ("Ending the war", 1300.0),
        ];
        assert_eq!(skips(&all, &[]), []);
    }
}

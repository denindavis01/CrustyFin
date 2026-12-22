//! Building Home and the catalogs from what each server returned.

use std::collections::HashMap;

use super::catalog::build_hero_spotlight;
use super::pool::{MemberSnapshot, RECENT_KIND_LIMIT, RECENT_LIMIT, RESUME_LIMIT};
use crate::federation;
use crate::models::{HiddenNextUp, LibraryView, MediaItem, visible_next_up};

/// What [`merge_library`] reads.
pub struct MergeInputs<'a> {
    /// The ids of the servers being shown, the signed-in one first.
    pub order: &'a [String],
    /// Each server's latest load. A server without one yet is left out.
    pub snapshots: &'a HashMap<String, MemberSnapshot>,
    pub hidden_next_up: &'a [HiddenNextUp],
    /// Orders the spotlight, so each launch looks fresh without changing while the app is open.
    pub launch_seed: u64,
}

/// The Home rows, catalogs and library tabs, ready to show.
#[derive(Debug, Clone, Default)]
pub struct MergedLibrary {
    pub views: Vec<LibraryView>,
    pub continue_watching: Vec<MediaItem>,
    pub next_up: Vec<MediaItem>,
    pub recent: Vec<MediaItem>,
    pub recent_movies: Vec<MediaItem>,
    pub recent_shows: Vec<MediaItem>,
    pub movies: Vec<MediaItem>,
    pub shows: Vec<MediaItem>,
    pub youtube: Vec<MediaItem>,
    pub hero: Vec<MediaItem>,
}

/// Build the Home rows, catalogs and library tabs from the servers' latest snapshots. With
/// one server this is that server's lists as they came.
pub fn merge_library(inputs: MergeInputs) -> MergedLibrary {
    let MergeInputs {
        order,
        snapshots,
        hidden_next_up,
        launch_seed,
    } = inputs;
    let snaps: Vec<&MemberSnapshot> = order.iter().filter_map(|id| snapshots.get(id)).collect();
    let primary_id = order.first().cloned().unwrap_or_default();
    let mut out = MergedLibrary::default();
    if order.len() == 1 && snaps.len() == 1 {
        let s = snaps[0].clone();
        out.views = s.views;
        out.continue_watching = federation::merge_resume(vec![s.continue_watching]);
        out.next_up = federation::merge_next_up(vec![visible_next_up(&s.next_up, hidden_next_up)]);
        out.recent = federation::merge_recent(vec![s.recent], RECENT_LIMIT);
        out.recent_movies = federation::merge_recent(vec![s.recent_movies], RECENT_KIND_LIMIT);
        out.recent_shows = federation::merge_recent(vec![s.recent_shows], RECENT_KIND_LIMIT);
        out.movies = federation::merge_catalog(vec![s.movies]);
        out.shows = federation::merge_catalog(vec![s.shows]);
        out.youtube = s.youtube;
    } else {
        let lists = |f: fn(&MemberSnapshot) -> &Vec<MediaItem>| -> Vec<Vec<MediaItem>> {
            snaps.iter().map(|s| f(s).clone()).collect()
        };
        out.views = federation::merge_views(
            snaps
                .iter()
                .map(|s| (s.tag.clone(), s.views.clone()))
                .collect(),
            &primary_id,
        );
        out.continue_watching = federation::merge_resume(lists(|s| &s.continue_watching));
        out.next_up = federation::merge_next_up(
            snaps
                .iter()
                .map(|s| visible_next_up(&s.next_up, hidden_next_up))
                .collect(),
        );
        out.recent = federation::merge_recent(lists(|s| &s.recent), RECENT_LIMIT);
        out.recent_movies =
            federation::merge_recent(lists(|s| &s.recent_movies), RECENT_KIND_LIMIT);
        out.recent_shows = federation::merge_recent(lists(|s| &s.recent_shows), RECENT_KIND_LIMIT);
        out.movies = federation::merge_catalog(lists(|s| &s.movies));
        federation::sort_by_title(&mut out.movies);
        out.shows = federation::merge_catalog(lists(|s| &s.shows));
        federation::sort_by_title(&mut out.shows);
        out.youtube = lists(|s| &s.youtube).into_iter().flatten().collect();
        federation::sort_by_title(&mut out.youtube);
    }
    out.continue_watching.truncate(RESUME_LIMIT);
    out.next_up.truncate(RESUME_LIMIT);
    out.hero = build_hero_spotlight(&out.recent, &out.movies, &out.shows, launch_seed);
    out
}

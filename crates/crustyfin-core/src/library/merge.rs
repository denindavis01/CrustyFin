//! Building Home and the catalogs from what each server returned.

use std::collections::HashMap;

use super::catalog::build_hero_spotlight;
use super::pool::{MemberSnapshot, RECENT_KIND_LIMIT, RECENT_LIMIT, RESUME_LIMIT};
use super::recent::{LibraryRow, add_watched_copies, library_rows};
use crate::federation;
use crate::models::{HiddenNextUp, LibraryView, MediaItem, visible_next_up};

/// What [`merge_library`] reads.
pub struct MergeInputs<'a> {
    /// The ids of the servers being shown, the signed-in one first.
    pub order: &'a [String],
    /// Each server's latest load. A server without one yet is left out.
    pub snapshots: &'a HashMap<String, MemberSnapshot>,
    pub hidden_next_up: &'a [HiddenNextUp],
    /// Every movie library in one tab and every show library in another, whatever their names.
    pub combine_by_kind: bool,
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
    /// One for each library, empty unless Home has rows for them.
    pub recent_libraries: Vec<LibraryRow>,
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
        combine_by_kind,
        launch_seed,
    } = inputs;
    let snaps: Vec<&MemberSnapshot> = order.iter().filter_map(|id| snapshots.get(id)).collect();
    let primary_id = order.first().cloned().unwrap_or_default();
    let mut out = MergedLibrary::default();
    if order.len() == 1 && snaps.len() == 1 {
        let s = snaps[0].clone();
        out.views = if combine_by_kind {
            federation::merge_views(vec![(s.tag, s.views)], &primary_id, true)
        } else {
            s.views
        };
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
            combine_by_kind,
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
    out.next_up = federation::exclude_resumable_next_up(out.next_up, &out.continue_watching);
    out.continue_watching.truncate(RESUME_LIMIT);
    out.next_up.truncate(RESUME_LIMIT);
    out.recent_libraries = library_rows(order, snapshots);
    let recent = [
        &mut out.recent,
        &mut out.recent_movies,
        &mut out.recent_shows,
    ];
    let of_libraries = out.recent_libraries.iter_mut().map(|row| &mut row.items);
    add_watched_copies(
        recent.into_iter().chain(of_libraries).flatten(),
        out.movies.iter().chain(&out.shows),
    );
    out.hero = build_hero_spotlight(&out.recent, &out.movies, &out.shows, launch_seed);
    out
}

#[cfg(test)]
mod tests {
    use super::super::goldens::{MERGE_CASES, merge_case};
    use super::*;

    /// The tabs, as `name: libraries in it`.
    fn tabs(order: &[&str], loaded: &[&str], combine_by_kind: bool) -> Vec<String> {
        let (order, snapshots) = merge_case(order, loaded);
        let merged = merge_library(MergeInputs {
            order: &order,
            snapshots: &snapshots,
            hidden_next_up: &[],
            combine_by_kind,
            launch_seed: 1,
        });
        let sources = |v: &LibraryView| {
            let ids: Vec<_> = v.federated_sources.iter().map(|s| &*s.view_id).collect();
            ids.join(" ")
        };
        let views = merged.views.iter();
        views
            .map(|v| format!("{}: {}", v.name, sources(v)))
            .collect()
    }

    #[test]
    fn libraries_combine_by_kind_with_one_server_or_several() {
        let mut one = merge_case(&["a"], &["a"]);
        let snap = one.1.get_mut("srv-a").unwrap();
        let mut kids = snap.views[0].clone();
        (kids.id, kids.name) = ("a-kids".into(), "Kids".into());
        snap.views.push(kids);
        let names = |combine_by_kind| -> Vec<String> {
            merge_library(MergeInputs {
                order: &one.0,
                snapshots: &one.1,
                hidden_next_up: &[],
                combine_by_kind,
                launch_seed: 1,
            })
            .views
            .into_iter()
            .map(|v| v.name)
            .collect()
        };
        assert_eq!(names(false), ["Movies", "Shows", "YouTube", "Kids"]);
        assert_eq!(names(true), ["Movies", "Shows", "YouTube"]);

        for (_, order, loaded) in MERGE_CASES {
            let combined = tabs(order, loaded, true);
            assert!(combined.len() >= 3, "{combined:?}");
            if loaded.len() == 2 {
                assert_eq!(combined[0], "Movies: a-v1 b-v1");
                assert_eq!(combined[1], "Shows: a-v2 b-v2");
            }
        }
    }

    #[test]
    fn partly_played_episodes_stay_in_continue_watching_only() {
        let (order, mut snapshots) = merge_case(&["a"], &["a"]);
        let snap = snapshots.get_mut("srv-a").unwrap();

        let mut ep_resuming = snap.next_up[0].clone();
        ep_resuming.id = "ep-resuming".into();
        ep_resuming.title = "In Progress".into();
        ep_resuming.playback_position_seconds = Some(420);

        let mut ep_unplayed = snap.next_up[0].clone();
        ep_unplayed.id = "ep-unplayed".into();
        ep_unplayed.title = "Unplayed Next".into();
        ep_unplayed.episode_number = Some(99);
        ep_unplayed.playback_position_seconds = None;

        snap.continue_watching.push(ep_resuming.clone());
        snap.next_up = vec![ep_resuming, ep_unplayed];

        let merged = merge_library(MergeInputs {
            order: &order,
            snapshots: &snapshots,
            hidden_next_up: &[],
            combine_by_kind: false,
            launch_seed: 1,
        });

        assert!(
            merged
                .continue_watching
                .iter()
                .any(|i| i.id == "ep-resuming")
        );
        assert!(!merged.next_up.iter().any(|i| i.id == "ep-resuming"));
        assert!(merged.next_up.iter().any(|i| i.id == "ep-unplayed"));
    }

    #[test]
    fn federated_next_up_drops_episode_already_in_continue_watching() {
        let (order, mut snapshots) = merge_case(&["a", "b"], &["a", "b"]);

        let mut ep_a = snapshots["srv-a"].next_up[0].clone();
        ep_a.id = "a-ep-s1e2".into();
        ep_a.series_title = Some("Shared Show".into());
        ep_a.season_number = Some(1);
        ep_a.episode_number = Some(2);
        ep_a.playback_position_seconds = Some(300);

        let mut ep_b = snapshots["srv-b"].next_up[0].clone();
        ep_b.id = "b-ep-s1e2".into();
        ep_b.series_title = Some("Shared Show".into());
        ep_b.season_number = Some(1);
        ep_b.episode_number = Some(2);
        ep_b.playback_position_seconds = None;

        let mut other_b = snapshots["srv-b"].next_up[0].clone();
        other_b.id = "b-ep-other".into();
        other_b.series_title = Some("Other Show".into());
        other_b.season_number = Some(1);
        other_b.episode_number = Some(1);
        other_b.playback_position_seconds = None;

        snapshots.get_mut("srv-a").unwrap().continue_watching = vec![ep_a];
        snapshots.get_mut("srv-a").unwrap().next_up.clear();
        snapshots
            .get_mut("srv-b")
            .unwrap()
            .continue_watching
            .clear();
        snapshots.get_mut("srv-b").unwrap().next_up = vec![ep_b, other_b];

        let merged = merge_library(MergeInputs {
            order: &order,
            snapshots: &snapshots,
            hidden_next_up: &[],
            combine_by_kind: false,
            launch_seed: 1,
        });

        assert_eq!(merged.continue_watching.len(), 1);
        assert_eq!(merged.next_up.len(), 1);
        assert_eq!(merged.next_up[0].id, "b-ep-other");
    }

    #[test]
    fn same_name_shows_with_different_provider_ids_stay_in_next_up() {
        let (order, mut snapshots) = merge_case(&["a"], &["a"]);
        let snap = snapshots.get_mut("srv-a").unwrap();

        let mut ghosts_uk = snap.next_up[0].clone();
        ghosts_uk.id = "ghosts-uk-s1e2".into();
        ghosts_uk.series_title = Some("Ghosts".into());
        ghosts_uk.season_number = Some(1);
        ghosts_uk.episode_number = Some(2);
        ghosts_uk.playback_position_seconds = Some(300);
        ghosts_uk.provider_ids = Some([("Tvdb".into(), "111".into())].into_iter().collect());

        let mut ghosts_us = snap.next_up[0].clone();
        ghosts_us.id = "ghosts-us-s1e2".into();
        ghosts_us.series_title = Some("Ghosts".into());
        ghosts_us.season_number = Some(1);
        ghosts_us.episode_number = Some(2);
        ghosts_us.playback_position_seconds = None;
        ghosts_us.provider_ids = Some([("Tvdb".into(), "222".into())].into_iter().collect());

        snap.continue_watching = vec![ghosts_uk];
        snap.next_up = vec![ghosts_us];

        let merged = merge_library(MergeInputs {
            order: &order,
            snapshots: &snapshots,
            hidden_next_up: &[],
            combine_by_kind: false,
            launch_seed: 1,
        });

        assert_eq!(merged.continue_watching.len(), 1);
        assert_eq!(merged.next_up.len(), 1);
        assert_eq!(merged.next_up[0].id, "ghosts-us-s1e2");
    }
}

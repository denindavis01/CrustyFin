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
    // A film left halfway on one server may have been seen to the end on another one since.
    add_watched_copies(out.continue_watching.iter_mut(), out.movies.iter());
    out.continue_watching.retain(|m| !m.is_watched());
    // What there is no room for may be in Next Up.
    out.continue_watching.truncate(RESUME_LIMIT);
    out.next_up = federation::exclude_resumable_next_up(out.next_up, &out.continue_watching);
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

    /// Home's rows with one server that lists these, as ids.
    fn rows(watching: Vec<MediaItem>, next_up: Vec<MediaItem>) -> (Vec<String>, Vec<String>) {
        let (order, mut snapshots) = merge_case(&["a"], &["a"]);
        let snap = snapshots.get_mut("srv-a").unwrap();
        (snap.continue_watching, snap.next_up) = (watching, next_up);
        let merged = merge_library(MergeInputs {
            order: &order,
            snapshots: &snapshots,
            hidden_next_up: &[],
            combine_by_kind: false,
            launch_seed: 1,
        });
        let ids = |row: Vec<MediaItem>| row.into_iter().map(|m| m.id).collect();
        (ids(merged.continue_watching), ids(merged.next_up))
    }

    /// Episode `number` of `show`, left at `secs`.
    fn episode(id: &str, show: &str, number: i32, secs: Option<i64>) -> MediaItem {
        let mut m = merge_case(&["a"], &["a"]).1["srv-a"].next_up[0].clone();
        (m.id, m.series_title) = (id.into(), Some(show.into()));
        (m.season_number, m.episode_number) = (Some(1), Some(number));
        (m.playback_position_seconds, m.provider_ids) = (secs, None);
        m
    }

    fn with_tvdb(mut item: MediaItem, id: &str) -> MediaItem {
        item.provider_ids = Some([("Tvdb".into(), id.into())].into());
        item
    }

    #[test]
    fn a_partly_played_episode_is_not_next_up() {
        // Continue Watching doesn't have it, so only its own resume point tells.
        let next = vec![
            episode("half", "Show", 1, Some(420)),
            episode("new", "Show", 2, None),
        ];
        assert_eq!(rows(vec![], next).1, ["new"]);
    }

    #[test]
    fn an_episode_in_continue_watching_is_not_next_up() {
        // Next Up lists it without its resume point, so only the other row tells.
        let watching = vec![episode("half", "Show", 1, Some(420))];
        let next = vec![
            episode("half", "Show", 1, None),
            episode("new", "Show", 2, None),
        ];
        assert_eq!(
            rows(watching, next),
            (vec!["half".into()], vec!["new".into()])
        );
    }

    #[test]
    fn an_episode_continue_watching_has_no_room_for_stays_in_next_up() {
        let watching = (1..=17)
            .map(|n| episode(&format!("e{n}"), &format!("Show {n}"), 1, Some(420)))
            .collect();
        let next = [16, 17].map(|n| episode(&format!("e{n}"), &format!("Show {n}"), 1, None));
        let (watching, next) = rows(watching, next.into());
        assert_eq!(watching.len(), RESUME_LIMIT);
        assert_eq!(watching.last().unwrap(), "e16");
        assert_eq!(next, ["e17"]);
    }

    #[test]
    fn a_name_two_shows_share_hides_neither_from_next_up() {
        let uk = || with_tvdb(episode("uk", "Ghosts", 2, None), "111");
        let us = || with_tvdb(episode("us", "Ghosts", 2, None), "222");
        let left = |id: &str| episode(id, "Ghosts", 2, Some(300));
        assert_eq!(rows(vec![left("which")], vec![uk(), us()]).1, ["uk", "us"]);
        // The same file and the same provider ID still tell.
        assert_eq!(rows(vec![left("uk")], vec![uk(), us()]).1, ["us"]);
        let known = with_tvdb(left("other-uk"), "111");
        assert_eq!(rows(vec![known], vec![uk(), us()]).1, ["us"]);
        // With one show of that name there is no doubt.
        assert!(rows(vec![left("which")], vec![uk()]).1.is_empty());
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
    fn a_film_seen_to_the_end_elsewhere_since_is_not_in_continue_watching() {
        for (left, stays) in [
            ("2026-01-01T10:00:00Z", false),
            ("2026-03-01T10:00:00Z", true),
        ] {
            let (order, mut snapshots) = merge_case(&["a", "b"], &["a", "b"]);
            let on_both = |m: &&MediaItem| m.server_count() == 2;
            let catalogs = ["srv-a", "srv-b"].map(|id| snapshots[id].movies.clone());
            let film = federation::merge_catalog(catalogs.into());
            let film = film.iter().find(on_both).unwrap().clone();
            let id = |server: &str| {
                let mut copies = film.merged_origins.iter();
                copies
                    .find(|c| c.server_id == server)
                    .unwrap()
                    .item_id
                    .clone()
            };
            let set = |snap: &mut MemberSnapshot, id: String, played, secs, date: &str| {
                let copy = snap.movies.iter_mut().find(|m| m.id == id).unwrap();
                copy.is_played = Some(played);
                copy.playback_position_seconds = Some(secs);
                copy.last_played_date = Some(date.into());
                copy.clone()
            };
            let a = snapshots.get_mut("srv-a").unwrap();
            set(a, id("srv-a"), true, 0, "2026-02-01T10:00:00Z");
            a.continue_watching.clear();
            let b = snapshots.get_mut("srv-b").unwrap();
            b.continue_watching = vec![set(b, id("srv-b"), false, 600, left)];
            let merged = merge_library(MergeInputs {
                order: &order,
                snapshots: &snapshots,
                hidden_next_up: &[],
                combine_by_kind: false,
                launch_seed: 1,
            });
            assert_eq!(merged.continue_watching.len(), usize::from(stays));
        }
    }
}

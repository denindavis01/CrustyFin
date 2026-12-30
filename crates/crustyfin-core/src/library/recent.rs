//! What Home's Recently Added rows are made of: without watched titles, and one per library.

use std::collections::HashMap;

use super::catalog::{ViewCategory, classify_library};
use super::pool::{MemberSnapshot, RECENT_KIND_LIMIT};
use crate::federation;
use crate::models::{
    FederatedItemRef, HomeSectionKind, LibraryView, MediaItem, UserHomePreferences,
};

/// What the servers are asked for, by the profile's Home settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RecentChoices {
    /// Ask for unwatched titles only, so that a row is full without the watched ones.
    pub hide_watched: bool,
    /// Ask for the newest titles of each library too.
    pub by_library: bool,
}

impl RecentChoices {
    pub fn of(prefs: &UserHomePreferences) -> Self {
        let by_library = |s: &crate::models::HomeSectionConfig| {
            s.enabled && s.kind == HomeSectionKind::RecentlyAddedLibraries
        };
        Self {
            hide_watched: prefs.hide_watched_recent,
            by_library: prefs.sections.iter().any(by_library),
        }
    }

    /// Whether what was loaded for `before` lacks something that is to be shown now.
    pub fn needs_reload(self, before: Self) -> bool {
        self.hide_watched != before.hide_watched || (self.by_library && !before.by_library)
    }
}

/// The newest titles of one library, or of libraries with the same name on several servers.
#[derive(Debug, Clone)]
pub struct LibraryRow {
    pub view: LibraryView,
    pub items: Vec<MediaItem>,
}

/// What to ask for the newest titles of a library with, or `None` for one without movies, shows or
/// videos.
pub(super) fn recent_kind(view: &LibraryView) -> Option<&'static str> {
    match classify_library(view) {
        ViewCategory::Movies => Some("recently_added_movies"),
        ViewCategory::TvShows => Some("recently_added_shows"),
        ViewCategory::YouTube => Some("recently_added_any"),
        ViewCategory::Other => {
            let kind = view.collection_type.as_deref().unwrap_or_default();
            ["", "mixed", "homevideos", "musicvideos"]
                .iter()
                .any(|k| k.eq_ignore_ascii_case(kind))
                .then_some("recently_added_any")
        }
        _ => None,
    }
}

/// A row for every library that can have one, also when nothing was asked for. Libraries keep
/// their own rows when the tabs combine them by kind.
pub(super) fn library_rows(
    order: &[String],
    snapshots: &HashMap<String, MemberSnapshot>,
) -> Vec<LibraryRow> {
    let snaps = order.iter().filter_map(|id| snapshots.get(id));
    let views = snaps
        .map(|s| {
            let views = s.views.iter().filter(|v| recent_kind(v).is_some());
            (s.tag.clone(), views.cloned().collect())
        })
        .collect();
    let primary = order.first().map_or("", String::as_str);
    federation::merge_views(views, primary, false)
        .into_iter()
        .map(|view| {
            let lists = view.targets().into_iter().filter_map(|(server, id)| {
                let rows = &snapshots.get(&server)?.recent_libraries;
                Some(rows.iter().find(|(of, _)| *of == id)?.1.clone())
            });
            let items = federation::merge_recent(lists.collect(), RECENT_KIND_LIMIT);
            LibraryRow { view, items }
        })
        .collect()
}

/// A server asked for unwatched titles leaves its watched copy out, so a title can look unwatched
/// in a row while its card in the library, made of every copy, says it is watched. The copies such
/// a card has are added to the one in the row. Until the libraries are there, nothing is known of
/// them.
pub(super) fn add_watched_copies<'a>(
    rows: impl Iterator<Item = &'a mut MediaItem>,
    library: impl Iterator<Item = &'a MediaItem>,
) {
    let mut watched: HashMap<(String, String), &MediaItem> = HashMap::new();
    for card in library.filter(|m| m.is_played == Some(true)) {
        for copy in &card.merged_origins {
            watched.insert((copy.server_id.clone(), copy.item_id.clone()), card);
        }
    }
    for item in rows.filter(|m| m.is_played != Some(true)) {
        let mut copies = federation::item_origins(item);
        let card = copies.iter().find_map(|c| {
            watched
                .get(&(c.server_id.clone(), c.item_id.clone()))
                .copied()
        });
        let Some(card) = card else {
            continue;
        };
        // What the row says of its own copies can be newer.
        for copy in &card.merged_origins {
            let is_it =
                |c: &FederatedItemRef| c.server_id == copy.server_id && c.item_id == copy.item_id;
            if !copies.iter().any(is_it) {
                copies.push(copy.clone());
            }
        }
        item.merged_origins = copies;
        item.media_sources = card.media_sources.clone();
        item.aggregate_copy_state();
    }
}

/// The titles a Recently Added row shows. Watched ones are left out here too, so that one leaves
/// when it is marked and comes back when that is undone.
pub fn recent_shown(items: &[MediaItem], hide_watched: bool) -> Vec<&MediaItem> {
    items
        .iter()
        .filter(|m| !hide_watched || !m.is_played.unwrap_or(false))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::goldens::merge_case;
    use super::super::{MergeInputs, UserChange, merge_library};
    use super::*;

    fn prefs(by_library: bool, hide_watched: bool) -> UserHomePreferences {
        let mut prefs = UserHomePreferences::default();
        for s in &mut prefs.sections {
            if s.kind == HomeSectionKind::RecentlyAddedLibraries {
                s.enabled = by_library;
            }
        }
        prefs.hide_watched_recent = hide_watched;
        prefs
    }

    #[test]
    fn only_what_is_missing_is_loaded_again() {
        let of = |by_library, hide| RecentChoices::of(&prefs(by_library, hide));
        assert_eq!(
            RecentChoices::of(&UserHomePreferences::default()),
            RecentChoices::default(),
            "nothing changes unless it is asked for"
        );
        assert!(of(true, false).needs_reload(of(false, false)));
        assert!(!of(false, false).needs_reload(of(true, false)));
        assert!(of(false, true).needs_reload(of(false, false)));
        assert!(of(false, false).needs_reload(of(false, true)));
        assert!(!of(true, true).needs_reload(of(true, true)));
    }

    #[test]
    fn libraries_without_videos_have_no_row() {
        let kind = |name: &str, collection_type: Option<&str>| {
            recent_kind(&LibraryView {
                id: "v".into(),
                name: name.into(),
                collection_type: collection_type.map(Into::into),
                origin_server_id: None,
                origin_server_name: None,
                federated_sources: Vec::new(),
                image_url: None,
            })
        };
        assert_eq!(kind("Kids", Some("movies")), Some("recently_added_movies"));
        assert_eq!(kind("Anime", Some("tvshows")), Some("recently_added_shows"));
        for of_any in [None, Some("homevideos"), Some("musicvideos")] {
            assert_eq!(kind("Family", of_any), Some("recently_added_any"));
        }
        assert_eq!(kind("YouTube", Some("movies")), Some("recently_added_any"));
        for without in ["music", "playlists", "livetv", "boxsets", "books"] {
            assert_eq!(kind("Things", Some(without)), None, "{without}");
        }
    }

    #[test]
    fn same_named_libraries_share_a_row_and_others_have_their_own() {
        let (order, mut snapshots) = merge_case(&["a", "b"], &["a", "b"]);
        for (id, snap) in &mut snapshots {
            let mut kids = snap.views[0].clone();
            kids.id = format!("{id}-kids");
            kids.name = format!("Kids {id}");
            snap.views.push(kids.clone());
            let films = snap.views[0].id.clone();
            snap.recent_libraries = vec![
                (films, snap.recent_movies[..4].to_vec()),
                (kids.id, snap.recent_movies[4..5].to_vec()),
            ];
        }
        for combine_by_kind in [false, true] {
            let rows = merge_library(MergeInputs {
                order: &order,
                snapshots: &snapshots,
                hidden_next_up: &[],
                combine_by_kind,
                launch_seed: 1,
            })
            .recent_libraries;
            let row = |name: &str| rows.iter().find(|r| r.view.name == name).unwrap();
            assert_eq!(row("Movies").view.targets().len(), 2);
            let servers = |r: &LibraryRow| {
                let ids = r.items.iter().flat_map(federation::item_origins);
                let ids: std::collections::HashSet<_> = ids.map(|o| o.server_id).collect();
                ids.len()
            };
            assert_eq!(servers(row("Movies")), 2);
            assert_eq!(row("Kids srv-a").items.len(), 1);
            assert_eq!(row("Kids srv-b").items.len(), 1);
            assert!(row("Shows").items.is_empty(), "nothing came for it");
        }
    }

    #[test]
    fn a_title_watched_on_one_server_is_watched_in_every_row() {
        let (order, mut snapshots) = merge_case(&["a", "b"], &["a", "b"]);
        // Movie 12 is on both servers. A leaves its watched copy out of what is recent.
        let is_it = |m: &MediaItem| m.title == "Movie 12";
        let title = |list: &[MediaItem]| list.iter().any(is_it);
        for (id, snap) in &mut snapshots {
            let film = snap.movies.iter_mut().find(|m| is_it(m)).unwrap();
            film.is_played = Some(id == "srv-a");
            let recent = vec![film.clone()];
            let recent = if id == "srv-a" { vec![] } else { recent };
            (snap.recent, snap.recent_movies) = (recent.clone(), recent.clone());
            snap.recent_libraries = vec![(snap.views[0].id.clone(), recent)];
        }
        let merge = |snapshots: &HashMap<String, MemberSnapshot>| {
            merge_library(MergeInputs {
                order: &order,
                snapshots,
                hidden_next_up: &[],
                combine_by_kind: false,
                launch_seed: 1,
            })
        };
        let shown = |lib: &crate::library::MergedLibrary, hide| {
            let rows = lib.recent_libraries.iter().map(|r| &r.items);
            let rows = [&lib.recent, &lib.recent_movies].into_iter().chain(rows);
            rows.map(|r| recent_shown(r, hide).len()).sum::<usize>()
        };
        let lib = merge(&snapshots);
        assert!(title(&lib.movies));
        assert_eq!((shown(&lib, true), shown(&lib, false)), (0, 3));
        let card = &lib.recent[0];
        assert_eq!((card.is_played, card.server_count()), (Some(true), 2));
        assert_eq!(card.origin_server_id.as_deref(), Some("srv-b"));

        // Marked as unwatched on A, it is back at once.
        let a = card.merged_origins.iter().find(|c| c.server_id == "srv-a");
        let (id, unwatched) = (a.unwrap().item_id.clone(), UserChange::Watched(false));
        let mut row = card.clone();
        unwatched.apply_to(&mut row, "srv-a", &id);
        assert_eq!(row.is_played, Some(false));

        // A's row is newer than the library that was loaded before.
        let mut newer = snapshots.clone();
        let mut film = newer["srv-a"]
            .movies
            .iter()
            .find(|m| is_it(m))
            .unwrap()
            .clone();
        film.is_played = Some(false);
        newer.get_mut("srv-a").unwrap().recent = vec![film];
        assert_eq!(recent_shown(&merge(&newer).recent, true).len(), 1);

        // Nothing says so before the libraries are there.
        for snap in snapshots.values_mut() {
            snap.movies.clear();
        }
        assert_eq!(shown(&merge(&snapshots), true), 3);
    }

    #[test]
    fn a_title_leaves_when_watched_and_comes_back() {
        let (_, snapshots) = merge_case(&["a"], &["a"]);
        let mut items = snapshots["srv-a"].recent_movies[..3].to_vec();
        for (item, watched) in items.iter_mut().zip([Some(true), Some(false), None]) {
            item.is_played = watched;
        }
        assert_eq!(recent_shown(&items, false).len(), 3);
        assert_eq!(recent_shown(&items, true).len(), 2);
        items[0].is_played = Some(false);
        assert_eq!(recent_shown(&items, true).len(), 3);
    }
}

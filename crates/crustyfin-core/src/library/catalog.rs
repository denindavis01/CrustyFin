//! Library lists: filtering, sorting, genres, the Home spotlight and what kind of library a view is.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Datelike, FixedOffset};

use crate::i18n::tr;
use crate::models::{LibraryView, MediaItem};

/// How many titles the spotlight goes through.
pub const SPOTLIGHT_TITLES: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogFilterMode {
    All,
    Unwatched,
    Favorites,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogSortBy {
    TitleAsc,
    TitleDesc,
    /// Newest first, by when the title itself came to the server, as on Home. New episodes don't
    /// move a show.
    AddedDesc,
    RatingDesc,
    YearDesc,
    YearAsc,
    DurationDesc,
}

impl CatalogSortBy {
    pub fn label(self) -> &'static str {
        match self {
            Self::TitleAsc => tr("Title (A–Z)"),
            Self::TitleDesc => tr("Title (Z–A)"),
            Self::AddedDesc => tr("Recently Added"),
            Self::RatingDesc => tr("Highest Rated"),
            Self::YearDesc => tr("Release Year (New)"),
            Self::YearAsc => tr("Release Year (Old)"),
            Self::DurationDesc => tr("Longest Duration"),
        }
    }

    pub fn all() -> [Self; 7] {
        [
            Self::TitleAsc,
            Self::TitleDesc,
            Self::AddedDesc,
            Self::RatingDesc,
            Self::YearDesc,
            Self::YearAsc,
            Self::DurationDesc,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewCategory {
    Home,
    Movies,
    TvShows,
    YouTube,
    Music,
    Playlists,
    LiveTv,
    /// What is on this device, from any library.
    Downloads,
    Other,
}

pub fn classify_library(view: &LibraryView) -> ViewCategory {
    let ct = view.collection_type.as_deref().unwrap_or("").to_lowercase();
    let name_l = view.name.to_lowercase();
    if name_l.contains("youtube") {
        ViewCategory::YouTube
    } else if ct == "movies" {
        ViewCategory::Movies
    } else if ct == "tvshows" {
        ViewCategory::TvShows
    } else if ct == "music" {
        ViewCategory::Music
    } else if ct == "playlists" {
        ViewCategory::Playlists
    } else if ct == "livetv" {
        ViewCategory::LiveTv
    } else if !ct.is_empty() {
        ViewCategory::Other
    } else if name_l.contains("movie") {
        ViewCategory::Movies
    } else if name_l.contains("tv")
        || name_l.contains("show")
        || name_l.contains("series")
        || name_l.contains("anime")
    {
        ViewCategory::TvShows
    } else if name_l.contains("music") && !name_l.contains("video") {
        ViewCategory::Music
    } else if name_l.contains("playlist") {
        ViewCategory::Playlists
    } else {
        ViewCategory::Other
    }
}

pub fn build_hero_spotlight(
    recent: &[MediaItem],
    movies: &[MediaItem],
    shows: &[MediaItem],
    seed: u64,
) -> Vec<MediaItem> {
    let mut seen: HashSet<(String, String)> = HashSet::new();
    // The whole libraries go through here, so only the few that are picked are copied.
    let mut pool: Vec<&MediaItem> = Vec::new();
    for item in recent.iter().chain(movies.iter()).chain(shows.iter()) {
        if item.is_watched() {
            continue;
        }
        if item.backdrop_url.is_empty() {
            continue;
        }
        let origins: Vec<(String, String)> = crate::federation::item_origins(item)
            .into_iter()
            .map(|o| (o.server_id, o.item_id))
            .collect();
        if origins.iter().any(|k| seen.contains(k)) {
            continue;
        }
        seen.extend(origins);
        pool.push(item);
    }

    // Prefer items whose backdrop differs from poster (genuine wide art)
    pool.sort_by_key(|m| if m.backdrop_url != m.poster_url { 0 } else { 1 });

    // Deterministic XorShift64 shuffle within tiers so each launch looks fresh but doesn't thrash
    let split_idx = pool.partition_point(|m| m.backdrop_url != m.poster_url);
    shuffle_slice_deterministic(&mut pool[..split_idx], seed);
    shuffle_slice_deterministic(&mut pool[split_idx..], seed ^ 0x9E3779B97F4A7C15);

    pool.into_iter().take(SPOTLIGHT_TITLES).cloned().collect()
}

/// The spotlight the next launch starts with, in its order: other titles than this launch, whose
/// seed is given. Knowing them now lets their pictures be fetched ahead.
pub fn next_spotlight(
    recent: &[MediaItem],
    movies: &[MediaItem],
    shows: &[MediaItem],
    launch_seed: u64,
) -> Vec<MediaItem> {
    build_hero_spotlight(recent, movies, shows, launch_seed.rotate_left(17))
}

/// Bring a spotlight from an earlier launch up to date with the libraries, in place: titles that
/// were removed or watched since go, and the others show what the server says now. A title whose
/// server hasn't `loaded` its library stays as it is.
pub fn renew_spotlight(
    hero: &mut Vec<MediaItem>,
    movies: &[MediaItem],
    shows: &[MediaItem],
    loaded: impl Fn(&str) -> bool,
) {
    hero.retain_mut(|card| {
        let origins = crate::federation::item_origins(card);
        if !origins.iter().all(|o| loaded(&o.server_id)) {
            return true;
        }
        let now = movies.iter().chain(shows).find(|m| m.same_card(card));
        match now.filter(|m| !m.is_watched()) {
            Some(now) => {
                *card = now.clone();
                true
            }
            None => false,
        }
    });
}

fn shuffle_slice_deterministic<T>(slice: &mut [T], seed: u64) {
    let n = slice.len();
    if n <= 1 {
        return;
    }
    let mut state = seed | 1;
    for i in (1..n).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let j = (state as usize) % (i + 1);
        slice.swap(i, j);
    }
}

/// When a title was added to its server. Jellyfin says year 1 when it doesn't know.
fn date_added(item: &MediaItem) -> Option<DateTime<FixedOffset>> {
    let date = DateTime::parse_from_rfc3339(item.date_created.as_deref()?).ok()?;
    (date.year() > 1).then_some(date)
}

pub fn filter_and_sort_catalog_uncached<'a>(
    items: &'a [MediaItem],
    filter: CatalogFilterMode,
    sort: CatalogSortBy,
    genre: Option<&str>,
    query: &str,
) -> Vec<&'a MediaItem> {
    let q = query.trim().to_lowercase();
    let mut out: Vec<_> = items
        .iter()
        .filter(|m| match filter {
            CatalogFilterMode::All => true,
            CatalogFilterMode::Unwatched => !m.is_watched(),
            CatalogFilterMode::Favorites => m.is_favorite.unwrap_or(false),
        })
        .filter(|m| {
            if let Some(g) = genre {
                m.genres.iter().any(|mg| mg.eq_ignore_ascii_case(g))
            } else {
                true
            }
        })
        .filter(|m| {
            if q.is_empty() {
                true
            } else {
                m.title.to_lowercase().contains(&q)
                    || m.genres.iter().any(|g| g.to_lowercase().contains(&q))
                    || m.series_title
                        .as_deref()
                        .map(|s| s.to_lowercase().contains(&q))
                        .unwrap_or(false)
            }
        })
        .collect();

    match sort {
        CatalogSortBy::TitleAsc => {
            out.sort_by_cached_key(|a| a.title.to_lowercase());
        }
        CatalogSortBy::TitleDesc => {
            out.sort_by_cached_key(|a| std::cmp::Reverse(a.title.to_lowercase()));
        }
        CatalogSortBy::AddedDesc => {
            // No date is less than any date, so those titles go last, in the library's order.
            out.sort_by_cached_key(|a| std::cmp::Reverse(date_added(a)));
        }
        CatalogSortBy::RatingDesc => {
            out.sort_by(|a, b| {
                b.community_rating
                    .unwrap_or(0.0)
                    .partial_cmp(&a.community_rating.unwrap_or(0.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        CatalogSortBy::YearDesc => {
            out.sort_by_key(|a| std::cmp::Reverse(a.year));
        }
        CatalogSortBy::YearAsc => {
            out.sort_by_key(|a| a.year);
        }
        CatalogSortBy::DurationDesc => {
            out.sort_by_key(|a| std::cmp::Reverse(a.duration_minutes));
        }
    }

    out
}

pub fn collect_sorted_genres_uncached(items: &[MediaItem]) -> Vec<String> {
    let has_capitalized = items.iter().any(|m| {
        m.genres
            .iter()
            .any(|g| g.trim().chars().any(|c| c.is_uppercase()))
    });
    let mut by_lower: HashMap<String, String> = HashMap::new();
    for m in items {
        for raw in &m.genres {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let has_upper = trimmed.chars().any(|c| c.is_uppercase());
            // Some metadata plugins (e.g. AniDB) inject all-lowercase plot/setting micro-tags
            // like "detective", "dystopia", "gunfights", or lowercase duplicates into Genres.
            // When proper capitalized genres are present, omit raw all-lowercase tag entries.
            if has_capitalized && !has_upper {
                continue;
            }
            let key = trimmed.to_lowercase();
            by_lower
                .entry(key)
                .and_modify(|existing| {
                    if !existing.chars().any(|c| c.is_uppercase()) && has_upper {
                        *existing = trimmed.to_string();
                    }
                })
                .or_insert_with(|| trimmed.to_string());
        }
    }
    let mut list: Vec<String> = by_lower.into_values().collect();
    list.sort_by_key(|a| a.to_lowercase());
    list
}

/// Moves a home section from `from` index to `to` index, shifting intermediate items.
pub fn reorder_home_sections<T>(sections: &mut Vec<T>, from: usize, to: usize) -> bool {
    let len = sections.len();
    if from >= len || to >= len || from == to {
        return false;
    }
    let item = sections.remove(from);
    sections.insert(to, item);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{HomeSectionConfig, HomeSectionKind};

    fn movie(n: usize, played: bool) -> MediaItem {
        crate::normalizer::normalize_jellyfin_item(
            &serde_json::json!({
                "Id": n.to_string(), "Name": format!("M{n}"), "Type": "Movie", "ProductionYear": 2024,
                "ImageTags": { "Primary": "p" }, "BackdropImageTags": ["b"], "UserData": { "Played": played }
            }),
            "http://jf",
        )
    }

    #[test]
    fn hero_spotlight_excludes_watched_and_caps_at_ten() {
        let mut list = Vec::new();
        for i in 0..15 {
            list.push(movie(i, i % 5 == 0));
        }
        let hero = build_hero_spotlight(&list, &[], &[], 42);
        assert_eq!(hero.len(), 10);
        assert!(hero.iter().all(|m| !m.is_played.unwrap_or(false)));
    }

    #[test]
    fn recently_added_is_newest_first_and_titles_without_a_date_go_last() {
        let added = |n, date: Option<&str>| MediaItem {
            date_created: date.map(str::to_owned),
            ..movie(n, false)
        };
        let items = [
            added(1, None),
            added(2, Some("2026-01-02T10:00:00.0000000Z")),
            added(3, Some("0001-01-01T00:00:00.0000000Z")),
            // Later than the next one, though its text sorts before it.
            added(4, Some("2026-03-01T23:00:00-05:00")),
            added(5, Some("2026-03-02T01:00:00Z")),
            added(6, Some("2026-01-02T10:00:00Z")),
            added(7, Some("soon")),
        ];
        let sort = CatalogSortBy::AddedDesc;
        let all = CatalogFilterMode::All;
        let sorted = filter_and_sort_catalog_uncached(&items, all, sort, None, "");
        let ids: Vec<_> = sorted.iter().map(|m| &*m.id).collect();
        assert_eq!(ids, ["4", "5", "2", "6", "1", "3", "7"]);
    }

    #[test]
    fn an_old_spotlight_loses_what_was_watched_or_removed_once_the_library_is_there() {
        let mut hero = vec![movie(1, false), movie(2, false), movie(3, false)];
        let mut renamed = movie(3, false);
        renamed.title = "New name".into();
        let library = [renamed, movie(1, true)];
        renew_spotlight(&mut hero, &library, &[], |_| false);
        assert_eq!(hero.len(), 3);
        renew_spotlight(&mut hero, &library, &[], |_| true);
        let titles: Vec<_> = hero.iter().map(|m| &*m.title).collect();
        assert_eq!(titles, ["New name"]);
    }

    #[test]
    fn reorder_home_sections_moves_target_cleanly() {
        let mut sections = vec![
            HomeSectionConfig {
                kind: HomeSectionKind::HeroSpotlight,
                enabled: true,
            },
            HomeSectionConfig {
                kind: HomeSectionKind::ContinueWatching,
                enabled: true,
            },
            HomeSectionConfig {
                kind: HomeSectionKind::RecentlyAddedMovies,
                enabled: true,
            },
            HomeSectionConfig {
                kind: HomeSectionKind::RecentlyAddedShows,
                enabled: true,
            },
        ];
        assert!(!reorder_home_sections(&mut sections, 1, 1));
        assert!(!reorder_home_sections(&mut sections, 0, 10));

        assert!(reorder_home_sections(&mut sections, 3, 1));
        assert_eq!(
            sections.iter().map(|s| s.kind).collect::<Vec<_>>(),
            vec![
                HomeSectionKind::HeroSpotlight,
                HomeSectionKind::RecentlyAddedShows,
                HomeSectionKind::ContinueWatching,
                HomeSectionKind::RecentlyAddedMovies,
            ]
        );
    }

    #[test]
    fn classify_library_handles_custom_and_missing_collections() {
        let view = |name: &str, collection_type: Option<&str>| LibraryView {
            id: name.to_lowercase(),
            name: name.to_string(),
            collection_type: collection_type.map(|s| s.to_string()),
            origin_server_id: None,
            origin_server_name: None,
            federated_sources: Vec::new(),
            image_url: None,
        };

        assert_eq!(
            classify_library(&view("Movies", Some("movies"))),
            ViewCategory::Movies
        );
        assert_eq!(
            classify_library(&view("4K Movies", Some("movies"))),
            ViewCategory::Movies
        );
        assert_eq!(
            classify_library(&view("Anime", Some("tvshows"))),
            ViewCategory::TvShows
        );
        assert_eq!(
            classify_library(&view("YouTube", None)),
            ViewCategory::YouTube
        );
        assert_eq!(
            classify_library(&view("Music Videos", Some("musicvideos"))),
            ViewCategory::Other
        );
        assert_eq!(
            classify_library(&view("Home Videos", Some("homevideos"))),
            ViewCategory::Other
        );
        assert_eq!(
            classify_library(&view("Collections", Some("boxsets"))),
            ViewCategory::Other
        );
        assert_eq!(
            classify_library(&view("Live TV", Some("livetv"))),
            ViewCategory::LiveTv
        );
        assert_eq!(
            classify_library(&view("Documentaries", None)),
            ViewCategory::Other
        );
    }
}

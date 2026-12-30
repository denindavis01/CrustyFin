//! Recorded answers of the functions that decide what the app shows, so moving them can't
//! change it. Run the tests with `UPDATE_GOLDENS=1` to record them again after a change that is
//! meant to alter them.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::{Value, json};

use super::*;
use crate::federation::{self, OriginTag};
use crate::jellyfin::PublicServerInfo;
use crate::models::{
    HiddenNextUp, JellyfinSession, LibraryView, MediaItem, MediaStreamTrack, UserMediaPreferences,
};
use crate::normalizer::normalize_jellyfin_item;

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/library/goldens")
}

/// `value` with its keys in order. serde_json keeps them as written only when some other crate in
/// the build asks it to, which the desktop's does and Android's doesn't.
fn sorted(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<_> = map.iter().map(|(k, v)| (k.clone(), sorted(v))).collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(entries.into_iter().collect())
        }
        Value::Array(list) => Value::Array(list.iter().map(sorted).collect()),
        other => other.clone(),
    }
}

pub(crate) fn check(name: &str, actual: &Value) {
    let path = golden_dir().join(format!("{name}.json"));
    let text = serde_json::to_string_pretty(&sorted(actual)).unwrap() + "\n";
    if std::env::var_os("UPDATE_GOLDENS").is_some() {
        std::fs::create_dir_all(golden_dir()).unwrap();
        std::fs::write(&path, &text).unwrap();
        return;
    }
    let saved = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .replace("\r\n", "\n");
    if saved != text {
        let (n, (want, got)) = saved
            .lines()
            .zip(text.lines())
            .enumerate()
            .find(|(_, (a, b))| a != b)
            .unwrap_or((0, ("a different length", "")));
        panic!(
            "{name} changed at line {}: expected {want}, got {got}",
            n + 1
        );
    }
}

/// Changes when any field of any item does.
fn fingerprint(value: &impl serde::Serialize) -> String {
    let text = serde_json::to_string(value).unwrap();
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// Each item as `server/id title`, with its other copies, and a fingerprint of everything else.
fn list(items: &[MediaItem]) -> Value {
    let rows: Vec<String> = items
        .iter()
        .map(|m| {
            let copies: Vec<String> = m
                .merged_origins
                .iter()
                .map(|o| format!("{}/{}", o.server_id, o.item_id))
                .collect();
            format!(
                "{}/{} {} [{}]",
                m.origin_server_id.as_deref().unwrap_or("-"),
                m.id,
                m.title,
                copies.join(" ")
            )
        })
        .collect();
    json!({ "items": rows, "all_fields": fingerprint(&items) })
}

fn tag(server: &str) -> OriginTag {
    OriginTag {
        user_id: format!("u-{server}"),
        server_id: format!("srv-{server}"),
        server_name: format!("Server {server}"),
    }
}

fn item(server: &str, value: Value) -> MediaItem {
    let mut m = normalize_jellyfin_item(&value, &format!("http://{server}.example.test"));
    federation::tag_item(&mut m, &tag(server));
    m
}

fn movie(server: &str, n: usize, shared: bool) -> MediaItem {
    let tmdb = if shared {
        format!("{n}")
    } else {
        format!("{server}{n}")
    };
    let height = if server == "a" { 1080 } else { 2160 };
    item(
        server,
        json!({
            "Id": format!("{server}-m{n}"), "Name": format!("Movie {:02}", (n * 7) % 40), "Type": "Movie",
            "ProductionYear": 1990 + (n * 3) % 30, "RunTimeTicks": 36_000_000_000_i64 + n as i64 * 600_000_000,
            "CommunityRating": 5.0 + (n % 9) as f64 / 2.0,
            "Genres": if n % 3 == 0 { json!(["Drama", "drama", "heist"]) } else { json!(["Action", "Sci-Fi"]) },
            "DateCreated": format!("2026-{:02}-{:02}T10:00:00Z", 1 + n % 12, 1 + n % 28),
            "ImageTags": { "Primary": format!("p{n}") },
            "BackdropImageTags": if n % 4 == 0 { json!([]) } else { json!([format!("b{n}")]) },
            "ProviderIds": { "Tmdb": tmdb },
            "UserData": { "Played": n % 5 == 0, "IsFavorite": n % 6 == 0, "PlaybackPositionTicks": 0 },
            "MediaSources": [{ "Id": format!("src-{server}-{n}"), "Name": format!("{height}p"), "Container": "mkv",
                "MediaStreams": [{ "Type": "Video", "Index": 0, "Height": height, "Width": height * 16 / 9 }] }]
        }),
    )
}

fn episode(server: &str, show: usize, ep: i32, watched_at: usize, secs: i64) -> MediaItem {
    item(
        server,
        json!({
            "Id": format!("{server}-s{show}e{ep}"), "Name": format!("Part {ep}"), "Type": "Episode",
            "SeriesName": format!("Show {show}"), "SeriesId": format!("{server}-show{show}"), "SeasonId": format!("{server}-season{show}"),
            "ParentIndexNumber": 1, "IndexNumber": ep, "RunTimeTicks": 18_000_000_000_i64,
            "SeriesPrimaryImageTag": "sp",
            "UserData": { "PlaybackPositionTicks": secs * 10_000_000, "Played": false,
                "LastPlayedDate": format!("2026-06-{:02}T0{}:00:00Z", 1 + watched_at % 28, watched_at % 10) }
        }),
    )
}

fn show(server: &str, n: usize) -> MediaItem {
    item(
        server,
        json!({
            "Id": format!("{server}-show{n}"), "Name": format!("Show {n}"), "Type": "Series", "ProductionYear": 2000 + n,
            "Genres": ["Drama"], "ProviderIds": { "Tvdb": format!("{}", 900 + n) },
            "ImageTags": { "Primary": "p" }, "BackdropImageTags": ["b"], "UserData": { "Played": n == 2 }
        }),
    )
}

fn snapshot(server: &str) -> MemberSnapshot {
    let offset = if server == "a" { 0 } else { 10 };
    let view = |id: &str, name: &str, kind: Option<&str>| LibraryView {
        id: format!("{server}-{id}"),
        name: name.into(),
        collection_type: kind.map(Into::into),
        origin_server_id: None,
        origin_server_name: None,
        federated_sources: Vec::new(),
        image_url: None,
    };
    let mut views = vec![
        view("v1", "Movies", Some("movies")),
        view("v2", "Shows", Some("tvshows")),
        view(
            "v3",
            if server == "a" {
                "YouTube"
            } else {
                "Home Videos"
            },
            None,
        ),
    ];
    federation::tag_views(&mut views, &tag(server));
    // Server A lists by id, server B the other way round, and half the movies are on both.
    let mut movies: Vec<_> = (offset..offset + 40)
        .map(|n| movie(server, n, n % 2 == 0))
        .collect();
    if server != "a" {
        movies.reverse();
    }
    MemberSnapshot {
        tag: tag(server),
        loaded_url: format!("http://{server}.example.test"),
        auth_unauthorized: false,
        is_admin: Some(server == "a"),
        can_convert: None,
        can_download: None,
        views_err: None,
        views,
        continue_watching: (0..12)
            .map(|n| {
                episode(
                    server,
                    n + offset / 2,
                    3,
                    n * 3 + offset / 5,
                    300 + n as i64,
                )
            })
            .collect(),
        next_up: (0..20)
            .map(|n| episode(server, n, 4 + (offset / 10) as i32, n * 2, 0))
            .collect(),
        recent: movies
            .iter()
            .take(36)
            .cloned()
            .chain([show(server, 1)])
            .collect(),
        recent_movies: movies.iter().skip(2).take(28).cloned().collect(),
        recent_shows: (0..26).map(|n| show(server, n)).collect(),
        recent_libraries: Vec::new(),
        movies,
        shows: (0..8).rev().map(|n| show(server, n + offset / 5)).collect(),
        youtube: (0..3)
            .map(|n| movie(server, 80 + offset - n, false))
            .collect(),
        ping: Ok((
            PublicServerInfo {
                server_name: format!("Server {server}"),
                version: "12.4.0".into(),
                id: format!("jf-{server}"),
            },
            4,
        )),
    }
}

fn hidden() -> Vec<HiddenNextUp> {
    vec![HiddenNextUp {
        server_id: "srv-a".into(),
        user_id: "u-a".into(),
        series_id: "a-show2".into(),
        episode_id: "a-s2e4".into(),
    }]
}

pub(super) const MERGE_CASES: [(&str, &[&str], &[&str]); 3] = [
    ("merge_one_server", &["a"], &["a"]),
    ("merge_two_servers", &["a", "b"], &["a", "b"]),
    ("merge_two_servers_one_loaded", &["a", "b"], &["b"]),
];

pub(super) fn merge_case(
    order: &[&str],
    loaded: &[&str],
) -> (Vec<String>, HashMap<String, MemberSnapshot>) {
    (
        order.iter().map(|s| format!("srv-{s}")).collect(),
        loaded
            .iter()
            .map(|s| (format!("srv-{s}"), snapshot(s)))
            .collect(),
    )
}

fn merged_json(m: &MergedLibrary) -> Value {
    json!({
        "views": m.views.iter().map(|v| format!("{}/{} {}", v.origin_server_id.as_deref().unwrap_or("-"), v.id, v.name)).collect::<Vec<_>>(),
        "views_all_fields": fingerprint(&m.views),
        "continue_watching": list(&m.continue_watching),
        "next_up": list(&m.next_up),
        "recent": list(&m.recent),
        "recent_movies": list(&m.recent_movies),
        "recent_shows": list(&m.recent_shows),
        "movies": list(&m.movies),
        "shows": list(&m.shows),
        "youtube": list(&m.youtube),
        "hero": list(&m.hero),
    })
}

#[test]
fn merged_library_is_unchanged() {
    for (name, order, loaded) in MERGE_CASES {
        let (order, snapshots) = merge_case(order, loaded);
        let merged = merge_library(MergeInputs {
            order: &order,
            snapshots: &snapshots,
            hidden_next_up: &hidden(),
            combine_by_kind: false,
            launch_seed: 0x1234_5678_9ABC_DEF1,
        });
        check(name, &merged_json(&merged));
    }
}

/// Movies, shows, YouTube, another library, albums and songs.
fn search_sources() -> [Vec<MediaItem>; 6] {
    let snap = snapshot("a");
    let album = |n: usize| {
        item(
            "a",
            json!({ "Id": format!("album{n}"), "Name": format!("Record {n}"), "Type": "MusicAlbum", "AlbumArtist": "The Movie Stars" }),
        )
    };
    let song = |n: usize| {
        item(
            "a",
            json!({ "Id": format!("song{n}"), "Name": format!("Track {n}"), "Type": "Audio", "AlbumArtist": "Movie Stars", "Album": "Record 1" }),
        )
    };
    let other = [snap.movies[1].clone(), movie("a", 70, false), show("a", 30)];
    [
        snap.movies,
        snap.shows,
        snap.youtube,
        other.to_vec(),
        (0..4).map(album).collect(),
        (0..4).map(song).collect(),
    ]
}

const SEARCHES: [&str; 8] = [
    "",
    "movie",
    " MOVIE 1 ",
    "sci",
    "stars",
    "show 3",
    "track",
    "nothing",
];

#[test]
fn search_results_are_unchanged() {
    let sources = search_sources();
    let out: serde_json::Map<String, Value> = SEARCHES
        .iter()
        .map(|q| {
            (
                format!("'{q}'"),
                list(&search_items(sources.iter().flatten(), q, 18)),
            )
        })
        .collect();
    check("search", &Value::Object(out));
}

fn tracks() -> Vec<MediaStreamTrack> {
    let v = json!({ "Id": "t", "Name": "T", "Type": "Movie", "MediaSources": [{ "Id": "s", "MediaStreams": [
        { "Type": "Subtitle", "Index": 0, "Codec": "srt", "Language": "eng", "IsExternal": true, "DisplayTitle": "English" },
        { "Type": "Video", "Index": 1, "Codec": "h264", "Height": 1080, "Width": 1920 },
        { "Type": "Audio", "Index": 2, "Codec": "aac", "Language": "eng", "Channels": 2, "IsDefault": true },
        { "Type": "Audio", "Index": 3, "Codec": "dts", "Language": "jpn", "Channels": 6 },
        { "Type": "Audio", "Index": 4, "Codec": "aac", "Language": "eng", "Channels": 2, "Title": "Commentary" },
        { "Type": "Subtitle", "Index": 5, "Codec": "ass", "Language": "eng", "DisplayTitle": "Signs", "IsForced": true },
        { "Type": "Subtitle", "Index": 6, "Codec": "ass", "Language": "eng", "DisplayTitle": "Full" },
        { "Type": "Subtitle", "Index": 7, "Codec": "subrip", "Language": "fre" }
    ] }] });
    let m = normalize_jellyfin_item(&v, "http://a.example.test");
    m.media_sources.unwrap().remove(0).media_streams
}

fn track_cases() -> Vec<(String, MediaItem, UserMediaPreferences, TrackOverrides)> {
    let film = item("a", json!({ "Id": "t", "Name": "T", "Type": "Movie" }));
    let song = item("a", json!({ "Id": "t", "Name": "T", "Type": "Audio" }));
    let overrides = [
        ("none", TrackOverrides::default()),
        (
            "japanese audio",
            TrackOverrides {
                audio: Some(3),
                ..Default::default()
            },
        ),
        (
            "commentary",
            TrackOverrides {
                audio: Some(4),
                ..Default::default()
            },
        ),
        (
            "subtitles off",
            TrackOverrides {
                subtitle: Some(None),
                ..Default::default()
            },
        ),
        (
            "french subtitles",
            TrackOverrides {
                subtitle: Some(Some(7)),
                ..Default::default()
            },
        ),
        (
            "audio only",
            TrackOverrides {
                audio_only: true,
                ..Default::default()
            },
        ),
        (
            "audio only, subtitles off",
            TrackOverrides {
                subtitle: Some(None),
                audio_only: true,
                ..Default::default()
            },
        ),
    ];
    let mut out = Vec::new();
    for mode in ["off", "forced", "always"] {
        for lang in ["eng", "fre", "ger"] {
            for audio in ["eng", "jpn"] {
                let prefs = UserMediaPreferences {
                    default_subtitle_mode: mode.into(),
                    preferred_subtitle_language: lang.into(),
                    preferred_audio_language: audio.into(),
                    ..Default::default()
                };
                for (kind, media) in [("film", &film), ("song", &song)] {
                    for (name, o) in overrides {
                        let label =
                            format!("{kind}, {mode}, subtitles {lang}, audio {audio}: {name}");
                        out.push((label, media.clone(), prefs.clone(), o));
                    }
                }
            }
        }
    }
    out
}

#[test]
fn track_choices_are_unchanged() {
    let tracks = tracks();
    let out: serde_json::Map<String, Value> = track_cases()
        .into_iter()
        .map(|(label, media, prefs, o)| {
            let c = playback_selection(&media, &tracks, &prefs, o);
            let text = format!(
                "audio {:?}, subtitle {:?}, hidden {:?}",
                c.audio, c.subtitle, c.hidden_subtitle
            );
            (label, json!(text))
        })
        .collect();
    check("tracks", &Value::Object(out));
}

#[test]
fn catalog_order_and_genres_are_unchanged() {
    let snap = snapshot("a");
    let mut out = serde_json::Map::new();
    for filter in [
        CatalogFilterMode::All,
        CatalogFilterMode::Unwatched,
        CatalogFilterMode::Favorites,
    ] {
        for sort in CatalogSortBy::all() {
            for (genre, query) in [(None, ""), (Some("drama"), ""), (None, "movie 1")] {
                let ids: Vec<&str> =
                    filter_and_sort_catalog_uncached(&snap.movies, filter, sort, genre, query)
                        .into_iter()
                        .map(|m| m.id.as_str())
                        .collect();
                out.insert(
                    format!("{filter:?} {sort:?} {genre:?} {query:?}"),
                    json!(ids.join(" ")),
                );
            }
        }
    }
    out.insert(
        "genres".into(),
        json!(collect_sorted_genres_uncached(&snap.movies)),
    );
    check("catalog", &Value::Object(out));
}

#[test]
fn the_copy_to_play_is_unchanged() {
    let session = |s: &str| JellyfinSession {
        server_url: format!("http://{s}.example.test"),
        user_id: format!("u-{s}"),
        username: "viewer".into(),
        token: format!("tok-{s}"),
        server_name: None,
        server_id: Some(format!("jf-{s}")),
        primary_image_tag: None,
        local_url: None,
        remote_url: None,
    };
    let both = PoolView::new(
        vec![(tag("a"), session("a")), (tag("b"), session("b"))],
        false,
    );
    let only_b = PoolView::new(vec![(tag("b"), session("b"))], true);
    let (order, snapshots) = merge_case(&["a", "b"], &["a", "b"]);
    let merged = merge_library(MergeInputs {
        order: &order,
        snapshots: &snapshots,
        hidden_next_up: &[],
        combine_by_kind: false,
        launch_seed: 1,
    });
    let shared = merged
        .movies
        .iter()
        .find(|m| m.merged_origins.len() == 2)
        .unwrap();
    let mut out = serde_json::Map::new();
    for (pool_name, pool) in [("both", &both), ("only b", &only_b)] {
        let keys = shared.media_sources.iter().flatten().map(|s| Some(s.key()));
        for key in std::iter::once(None).chain(keys) {
            let name = format!(
                "{pool_name}: {}",
                key.as_ref()
                    .map_or("default".into(), |k| k.source_id.clone())
            );
            let target = pool.playback_target(shared, key.as_ref()).map(|(m, s)| {
                json!({ "item": list(std::slice::from_ref(&m)), "url": s.server_url, "token": s.token,
                    "sources": m.media_sources.iter().flatten().map(|s| s.id.clone()).collect::<Vec<_>>() })
            });
            out.insert(name, json!(target));
        }
    }
    check("playback_target", &Value::Object(out));
}

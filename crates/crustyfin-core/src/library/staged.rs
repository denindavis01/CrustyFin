//! Loading one server in stages, so a phone or TV can show Home before the whole library arrives.
//!
//! The lists match what [`load_member_snapshot`](super::load_member_snapshot) returns in one go.
//! Unlike it, each stage keeps every list's own error, so the caller can tell an expired sign-in
//! from a slow server and keep the last good list.

use std::collections::HashSet;
use std::sync::Arc;

use futures::future::join_all;

use super::catalog::{ViewCategory, classify_library};
use super::pool::{MemberSnapshot, MemberTarget, RECENT_KIND_LIMIT};
use super::recent::{RecentChoices, recent_kind};
use crate::federation::{self, OriginTag};
use crate::i18n::tr;
use crate::jellyfin::{JellyfinService, PublicServerInfo, user_facing_error};
use crate::models::{JellyfinSession, LibraryView, MediaItem};
use crate::normalizer::build_image_url;

/// A server whose address and sign-in were just checked. `session.server_url` is the address that
/// answered.
#[derive(Debug, Clone)]
pub struct ValidatedMember {
    pub tag: OriginTag,
    pub session: JellyfinSession,
    pub is_admin: Option<bool>,
    pub can_convert: Option<bool>,
    pub can_download: Option<bool>,
    pub info: PublicServerInfo,
    pub ping_ms: u64,
    pub next_up_limit: usize,
    pub recent: RecentChoices,
}

#[derive(Debug)]
pub enum MemberUnavailable {
    /// The server no longer accepts this profile, or it was never verified.
    NeedsSignIn,
    /// It didn't answer, or not usefully.
    Unreachable(anyhow::Error),
}

/// Find the address that answers and check the profile still works there.
pub async fn validate_member(
    jf: &JellyfinService,
    target: MemberTarget,
) -> Result<ValidatedMember, MemberUnavailable> {
    let MemberTarget {
        tag,
        mut session,
        local_url,
        remote_url,
        next_up_limit,
        recent,
    } = target;
    let Some(expected) = session.server_id.as_deref().filter(|s| !s.is_empty()) else {
        return Err(MemberUnavailable::NeedsSignIn);
    };
    let endpoint = jf
        .resolve_verified_endpoint(local_url.as_deref(), remote_url.as_deref(), Some(expected))
        .await
        .map_err(MemberUnavailable::Unreachable)?;
    let user = jf
        .validate_session(&endpoint.url, &session.token)
        .await
        .map_err(MemberUnavailable::Unreachable)?
        .filter(|user| !session.user_id.is_empty() && user.id == session.user_id)
        .ok_or(MemberUnavailable::NeedsSignIn)?;
    session.server_url = endpoint.url;
    Ok(ValidatedMember {
        tag,
        session,
        is_admin: user.is_administrator(),
        can_convert: user.can_convert(),
        can_download: user.can_download(),
        info: endpoint.info,
        ping_ms: endpoint.ping_ms,
        next_up_limit,
        recent,
    })
}

type Loaded<T> = anyhow::Result<Vec<T>>;

/// Some may be left out, as those without wide art and videos of a YouTube library.
const SPOTLIGHT_PICKS: u32 = 40;

/// One server's Home rows and library tabs.
#[derive(Debug)]
pub struct HomeLists {
    pub views: Loaded<LibraryView>,
    pub continue_watching: Loaded<MediaItem>,
    pub next_up: Loaded<MediaItem>,
    pub recent: Loaded<MediaItem>,
    pub recent_movies: Loaded<MediaItem>,
    pub recent_shows: Loaded<MediaItem>,
    /// By library id. Empty unless Home has rows for them.
    pub recent_libraries: Vec<(String, Loaded<MediaItem>)>,
    /// Empty without a YouTube library. Its videos are left out of the other lists.
    pub youtube: Loaded<MediaItem>,
}

/// One server's whole movie and show libraries.
#[derive(Debug)]
pub struct CatalogLists {
    pub movies: Loaded<MediaItem>,
    pub shows: Loaded<MediaItem>,
}

/// The newest titles of one library, or of all of them, as Home wants them.
async fn fetch_recent(
    jf: &JellyfinService,
    member: &ValidatedMember,
    library: Option<&str>,
    kind: &str,
    limit: u32,
) -> Loaded<MediaItem> {
    let (url, uid, tok) = member.credentials();
    let unwatched = member.recent.hide_watched;
    // Asked for unwatched movies and shows at once, Jellyfin before 12 returns watched shows too.
    let mixed = ["recently_added", "recently_added_any"].contains(&kind);
    let ask_for = if unwatched && mixed { limit * 3 } else { limit };
    let mut items = jf
        .fetch_recent_media(url, uid, tok, library, kind, ask_for, unwatched)
        .await?;
    if unwatched {
        items.retain(|m| m.is_played != Some(true));
        items.truncate(limit as usize);
    }
    Ok(items)
}

/// The first stage: everything Home shows.
pub async fn load_home_snapshot(jf: &JellyfinService, member: &ValidatedMember) -> HomeLists {
    let (url, uid, tok) = member.credentials();
    let recent = |kind, limit| fetch_recent(jf, member, None, kind, limit);
    let (views, continue_watching, next_up, recent, recent_movies, recent_shows) = tokio::join!(
        jf.get_user_views(url, uid, tok),
        jf.fetch_continue_watching(url, uid, tok),
        jf.fetch_next_up(url, uid, tok, member.next_up_limit, None),
        recent("recently_added", 32),
        recent("recently_added_movies", 24),
        recent("recently_added_shows", 24),
    );
    let views = views.map(|views| {
        let mut views: Vec<LibraryView> = views
            .into_iter()
            .map(|v| LibraryView {
                image_url: v.image_tags.as_ref().and_then(|t| t.get("Primary")).map(|tag| {
                    build_image_url(url, &v.id, "Primary", Some(tag), Some(640), Some(90))
                }),
                id: v.id,
                name: v.name,
                collection_type: v.collection_type,
                origin_server_id: None,
                origin_server_name: None,
                federated_sources: Vec::new(),
            })
            .collect();
        federation::tag_views(&mut views, &member.tag);
        views
    });
    let youtube_view = views
        .iter()
        .flatten()
        .find(|v| classify_library(v) == ViewCategory::YouTube);
    let youtube = async {
        match youtube_view {
            Some(view) => {
                jf.fetch_library_media(url, uid, tok, Some(&view.id), Some("youtube"), None)
                    .await
            }
            None => Ok(Vec::new()),
        }
    };
    let rows = views
        .iter()
        .flatten()
        .filter(|_| member.recent.by_library)
        .filter_map(|view| Some((view.id.as_str(), recent_kind(view)?)))
        .map(|(id, kind)| async move {
            let items = fetch_recent(jf, member, Some(id), kind, RECENT_KIND_LIMIT as u32).await;
            (id.to_owned(), member.tagged(items))
        });
    let (youtube, recent_libraries) = tokio::join!(youtube, join_all(rows));
    let youtube_ids = item_ids(&youtube);
    HomeLists {
        views,
        continue_watching: member.tagged(continue_watching),
        next_up: member.tagged(next_up),
        recent: member.tagged(without(recent, &youtube_ids)),
        recent_movies: member.tagged(without(recent_movies, &youtube_ids)),
        recent_shows: member.tagged(recent_shows),
        recent_libraries,
        youtube: member.tagged(youtube),
    }
}

/// Titles for the spotlight, picked at random from the whole library, so that it isn't always the
/// newest ones.
pub async fn load_spotlight(
    jf: &JellyfinService,
    member: &ValidatedMember,
) -> anyhow::Result<Vec<MediaItem>> {
    let (url, uid, tok) = member.credentials();
    let picks = jf
        .fetch_library_media(
            url,
            uid,
            tok,
            None,
            Some("spotlight"),
            Some(SPOTLIGHT_PICKS),
        )
        .await;
    member.tagged(picks)
}

/// The second stage: the full libraries, leaving out the YouTube videos the first one found.
pub async fn load_catalogs(
    jf: &JellyfinService,
    member: &ValidatedMember,
    youtube: &[MediaItem],
) -> CatalogLists {
    fetch_catalogs(jf, member).await.without_videos(youtube)
}

/// The full libraries as the server lists them, YouTube videos among the movies.
async fn fetch_catalogs(jf: &JellyfinService, member: &ValidatedMember) -> CatalogLists {
    let (url, uid, tok) = member.credentials();
    let (movies, shows) = tokio::join!(
        jf.fetch_library_media(url, uid, tok, None, Some("movies"), None),
        jf.fetch_library_media(url, uid, tok, None, Some("tvshows"), None),
    );
    CatalogLists {
        movies: member.tagged(movies),
        shows: member.tagged(shows),
    }
}

/// Load one server whole, both stages at once. `home` is told of the first one when it is there
/// before the libraries, which come with what is returned.
pub async fn load_member_telling(
    jf: Arc<JellyfinService>,
    target: MemberTarget,
    home: impl FnOnce(MemberSnapshot),
) -> MemberSnapshot {
    let tag = target.tag.clone();
    let failed = |reason: String, auth_unauthorized| MemberSnapshot {
        auth_unauthorized,
        views_err: Some(reason.clone()),
        ping: Err(reason),
        ..MemberSnapshot::empty(&tag)
    };
    let unverified = target
        .session
        .server_id
        .as_deref()
        .is_none_or(str::is_empty);
    let member = match validate_member(&jf, target).await {
        Ok(member) => member,
        Err(MemberUnavailable::NeedsSignIn) => {
            let reason = if unverified {
                tr("Sign in again to verify this server")
            } else {
                tr("Sign in again from Profiles")
            };
            return failed(reason.into(), true);
        }
        Err(MemberUnavailable::Unreachable(err)) => return failed(user_facing_error(&err), false),
    };
    let first = async {
        let snapshot = member.snapshot(load_home_snapshot(&jf, &member).await);
        if snapshot.views_err.is_none() {
            home(snapshot.clone());
        }
        snapshot
    };
    let (mut snapshot, catalogs) = tokio::join!(first, fetch_catalogs(&jf, &member));
    let catalogs = catalogs.without_videos(&snapshot.youtube);
    snapshot.movies = catalogs.movies.unwrap_or_default();
    snapshot.shows = catalogs.shows.unwrap_or_default();
    snapshot
}

impl CatalogLists {
    fn without_videos(self, youtube: &[MediaItem]) -> Self {
        let ids = youtube.iter().map(|m| m.id.clone()).collect();
        Self {
            movies: without(self.movies, &ids),
            shows: self.shows,
        }
    }
}

impl ValidatedMember {
    fn credentials(&self) -> (&str, &str, &str) {
        let s = &self.session;
        (&s.server_url, &s.user_id, &s.token)
    }

    /// What the first stage returned. A list that failed is empty.
    fn snapshot(&self, home: HomeLists) -> MemberSnapshot {
        MemberSnapshot {
            loaded_url: self.session.server_url.clone(),
            is_admin: self.is_admin,
            can_convert: self.can_convert,
            can_download: self.can_download,
            views_err: home.views.as_ref().err().map(user_facing_error),
            views: home.views.unwrap_or_default(),
            continue_watching: home.continue_watching.unwrap_or_default(),
            next_up: home.next_up.unwrap_or_default(),
            recent: home.recent.unwrap_or_default(),
            recent_movies: home.recent_movies.unwrap_or_default(),
            recent_shows: home.recent_shows.unwrap_or_default(),
            recent_libraries: home
                .recent_libraries
                .into_iter()
                .map(|(id, items)| (id, items.unwrap_or_default()))
                .collect(),
            youtube: home.youtube.unwrap_or_default(),
            ping: Ok((self.info.clone(), self.ping_ms)),
            ..MemberSnapshot::empty(&self.tag)
        }
    }

    fn tagged(&self, list: Loaded<MediaItem>) -> Loaded<MediaItem> {
        list.map(|mut items| {
            federation::tag_items(&mut items, &self.tag);
            items
        })
    }
}

fn item_ids(list: &Loaded<MediaItem>) -> HashSet<String> {
    list.iter().flatten().map(|m| m.id.clone()).collect()
}

fn without(list: Loaded<MediaItem>, ids: &HashSet<String>) -> Loaded<MediaItem> {
    list.map(|items| items.into_iter().filter(|m| !ids.contains(&m.id)).collect())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::{Value, json};

    use super::super::load_member_snapshot;
    use super::super::pool::tests::{member, serve, target};
    use super::*;
    use crate::jellyfin::is_unauthorized;

    /// Library ids are only sent on when they look like Jellyfin's.
    const YOUTUBE_VIEW: &str = "0123456789abcdef0123456789abcdef";
    const MOVIES_VIEW: &str = "fedcba9876543210fedcba9876543210";

    /// A server with a YouTube library whose videos also turn up among the movies. Requests whose
    /// path contains `failing` get a 500, and the sign-in check is refused if `signed_out`.
    async fn library(failing: &'static str, signed_out: bool) -> (String, Arc<Mutex<Vec<String>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let items = |ids: &[&str], kind: &str| {
            let list: Vec<Value> = ids
                .iter()
                .map(|id| json!({ "Id": id, "Name": id, "Type": kind }))
                .collect();
            json!({ "Items": list })
        };
        let url = serve(move |path| {
            log.lock().unwrap().push(path.to_string());
            if !failing.is_empty() && path.contains(failing) {
                return ("500 Internal Server Error", Value::Null);
            }
            let body = if path.starts_with("/System/Info/Public") {
                json!({ "ServerName": "Server a", "Version": "12.4.0", "Id": "jf-a" })
            } else if path.starts_with("/Users/Me") {
                if signed_out {
                    return ("401 Unauthorized", Value::Null);
                }
                json!({ "Id": "u-a", "Name": "viewer", "Policy": { "IsAdministrator": true } })
            } else if path.starts_with("/Users/u-a/Views") {
                json!({ "Items": [
                    { "Id": MOVIES_VIEW, "Name": "Movies", "CollectionType": "movies",
                      "ImageTags": { "Primary": "t1" } },
                    { "Id": YOUTUBE_VIEW, "Name": "YouTube" },
                ] })
            } else if path.contains(YOUTUBE_VIEW) {
                items(&["clip-1", "clip-2"], "Video")
            } else if path.contains("IncludeItemTypes=Movie%2CSeries") {
                items(&["clip-2", "heat", "show-1", "clip-1"], "Movie")
            } else if path.contains("IncludeItemTypes=Movie&SortBy=DateCreated") {
                items(&["heat", "clip-1", "arrival"], "Movie")
            } else if path.contains("IncludeItemTypes=Movie&SortBy=SortName") {
                items(&["arrival", "clip-1", "clip-2", "heat"], "Movie")
            } else if path.contains("IncludeItemTypes=Series") {
                items(&["show-1", "show-2"], "Series")
            } else if path.starts_with("/Shows/NextUp") {
                items(&["episode-4"], "Episode")
            } else {
                items(&["episode-3", "heat"], "Episode")
            };
            ("200 OK", body)
        })
        .await;
        (url, seen)
    }

    /// What both ways of loading must agree on.
    #[derive(Debug, PartialEq, Default)]
    struct Summary {
        signed_out: bool,
        is_admin: Option<bool>,
        views_error: Option<String>,
        lists: Vec<(&'static str, Vec<String>)>,
    }

    fn rows<'a>(list: impl IntoIterator<Item = &'a MediaItem>) -> Vec<String> {
        list.into_iter()
            .map(|m| format!("{:?}/{:?}/{}", m.origin_server_id, m.origin_user_id, m.id))
            .collect()
    }

    fn view_rows<'a>(list: impl IntoIterator<Item = &'a LibraryView>) -> Vec<String> {
        list.into_iter()
            .map(|v| format!("{:?}/{}/{}", v.origin_server_id, v.id, v.name))
            .collect()
    }

    fn at_once(s: &MemberSnapshot) -> Summary {
        Summary {
            signed_out: s.auth_unauthorized,
            is_admin: s.is_admin,
            views_error: s.views_err.clone(),
            lists: vec![
                ("views", view_rows(&s.views)),
                ("continue watching", rows(&s.continue_watching)),
                ("next up", rows(&s.next_up)),
                ("recent", rows(&s.recent)),
                ("recent movies", rows(&s.recent_movies)),
                ("recent shows", rows(&s.recent_shows)),
                ("movies", rows(&s.movies)),
                ("shows", rows(&s.shows)),
                ("youtube", rows(&s.youtube)),
            ],
        }
    }

    fn in_stages(m: &ValidatedMember, h: &HomeLists, c: &CatalogLists) -> Summary {
        Summary {
            signed_out: false,
            is_admin: m.is_admin,
            views_error: h.views.as_ref().err().map(user_facing_error),
            lists: vec![
                ("views", view_rows(h.views.iter().flatten())),
                (
                    "continue watching",
                    rows(h.continue_watching.iter().flatten()),
                ),
                ("next up", rows(h.next_up.iter().flatten())),
                ("recent", rows(h.recent.iter().flatten())),
                ("recent movies", rows(h.recent_movies.iter().flatten())),
                ("recent shows", rows(h.recent_shows.iter().flatten())),
                ("movies", rows(c.movies.iter().flatten())),
                ("shows", rows(c.shows.iter().flatten())),
                ("youtube", rows(h.youtube.iter().flatten())),
            ],
        }
    }

    async fn staged(url: &str) -> (ValidatedMember, HomeLists, CatalogLists) {
        let jf = JellyfinService::new();
        let member = validate_member(&jf, target(&member("a", url)))
            .await
            .unwrap();
        let home = load_home_snapshot(&jf, &member).await;
        let videos: Vec<MediaItem> = home.youtube.iter().flatten().cloned().collect();
        let catalogs = load_catalogs(&jf, &member, &videos).await;
        (member, home, catalogs)
    }

    /// Requests in a fixed order, since each stage sends several at once.
    fn requests(seen: &Mutex<Vec<String>>) -> Vec<String> {
        let mut list = std::mem::take(&mut *seen.lock().unwrap());
        list.sort();
        list
    }

    #[tokio::test]
    async fn loading_in_stages_gives_what_loading_at_once_does() {
        for failing in [
            "",
            "/Views",
            "Items/Resume",
            "/Shows/NextUp",
            "SortBy=DateCreated",
            "SortBy=SortName",
            YOUTUBE_VIEW,
        ] {
            let (url, seen) = library(failing, false).await;
            let whole =
                load_member_snapshot(Arc::new(JellyfinService::new()), target(&member("a", &url)))
                    .await;
            let asked = requests(&seen);
            assert!(
                asked.iter().any(|p| p.contains(failing)),
                "nothing asks for {failing:?}"
            );
            let (member, home, catalogs) = staged(&url).await;
            assert_eq!(
                in_stages(&member, &home, &catalogs),
                at_once(&whole),
                "failing: {failing:?}"
            );
            assert_eq!(requests(&seen), asked, "failing: {failing:?}");
            if failing.is_empty() {
                assert_eq!(whole.recent.len(), 2, "the YouTube videos are left out");
                assert_eq!(whole.movies.len(), 2);
                assert_eq!(whole.youtube.len(), 2);
                assert!(asked.iter().any(|p| p.contains(YOUTUBE_VIEW)));
            }
        }
    }

    #[tokio::test]
    async fn a_library_with_a_picture_has_its_address() {
        let (url, _) = library("", false).await;
        let jf = JellyfinService::new();
        let member = validate_member(&jf, target(&member("a", &url)))
            .await
            .unwrap();
        let views = load_home_snapshot(&jf, &member).await.views.unwrap();
        let picture = views[0].image_url.as_deref().unwrap();
        let expected = format!("{url}/Items/{MOVIES_VIEW}/Images/Primary?");
        assert!(picture.starts_with(&expected) && picture.contains("tag=t1"));
        assert_eq!(views[1].image_url, None);
    }

    #[tokio::test]
    async fn recent_rows_are_asked_for_as_home_wants_them() {
        let (url, seen) = library("", false).await;
        let jf = JellyfinService::new();
        let mut target = target(&member("a", &url));
        for (hide_watched, by_library) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            target.recent = RecentChoices {
                hide_watched,
                by_library,
            };
            let member = validate_member(&jf, target.clone()).await.unwrap();
            let home = load_home_snapshot(&jf, &member).await;
            let asked = requests(&seen);
            let recent: Vec<&String> = asked
                .iter()
                .filter(|p| p.contains("SortBy=DateCreated&"))
                .collect();
            let rows = if by_library { 2 } else { 0 };
            assert_eq!(recent.len(), 3 + rows, "{recent:?}");
            let unwatched = |p: &&String| p.contains("IsPlayed=false");
            assert_eq!(asked.iter().all(|p| !unwatched(&p)), !hide_watched);
            assert_eq!(recent.iter().all(unwatched), hide_watched);
            let in_youtube = recent.iter().filter(|p| p.contains(YOUTUBE_VIEW));
            assert_eq!(in_youtube.count(), rows / 2);
            let ids: Vec<&str> = home.recent_libraries.iter().map(|(id, _)| &**id).collect();
            assert_eq!(ids, [MOVIES_VIEW, YOUTUBE_VIEW][..rows]);
            for (_, items) in &home.recent_libraries {
                let items = items.as_ref().unwrap();
                assert!(items.iter().all(|m| m.origin_server_id.is_some()));
            }
        }
    }

    #[tokio::test]
    async fn rows_are_full_when_a_server_returns_watched_shows_among_movies() {
        for version in ["10.11.11", "12.4.0"] {
            // As those answer when every other of 80 shows is watched.
            let url = serve(move |path| {
                let limit = path.split("Limit=").nth(1).unwrap_or("1000");
                let limit: usize = limit.split('&').next().unwrap().parse().unwrap();
                let unwatched = path.contains("IsPlayed=false");
                let alone = path.contains("IncludeItemTypes=Series&");
                let exact = unwatched && (alone || version == "12.4.0");
                let shows = (0..80).filter(|n| !exact || n % 2 == 1);
                let shows = shows.take(limit).map(|n| {
                    json!({ "Id": format!("s{n}"), "Name": format!("Show {n}"), "Type": "Series",
                        "UserData": { "Played": n % 2 == 0 } })
                });
                let body = if path.starts_with("/System/Info/Public") {
                    json!({ "ServerName": "Server a", "Version": version, "Id": "jf-a" })
                } else if path.starts_with("/Users/Me") {
                    json!({ "Id": "u-a", "Name": "viewer" })
                } else if path.contains("SortBy=DateCreated") {
                    json!({ "Items": shows.collect::<Vec<_>>() })
                } else {
                    json!({ "Items": [] })
                };
                ("200 OK", body)
            })
            .await;
            let jf = JellyfinService::new();
            let mut target = target(&member("a", &url));
            target.recent.hide_watched = true;
            let member = validate_member(&jf, target).await.unwrap();
            let home = load_home_snapshot(&jf, &member).await;
            for (list, limit) in [(home.recent, 32), (home.recent_shows, 24)] {
                let ids: Vec<String> = list.unwrap().into_iter().map(|m| m.id).collect();
                let unwatched: Vec<String> =
                    (0..limit).map(|n| format!("s{}", n * 2 + 1)).collect();
                assert_eq!(ids, unwatched, "{version}");
            }
        }
    }

    #[tokio::test]
    async fn a_refused_sign_in_stops_both_before_any_list() {
        let (url, seen) = library("", true).await;
        let whole =
            load_member_snapshot(Arc::new(JellyfinService::new()), target(&member("a", &url)))
                .await;
        assert!(whole.auth_unauthorized && whole.views.is_empty());
        let asked = requests(&seen);
        assert_eq!(asked.len(), 2);
        let result = validate_member(&JellyfinService::new(), target(&member("a", &url))).await;
        assert!(matches!(result, Err(MemberUnavailable::NeedsSignIn)));
        assert_eq!(requests(&seen), asked);
    }

    #[tokio::test]
    async fn each_list_keeps_its_own_error() {
        let url = serve(|path| {
            if path.starts_with("/System/Info/Public") {
                (
                    "200 OK",
                    json!({ "ServerName": "Server a", "Version": "12.4.0", "Id": "jf-a" }),
                )
            } else if path.starts_with("/Users/Me") {
                ("200 OK", json!({ "Id": "u-a", "Name": "viewer" }))
            } else if path.contains("IncludeItemTypes=Series&SortBy=SortName") {
                ("401 Unauthorized", Value::Null)
            } else {
                ("200 OK", json!({ "Items": [] }))
            }
        })
        .await;
        let (_, home, catalogs) = staged(&url).await;
        assert!(home.views.is_ok() && catalogs.movies.is_ok());
        assert!(is_unauthorized(&catalogs.shows.unwrap_err()));
    }
}

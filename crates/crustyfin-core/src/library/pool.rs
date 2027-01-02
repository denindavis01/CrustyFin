//! The servers of a Unified Library: loading each one, sending each request about an item to the
//! server it came from, and writing changes to every copy of a title.

use std::collections::BTreeSet;
use std::sync::Arc;

use futures::future::join_all;

use super::recent::RecentChoices;
use super::staged::load_member_telling;
use crate::federation::{self, MergeBase, OriginTag};
use crate::i18n::tr;
use crate::jellyfin::{JellyfinService, PersonFilter, PublicServerInfo, user_facing_error};
use crate::models::{
    FederatedItemRef, JellyfinServer, JellyfinSession, LibraryView, MediaItem, MediaSourceItem,
    SeasonItem, SourceKey,
};
use crate::normalizer::normalize_jellyfin_item;
use crate::upcoming::{self, UpcomingEpisode};

/// How many items each Home row keeps when several servers' rows are combined.
pub(crate) const RECENT_LIMIT: usize = 32;
pub(crate) const RECENT_KIND_LIMIT: usize = 24;
pub const RESUME_LIMIT: usize = 16;

#[derive(Clone, Copy)]
pub enum UserChange {
    Watched(bool),
    Favorite(bool),
    Progress(i64),
}

impl UserChange {
    /// Note the change on `item`, if it has this copy.
    pub fn apply_to(self, item: &mut MediaItem, server: &str, id: &str) {
        let now = chrono::Utc::now().timestamp();
        item.update_copy(server, id, |state| match self {
            // Either mark takes the place away, and Jellyfin forgets when an unwatched title was
            // played.
            Self::Watched(played) => {
                state.played = Some(played);
                state.progress = Some(0);
                state.last_played = played.then_some(now);
            }
            Self::Favorite(favorite) => state.favorite = Some(favorite),
            Self::Progress(pos) => {
                state.progress = Some(pos);
                if pos > 0 {
                    state.last_played = Some(now);
                }
            }
        });
    }
}

/// Told of each error a server gave, with that server's id, before the pool leaves the server out
/// of its answer. It runs inline, so it should only take note.
#[derive(Clone)]
pub struct MemberErrorSink(Arc<dyn Fn(&str, &anyhow::Error) + Send + Sync>);

impl MemberErrorSink {
    pub fn new(sink: impl Fn(&str, &anyhow::Error) + Send + Sync + 'static) -> Self {
        Self(Arc::new(sink))
    }

    pub fn report(&self, server_id: &str, err: &anyhow::Error) {
        (self.0)(server_id, err);
    }
}

impl std::fmt::Debug for MemberErrorSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MemberErrorSink")
    }
}

/// A show's seasons, and the episodes of `season` (its key). They are empty until they came.
#[derive(Debug, Clone, Default)]
pub struct ShowEpisodes {
    pub seasons: Vec<SeasonItem>,
    /// It can also be one that [`upcoming::shown`] adds, which has no episodes here.
    pub season: Option<String>,
    pub episodes: Vec<MediaItem>,
    /// Those of all seasons that haven't come out yet. They come last.
    pub upcoming: Vec<UpcomingEpisode>,
}

/// The titles that were marked with a collection on one server.
#[derive(Debug, Clone)]
pub struct MarkedAlong {
    pub server_id: String,
    pub ids: BTreeSet<String>,
    /// The server said so.
    pub confirmed: bool,
}

/// The servers to ask, cloned out of the state for background tasks. The primary comes first.
#[derive(Debug, Clone, Default)]
pub struct PoolView {
    primary_offline: bool,
    members: Vec<(OriginTag, JellyfinSession)>,
    error_sink: Option<MemberErrorSink>,
}

impl PoolView {
    /// `members` holds the servers that can be asked, the primary first. When the primary can't
    /// be, `primary_offline` keeps another server from standing in for it.
    pub fn new(members: Vec<(OriginTag, JellyfinSession)>, primary_offline: bool) -> Self {
        Self {
            primary_offline,
            members,
            error_sink: None,
        }
    }

    pub fn with_error_sink(mut self, sink: MemberErrorSink) -> Self {
        self.error_sink = Some(sink);
        self
    }

    fn report(&self, server_id: &str, err: &anyhow::Error) {
        if let Some(sink) = &self.error_sink {
            sink.report(server_id, err);
        }
    }

    pub fn members(&self) -> &[(OriginTag, JellyfinSession)] {
        &self.members
    }

    /// Only the servers that `keep` names.
    pub fn only(mut self, keep: impl Fn(&str) -> bool) -> Self {
        let primary = self.members.first().map(|(tag, _)| keep(&tag.server_id));
        self.primary_offline |= primary != Some(true);
        self.members.retain(|(tag, _)| keep(&tag.server_id));
        self
    }

    /// Only untagged legacy rows belong to the primary. Never substitute a different account.
    pub fn get(&self, server_id: Option<&str>) -> Option<&(OriginTag, JellyfinSession)> {
        match server_id.filter(|s| !s.is_empty()) {
            None if !self.primary_offline => self.members.first(),
            None => None,
            Some(id) => self.members.iter().find(|(tag, _)| tag.server_id == id),
        }
    }

    /// The copies of `item` that can be asked for, each with its server and its id there.
    pub fn copies(&self, item: &MediaItem) -> Vec<(OriginTag, JellyfinSession, String)> {
        federation::item_origins(item)
            .into_iter()
            .filter_map(|o| {
                let (t, s) = self.get(Some(&o.server_id))?;
                if o.user_id.as_ref().is_some_and(|uid| uid != &s.user_id) {
                    return None;
                }
                Some((t.clone(), s.clone(), o.item_id))
            })
            .collect()
    }

    /// The episode to go on with in a show: what its servers recommend, else the first one that
    /// hasn't been watched.
    pub async fn next_in_series(
        &self,
        jf: &JellyfinService,
        show: &MediaItem,
    ) -> anyhow::Result<MediaItem> {
        let targets = self.copies(show);
        anyhow::ensure!(
            !targets.is_empty(),
            tr("The server this show is on isn't connected")
        );
        let copies = join_all(
            targets
                .into_iter()
                .map(|(tag, sess, series_id)| async move {
                    let (url, uid, tok) = (&sess.server_url, &sess.user_id, &sess.token);
                    let next = jf.fetch_next_up(url, uid, tok, 1, Some(&series_id)).await;
                    if let Err(err) = &next {
                        self.report(&tag.server_id, err);
                    }
                    let recommended = next
                        .unwrap_or_default()
                        .into_iter()
                        .find(|ep| ep.series_id.as_ref() == Some(&series_id));
                    if let Some(mut ep) = recommended {
                        federation::tag_item(&mut ep, &tag);
                        return (true, vec![ep]);
                    }
                    let mut episodes: Vec<_> = jf
                        .get_series_episodes(url, &series_id, uid, tok)
                        .await
                        .unwrap_or_default()
                        .into_iter()
                        .filter_map(|e| serde_json::to_value(e).ok())
                        .map(|v| normalize_jellyfin_item(&v, url))
                        .collect();
                    federation::tag_items(&mut episodes, &tag);
                    (false, episodes)
                }),
        )
        .await;
        federation::choose_series_episode(copies)
            .ok_or_else(|| anyhow::anyhow!(tr("No playable episodes found for series")))
    }

    /// An item's details from every server holding it, merged, plus for a show its seasons and
    /// the episodes of `preferred_season` (else the first season). A server that fails is left
    /// out; it only errors when none answers.
    pub async fn fetch_details_bundle(
        &self,
        jf: &JellyfinService,
        item: &MediaItem,
        preferred_season: Option<String>,
    ) -> anyhow::Result<(MediaItem, ShowEpisodes)> {
        self.fetch_details_telling(jf, item, preferred_season, true, &|_| {})
            .await
    }

    /// Like [`Self::fetch_details_bundle`]. `early` is told of a show's seasons, and then of its
    /// episodes, as they come. Without `with_upcoming` the servers aren't asked what is still to
    /// come, as when `item` leaves out copies that may have it already.
    pub async fn fetch_details_telling(
        &self,
        jf: &JellyfinService,
        item: &MediaItem,
        preferred_season: Option<String>,
        with_upcoming: bool,
        early: &(dyn Fn(&ShowEpisodes) + Send + Sync),
    ) -> anyhow::Result<(MediaItem, ShowEpisodes)> {
        let targets = self.copies(item);
        if targets.is_empty() {
            anyhow::bail!(tr("The server this title is on isn't connected"));
        }
        let is_series = |item: &MediaItem| {
            let kind = item.media_type.as_deref();
            kind.is_some_and(|t| t.eq_ignore_ascii_case("Series"))
        };
        let details = join_all(targets.iter().map(|(t, s, id)| async move {
            let no_preview = |err: &anyhow::Error| self.report(&t.server_id, err);
            let details = jf.fetch_typed_item_details_noting(
                &s.server_url,
                &s.user_id,
                id,
                &s.token,
                &no_preview,
            );
            let mut d = details.await?;
            federation::tag_item(&mut d, t);
            anyhow::Ok(d)
        }));
        // A series card already identifies the show. Load its seasons and episodes while
        // Jellyfin returns the details and episode preview.
        let known = is_series(item).then(|| federation::item_origins(item));
        let preferred = preferred_season.clone();
        let show = async {
            match &known {
                Some(show) => {
                    let show = self.fetch_show(jf, show, preferred, with_upcoming, early);
                    Some(show.await)
                }
                None => None,
            }
        };
        let (results, show) = tokio::join!(details, show);
        let mut first_err = None;
        let mut copies = Vec::new();
        for ((tag, _, _), r) in targets.iter().zip(results) {
            match r {
                Ok(d) => copies.push(d),
                Err(e) => {
                    self.report(&tag.server_id, &e);
                    first_err.get_or_insert(e);
                }
            }
        }
        if copies.is_empty() {
            return Err(first_err.unwrap_or_else(|| anyhow::anyhow!(tr("No server answered"))));
        }
        let details = federation::merge_group(copies, MergeBase::First);

        if !is_series(&details) {
            return Ok((details, ShowEpisodes::default()));
        }
        let show = match show {
            Some(show) => show,
            None => {
                let origins = federation::item_origins(&details);
                self.fetch_show(jf, &origins, preferred_season, with_upcoming, early)
                    .await
            }
        };
        Ok((details, show))
    }

    /// A show's seasons, the episodes of `preferred_season` or else of the first one, and what is
    /// still to come.
    async fn fetch_show(
        &self,
        jf: &JellyfinService,
        series_origins: &[FederatedItemRef],
        preferred_season: Option<String>,
        with_upcoming: bool,
        early: &(dyn Fn(&ShowEpisodes) + Send + Sync),
    ) -> ShowEpisodes {
        let unreleased = preferred_season
            .as_deref()
            .and_then(upcoming::unreleased_season);
        let on_servers = async {
            let seasons = self.fetch_merged_seasons(jf, series_origins).await;
            let found = preferred_season.as_ref().and_then(|want| {
                // The first episode of an unreleased season may be there by now.
                let is_it = |s: &&SeasonItem| {
                    s.contains_key(want) || unreleased.is_some_and(|n| n == s.season_number)
                };
                seasons.iter().find(is_it).map(SeasonItem::key)
            });
            let season = match found {
                None if unreleased.is_some() => preferred_season.clone(),
                None => seasons.first().map(SeasonItem::key),
                found => found,
            };
            let show = ShowEpisodes {
                seasons,
                season,
                ..Default::default()
            };
            self.with_episodes(jf, series_origins, show, early).await
        };
        let to_come = async {
            match with_upcoming {
                true => self.fetch_upcoming(jf, series_origins).await,
                false => Vec::new(),
            }
        };
        let (mut show, upcoming) = tokio::join!(on_servers, to_come);
        show.upcoming = upcoming;
        // A file can come between the two answers.
        upcoming::drop_loaded(&mut show.upcoming, &show.episodes);
        let chosen = show.season.as_deref();
        let chosen = chosen.and_then(upcoming::unreleased_season);
        if with_upcoming && chosen.is_some_and(|n| !upcoming::has_season(&show.upcoming, n)) {
            show.season = show.seasons.first().map(SeasonItem::key);
            show = self.with_episodes(jf, series_origins, show, early).await;
        }
        show
    }

    /// Add the episodes of the season that is chosen, when it is on a server.
    async fn with_episodes(
        &self,
        jf: &JellyfinService,
        series_origins: &[FederatedItemRef],
        mut show: ShowEpisodes,
        early: &(dyn Fn(&ShowEpisodes) + Send + Sync),
    ) -> ShowEpisodes {
        let mut seasons = show.seasons.iter();
        let chosen = seasons.find(|s| Some(s.key()) == show.season);
        if let Some(origins) = chosen.map(federation::season_origins) {
            early(&show);
            show.episodes = self
                .fetch_merged_episodes(jf, &origins, series_origins)
                .await
                .unwrap_or_default();
            early(&show);
        }
        show
    }

    /// The episodes of a show that haven't come out yet, as far as its servers know of them. One
    /// that any of them has already isn't among them. A server that fails is left out.
    async fn fetch_upcoming(
        &self,
        jf: &JellyfinService,
        series_origins: &[FederatedItemRef],
    ) -> Vec<UpcomingEpisode> {
        let copies: Vec<_> = series_origins
            .iter()
            .filter_map(|o| {
                let (tag, session) = self.get(Some(&o.server_id))?;
                let same = o.user_id.as_ref().is_none_or(|id| id == &session.user_id);
                same.then_some((tag, session, &o.item_id))
            })
            .collect();
        let answers = join_all(copies.iter().map(|(tag, s, id)| async move {
            let (url, user, token) = (&s.server_url, &s.user_id, &s.token);
            let list = jf.upcoming_episodes(url, user, id, token).await;
            let list = list.inspect_err(|err| self.report(&tag.server_id, err));
            (url.clone(), list.unwrap_or_default())
        }))
        .await;
        let mut upcoming = upcoming::unreleased(&answers);
        if upcoming.is_empty() || copies.len() < 2 {
            return upcoming;
        }
        // Another server can have one early, or know another date for it.
        let lists = join_all(copies.iter().map(|(tag, s, id)| async move {
            let (url, user, token) = (&s.server_url, &s.user_id, &s.token);
            let list = jf.episodes_on_server(url, user, id, token).await;
            list.inspect_err(|err| self.report(&tag.server_id, err))
        }))
        .await;
        // Rather nothing than one that the server that failed may have.
        let Ok(lists) = lists.into_iter().collect::<Result<Vec<_>, _>>() else {
            return Vec::new();
        };
        let real = upcoming::on_servers(lists.iter().flatten());
        upcoming.retain(|e| !real.contains(&(e.season, e.episode)));
        upcoming
    }

    async fn tagged_seasons(
        jf: &JellyfinService,
        tag: &OriginTag,
        session: &JellyfinSession,
        series_id: &str,
        sink: Option<&MemberErrorSink>,
    ) -> Vec<SeasonItem> {
        let mut seasons = jf
            .fetch_typed_show_seasons(
                &session.server_url,
                &session.user_id,
                series_id,
                &session.token,
            )
            .await
            .inspect_err(|err| {
                if let Some(sink) = sink {
                    sink.report(&tag.server_id, err);
                }
            })
            .unwrap_or_default();
        for season in &mut seasons {
            if season.series_id.is_empty() {
                season.series_id = series_id.to_owned();
            }
        }
        federation::tag_seasons(&mut seasons, tag);
        seasons
    }

    /// A show's seasons from every server holding it, matched by number.
    pub async fn fetch_merged_seasons(
        &self,
        jf: &JellyfinService,
        series_origins: &[FederatedItemRef],
    ) -> Vec<SeasonItem> {
        let futs: Vec<_> = series_origins
            .iter()
            .filter_map(|o| {
                let (t, s) = self.get(Some(&o.server_id))?;
                if o.user_id.as_ref().is_some_and(|uid| uid != &s.user_id) {
                    return None;
                }
                Some(Self::tagged_seasons(
                    jf,
                    t,
                    s,
                    &o.item_id,
                    self.error_sink.as_ref(),
                ))
            })
            .collect();
        federation::merge_seasons(join_all(futs).await)
    }

    /// What each server that has a collection says is in it.
    async fn collection_lists(
        &self,
        jf: &JellyfinService,
        collection: &MediaItem,
    ) -> Vec<(String, anyhow::Result<Vec<MediaItem>>)> {
        let copies = self.copies(collection).into_iter();
        join_all(copies.map(|(t, s, id)| async move {
            let titles = jf
                .fetch_collection_titles(&s.server_url, &s.user_id, &s.token, &id)
                .await
                .inspect_err(|err| self.report(&t.server_id, err))
                .map(|mut titles| {
                    federation::tag_items(&mut titles, &t);
                    titles
                });
            (t.server_id, titles)
        }))
        .await
    }

    /// What is in a collection, on every server that has it. A server that fails is left out; it
    /// only errors when none answers.
    pub async fn fetch_collection_titles(
        &self,
        jf: &JellyfinService,
        collection: &MediaItem,
    ) -> anyhow::Result<Vec<MediaItem>> {
        let lists = self.collection_lists(jf, collection).await;
        anyhow::ensure!(
            !lists.is_empty(),
            tr("The server this title is on isn't connected")
        );
        let mut first_err = None;
        let mut per_server = Vec::new();
        for (_, list) in lists {
            match list {
                Ok(titles) => per_server.push(titles),
                Err(err) => {
                    first_err.get_or_insert(err);
                }
            }
        }
        match first_err {
            Some(err) if per_server.is_empty() => Err(err),
            _ => Ok(federation::merge_catalog(per_server)),
        }
    }

    /// The titles Jellyfin marks along with `item`: a collection's. For a server that doesn't say,
    /// they are those its page shows, `listed`.
    pub async fn marked_along(
        &self,
        jf: &JellyfinService,
        item: &MediaItem,
        change: UserChange,
        listed: Vec<MediaItem>,
    ) -> Vec<MarkedAlong> {
        if !item.is_collection() || !matches!(change, UserChange::Watched(_)) {
            return Vec::new();
        }
        let lists = self.collection_lists(jf, item).await.into_iter();
        lists
            .map(|(server_id, list)| MarkedAlong {
                confirmed: list.is_ok(),
                ids: federation::copies_on(list.as_ref().unwrap_or(&listed), &server_id),
                server_id,
            })
            .collect()
    }

    /// What Play on a show or a collection starts: the show's next episode, or the collection's
    /// first title that hasn't been watched.
    pub async fn next_to_play(
        &self,
        jf: &JellyfinService,
        item: &MediaItem,
    ) -> anyhow::Result<MediaItem> {
        if !item.is_collection() {
            return self.next_in_series(jf, item).await;
        }
        let titles = self.fetch_collection_titles(jf, item).await?;
        let title = federation::choose_collection_title(titles)
            .ok_or_else(|| anyhow::anyhow!(tr("There is no video in this collection")))?;
        let kind = title.media_type.as_deref().unwrap_or_default();
        if kind.eq_ignore_ascii_case("Series") {
            return self.next_in_series(jf, &title).await;
        }
        Ok(title)
    }

    /// A person's page: their photo and bio from the server they were credited on, and the movies
    /// and shows they worked on across every server, one card per title, newest first.
    ///
    /// Only that server knows the person's id; the others, or every server when it is offline or
    /// gave no id, are asked by name. A server that fails is left out; it only errors when none
    /// answers.
    pub async fn fetch_person_page(
        &self,
        jf: &JellyfinService,
        person: &MediaItem,
    ) -> anyhow::Result<(Option<MediaItem>, Vec<MediaItem>)> {
        let name = person.title.trim();
        if self.members.is_empty() {
            anyhow::bail!(tr("No server is connected"));
        }
        // An empty PersonIds filter matches every title, so a person without an id goes by name.
        let id = person.id.trim();
        let home = self
            .get(person.origin_server_id.as_deref())
            .filter(|_| !id.is_empty());
        let home_id = home.map(|(t, _)| t.server_id.clone());
        let bio = async {
            let (tag, s) = home?;
            let mut p = jf
                .fetch_typed_item_details(&s.server_url, &s.user_id, id, &s.token)
                .await
                .inspect_err(|err| self.report(&tag.server_id, err))
                .ok()?;
            federation::tag_item(&mut p, tag);
            Some(p)
        };
        let lists = join_all(self.members.iter().map(|(t, s)| {
            let filter = if home_id.as_deref() == Some(t.server_id.as_str()) {
                PersonFilter::Id(id)
            } else {
                PersonFilter::Name(name)
            };
            async move {
                let mut items = jf
                    .fetch_person_filmography(&s.server_url, &s.user_id, &s.token, filter, 400)
                    .await
                    .inspect_err(|err| self.report(&t.server_id, err))?;
                federation::tag_items(&mut items, t);
                anyhow::Ok(items)
            }
        }));
        let (bio, results) = tokio::join!(bio, lists);
        let mut first_err = None;
        let mut per_server = Vec::new();
        for r in results {
            match r {
                Ok(l) => per_server.push(l),
                Err(e) if first_err.is_none() => first_err = Some(e),
                Err(_) => {}
            }
        }
        if per_server.is_empty()
            && let Some(e) = first_err
        {
            return Err(e);
        }
        let mut titles = federation::merge_catalog(per_server);
        federation::sort_newest_first(&mut titles);
        Ok((bio, titles))
    }

    /// One season's episodes from every server holding it, matched by episode number.
    pub async fn fetch_merged_episodes(
        &self,
        jf: &JellyfinService,
        season_origins: &[FederatedItemRef],
        series_origins: &[FederatedItemRef],
    ) -> anyhow::Result<Vec<MediaItem>> {
        let futs: Vec<_> = season_origins
            .iter()
            .filter_map(|o| {
                let (t, s) = self.get(Some(&o.server_id))?;
                if o.user_id.as_ref().is_some_and(|uid| uid != &s.user_id) {
                    return None;
                }
                let series_id = o.series_id.clone().or_else(|| {
                    series_origins
                        .iter()
                        .find(|r| r.server_id == o.server_id)
                        .map(|r| r.item_id.clone())
                })?;
                let (t, s, season_id) = (t.clone(), s.clone(), o.item_id.clone());
                Some(async move {
                    let mut eps = jf
                        .fetch_typed_season_episodes(
                            &s.server_url,
                            &s.user_id,
                            &series_id,
                            &season_id,
                            &s.token,
                        )
                        .await
                        .inspect_err(|err| self.report(&t.server_id, err))?;
                    federation::tag_items(&mut eps, &t);
                    anyhow::Ok(eps)
                })
            })
            .collect();
        let mut lists = Vec::new();
        let mut first_err = None;
        for r in join_all(futs).await {
            match r {
                Ok(l) => lists.push(l),
                Err(e) if first_err.is_none() => first_err = Some(e),
                Err(_) => {}
            }
        }
        if lists.is_empty()
            && let Some(e) = first_err
        {
            return Err(e);
        }
        Ok(federation::merge_episodes(lists))
    }

    /// The copy of `item` to play: the version picked (else the one to go on with, else the
    /// first), on its own server, with that server's ids. Other servers' versions are dropped from the copy, so the player only
    /// offers files on the server it streams from.
    pub fn playback_target(
        &self,
        item: &MediaItem,
        source_override: Option<&SourceKey>,
    ) -> Option<(MediaItem, JellyfinSession)> {
        let sources = item.media_sources.as_deref().unwrap_or_default();
        let src = match source_override {
            Some(key) => Some(sources.iter().find(|s| s.matches(key))?),
            None if sources.is_empty() => None,
            None => {
                let usual = item.origin_server_id.as_deref();
                let reachable = |s: &&MediaSourceItem| {
                    self.get(s.origin_server_id.as_deref().or(usual)).is_some()
                };
                let begun = item.copy_in_progress();
                let begun = begun.and_then(|c| sources.iter().find(|s| s.is_of(c)));
                let first = || sources.iter().find(reachable);
                Some(begun.filter(reachable).or_else(first)?)
            }
        };
        let origin = src
            .and_then(|s| s.origin_server_id.clone())
            .or_else(|| item.origin_server_id.clone());
        let origin_item_id = src
            .and_then(|s| s.origin_item_id.clone())
            .unwrap_or_else(|| item.id.clone());
        let (tag, session) = self.get(origin.as_deref())?.clone();
        let expected_user = src
            .and_then(|s| s.origin_user_id.as_deref())
            .or(item.origin_user_id.as_deref());
        if expected_user.is_some_and(|uid| uid != session.user_id) {
            return None;
        }
        let mut target = item.clone();
        target.origin_user_id = Some(session.user_id.clone());
        target.set_copy_state(item.state_for(origin.as_deref(), &origin_item_id));
        if origin != item.origin_server_id || origin_item_id != item.id {
            let copy = item
                .merged_origins
                .iter()
                .find(|o| o.item_id == origin_item_id && Some(&o.server_id) == origin.as_ref())?;
            target.id = origin_item_id;
            target.series_id = copy.series_id.clone();
            target.season_id = copy.season_id.clone();
        }
        if origin.is_some() {
            target.origin_server_id = Some(tag.server_id.clone());
            target.origin_server_name = Some(tag.server_name.clone());
        }
        if let Some(srcs) = target.media_sources.as_mut() {
            srcs.retain(|s| {
                (s.origin_server_id.is_none() || s.origin_server_id == target.origin_server_id)
                    && s.origin_item_id
                        .as_deref()
                        .is_none_or(|oid| oid == target.id)
            });
        }
        Some((target, session))
    }

    /// Include offline copies in the plan so failed writes are reported to the viewer.
    pub fn write_targets(
        &self,
        item: &MediaItem,
        server: &str,
        id: &str,
        cross_server: bool,
        skip_current: bool,
    ) -> Vec<(String, String, Option<JellyfinSession>)> {
        federation::item_origins(item)
            .into_iter()
            .filter(|o| {
                let same_server = o.server_id == server;
                (cross_server || same_server) && !(skip_current && same_server && o.item_id == id)
            })
            .map(|o| {
                let session = self
                    .get(Some(&o.server_id))
                    .filter(|(_, s)| o.user_id.as_ref().is_none_or(|id| id == &s.user_id))
                    .map(|(_, s)| s.clone());
                (o.server_id, o.item_id, session)
            })
            .collect()
    }

    #[cfg(test)]
    fn mirror_targets(
        &self,
        item: &MediaItem,
        server: Option<&str>,
        id: Option<&str>,
        cross: bool,
    ) -> Vec<(JellyfinSession, String)> {
        self.write_targets(item, server.unwrap(), id.unwrap(), cross, true)
            .into_iter()
            .filter_map(|(_, id, s)| Some((s?, id)))
            .collect()
    }

    /// Run `fetch` against each server in `targets` (server id + that server's own id for the
    /// thing being fetched, such as a library), tagging what comes back. Failures count as empty.
    pub async fn fan_out<F, Fut>(
        &self,
        targets: Vec<(String, String)>,
        fetch: F,
    ) -> Vec<Vec<MediaItem>>
    where
        F: Fn(&OriginTag, JellyfinSession, String) -> Fut,
        Fut: std::future::Future<Output = anyhow::Result<Vec<MediaItem>>>,
    {
        let futs: Vec<_> = targets
            .into_iter()
            .filter_map(|(server_id, id)| {
                let (t, s) = self.get(Some(&server_id))?;
                let t = t.clone();
                let fut = fetch(&t, s.clone(), id);
                Some(async move {
                    let mut items = fut
                        .await
                        .inspect_err(|err| self.report(&t.server_id, err))
                        .unwrap_or_default();
                    federation::tag_items(&mut items, &t);
                    items
                })
            })
            .collect();
        join_all(futs).await
    }
}

/// Run every planned write and return a separate outcome, including unavailable servers. The
/// outcomes say only whether each worked; `sink` is told why one didn't.
pub async fn send_changes(
    jf: Arc<JellyfinService>,
    targets: Vec<(String, String, Option<JellyfinSession>)>,
    change: UserChange,
    sink: Option<&MemberErrorSink>,
) -> Vec<(String, String, bool)> {
    join_all(targets.into_iter().map(|(server, id, session)| {
        let jf = jf.clone();
        async move {
            let ok = if let Some(s) = session {
                let (url, uid, tok) = (&s.server_url, &s.user_id, &s.token);
                match change {
                    UserChange::Watched(true) => jf.mark_played(url, uid, &id, tok).await,
                    UserChange::Watched(false) => jf.mark_unplayed(url, uid, &id, tok).await,
                    UserChange::Favorite(on) => jf.set_favorite(url, uid, &id, on, tok).await,
                    UserChange::Progress(_) => {
                        unreachable!("Resume positions are local to each copy")
                    }
                }
                .inspect_err(|err| {
                    if let Some(sink) = sink {
                        sink.report(&server, err);
                    }
                })
                .is_ok()
            } else {
                false
            };
            (server, id, ok)
        }
    }))
    .await
}

pub fn linked_profile<'a>(
    profiles: &'a [JellyfinSession],
    server: &JellyfinServer,
    uid: &str,
) -> Option<&'a JellyfinSession> {
    profiles.iter().find(|p| {
        p.user_id == uid
            && !uid.is_empty()
            && !p.token.is_empty()
            && server.matches_url(&p.server_url)
    })
}

/// What one server returned for the Home screen and catalogs.
#[derive(Debug, Clone)]
pub struct MemberSnapshot {
    pub tag: OriginTag,
    pub loaded_url: String,
    pub auth_unauthorized: bool,
    pub is_admin: Option<bool>,
    pub can_convert: Option<bool>,
    pub can_download: Option<bool>,
    pub views_err: Option<String>,
    pub views: Vec<LibraryView>,
    pub continue_watching: Vec<MediaItem>,
    pub next_up: Vec<MediaItem>,
    pub recent: Vec<MediaItem>,
    pub recent_movies: Vec<MediaItem>,
    pub recent_shows: Vec<MediaItem>,
    /// The newest titles of each library, by its id, when Home has rows for them.
    pub recent_libraries: Vec<(String, Vec<MediaItem>)>,
    pub movies: Vec<MediaItem>,
    pub shows: Vec<MediaItem>,
    pub youtube: Vec<MediaItem>,
    pub ping: Result<(PublicServerInfo, u64), String>,
}

impl MemberSnapshot {
    /// What is known of a server that hasn't returned anything.
    pub fn empty(tag: &OriginTag) -> Self {
        Self {
            tag: tag.clone(),
            loaded_url: String::new(),
            auth_unauthorized: false,
            is_admin: None,
            can_convert: None,
            can_download: None,
            views_err: None,
            views: vec![],
            continue_watching: vec![],
            next_up: vec![],
            recent: vec![],
            recent_movies: vec![],
            recent_shows: vec![],
            recent_libraries: vec![],
            movies: vec![],
            shows: vec![],
            youtube: vec![],
            ping: Err(String::new()),
        }
    }

    /// Whether the server returned this since the app was opened, as opposed to a Home that was
    /// saved by an earlier launch.
    pub fn is_live(&self) -> bool {
        !self.loaded_url.is_empty()
    }

    /// The episodes in Continue Watching that are marked along with the show or season `id`.
    pub fn watched_along(&self, id: &str, change: UserChange) -> Vec<String> {
        let part_of = |m: &&MediaItem| {
            let of = [&m.series_id, &m.season_id];
            m.id != id && of.iter().any(|of| of.as_deref() == Some(id))
        };
        match change {
            UserChange::Watched(true) => {
                let episodes = self.continue_watching.iter().filter(part_of);
                episodes.map(|m| m.id.clone()).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Note a change to this server's item `id` in every list.
    pub fn apply_change(&mut self, id: &str, change: UserChange) {
        let server = &self.tag.server_id;
        for items in [
            &mut self.continue_watching,
            &mut self.next_up,
            &mut self.recent,
            &mut self.recent_movies,
            &mut self.recent_shows,
            &mut self.movies,
            &mut self.shows,
            &mut self.youtube,
        ]
        .into_iter()
        .chain(self.recent_libraries.iter_mut().map(|(_, items)| items))
        {
            items
                .iter_mut()
                .for_each(|m| change.apply_to(m, server, id));
        }
        if matches!(change, UserChange::Watched(true)) {
            self.continue_watching
                .retain(|m| !m.has_origin(Some(server), id));
        }
    }
}

/// One server to load from.
#[derive(Debug, Clone)]
pub struct MemberTarget {
    pub tag: OriginTag,
    pub session: JellyfinSession,
    pub local_url: Option<String>,
    pub remote_url: Option<String>,
    /// How many Next Up episodes to ask for: the row's worth plus the shows this account took
    /// off, so the row stays full without them.
    pub next_up_limit: usize,
    pub recent: RecentChoices,
}

/// Ask one server for the rows that change with watching: Continue Watching and Next Up.
pub async fn load_watching(
    jf: &JellyfinService,
    target: &MemberTarget,
) -> (
    anyhow::Result<Vec<MediaItem>>,
    anyhow::Result<Vec<MediaItem>>,
) {
    let s = &target.session;
    let (url, uid, token) = (&s.server_url, &s.user_id, &s.token);
    let (watching, next_up) = tokio::join!(
        jf.fetch_continue_watching(url, uid, token),
        jf.fetch_next_up(url, uid, token, target.next_up_limit, None),
    );
    let tagged = |list: anyhow::Result<Vec<MediaItem>>| {
        list.map(|mut items| {
            federation::tag_items(&mut items, &target.tag);
            items
        })
    };
    (tagged(watching), tagged(next_up))
}

/// Load one server's Home rows and catalogs, failing over between its LAN and remote
/// addresses first.
pub async fn load_member_snapshot(
    jf: Arc<JellyfinService>,
    target: MemberTarget,
) -> MemberSnapshot {
    load_member_telling(jf, target, |_| {}).await
}

/// Combine one list per server: as it came for one server, else merged per `merge`.
pub fn combine<T>(mut lists: Vec<Vec<T>>, merge: impl FnOnce(Vec<Vec<T>>) -> Vec<T>) -> Vec<T> {
    match lists.len() {
        0 => Vec::new(),
        1 => lists.pop().unwrap_or_default(),
        _ => merge(lists),
    }
}

/// Jellyfin keeps positions in ticks of 100 ns.
pub const TICKS_PER_SECOND: i64 = 10_000_000;

/// A resume point to set on one copy, with the account to set it as (none when that server
/// isn't connected).
#[derive(Debug, Clone)]
pub struct PositionWrite {
    pub server_id: String,
    pub item_id: String,
    pub ticks: i64,
    pub session: Option<JellyfinSession>,
}

/// Set each resume point, every server at once. A server that isn't connected fails. The outcomes
/// hold what to tell the viewer; `sink` is told the errors themselves.
pub async fn send_positions(
    jf: Arc<JellyfinService>,
    writes: Vec<PositionWrite>,
    sink: Option<&MemberErrorSink>,
) -> Vec<(PositionWrite, Result<(), String>)> {
    join_all(writes.into_iter().map(|w| {
        let jf = jf.clone();
        async move {
            let outcome = match &w.session {
                Some(s) => jf
                    .set_resume_position(&s.server_url, &s.user_id, &w.item_id, w.ticks, &s.token)
                    .await
                    .map_err(|e| {
                        if let Some(sink) = sink {
                            sink.report(&w.server_id, &e);
                        }
                        user_facing_error(&e)
                    }),
                None => Err(tr("the server isn't connected").to_string()),
            };
            (w, outcome)
        }
    }))
    .await
}

#[cfg(test)]
pub(super) mod tests {
    //! Two mock Jellyfin servers with their own tokens and an overlapping title, plus one that
    //! is offline: loading, merging and per-item routing end to end.
    use super::*;
    use std::sync::Mutex;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    struct MockServer {
        url: String,
        /// Request lines that arrived with another server's token (or none).
        foreign_tokens: Arc<Mutex<Vec<String>>>,
        seen: Arc<Mutex<Vec<String>>>,
        task: tokio::task::JoinHandle<()>,
    }

    fn movie_json(id: &str, title: &str, tmdb: &str, height: i32) -> serde_json::Value {
        serde_json::json!({
            "Id": id, "Name": title, "Type": "Movie", "ProductionYear": 2016,
            "ProviderIds": { "Tmdb": tmdb },
            "MediaSources": [{
                "Id": format!("src-{id}"), "Name": format!("{title} - {height}p"), "Container": "mkv",
                "MediaStreams": [{ "Type": "Video", "Index": 0, "Height": height, "Width": height * 16 / 9 }]
            }]
        })
    }

    /// A server answering the calls a load and a details page make. `movies` are its library.
    async fn mock_server(
        key: &'static str,
        admin: bool,
        movies: Vec<serde_json::Value>,
    ) -> MockServer {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let foreign_tokens = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (ft, sn) = (foreign_tokens.clone(), seen.clone());
        let series_requests = Arc::new(tokio::sync::Barrier::new(2));
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let (ft, sn, movies) = (ft.clone(), sn.clone(), movies.clone());
                let series_requests = series_requests.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 16 * 1024];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let line = req.lines().next().unwrap_or("").to_string();
                    let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
                    sn.lock().unwrap().push(path.clone());
                    let public = path.starts_with("/System/Info/Public");
                    if (public && req.contains("Token=\"tok-"))
                        || (!public && !req.contains(&format!("Token=\"tok-{key}\"")))
                    {
                        ft.lock().unwrap().push(line.clone());
                    }
                    let uid = format!("/Users/u-{key}");
                    // The parallel-series fixture won't answer either request until
                    // both arrive, so the test doesn't rely on wall-clock timings.
                    if path.starts_with(&format!("{uid}/Items/parallel-series?"))
                        || path.starts_with("/Shows/parallel-series/Seasons?")
                    {
                        series_requests.wait().await;
                    }
                    let body = if public {
                        serde_json::json!({ "ServerName": format!("Server {key}"), "Version": "10.10.3", "Id": format!("jf-{key}") })
                    } else if path.starts_with("/Users/Me") {
                        serde_json::json!({ "Id": format!("u-{key}"), "Name": "viewer", "Policy": { "IsAdministrator": admin } })
                    } else if path.starts_with(&format!("{uid}/Views")) {
                        serde_json::json!({ "Items": [{ "Id": format!("view-movies-{key}"), "Name": "Movies", "CollectionType": "movies" }] })
                    } else if path.starts_with("/Shows/parallel-series/Seasons?") {
                        serde_json::json!({ "Items": [{ "Id": "season-1", "IndexNumber": 1 }] })
                    } else if let Some(rest) = path.strip_prefix(&format!("{uid}/Items/")) {
                        let id = rest.split('?').next().unwrap_or("");
                        match movies.iter().find(|m| m["Id"] == id) {
                            Some(m) => m.clone(),
                            None => serde_json::Value::Null,
                        }
                    } else if path.starts_with(&format!("{uid}/Items?"))
                        && path.contains("IncludeItemTypes=Movie&")
                        && path.contains("SortBy=SortName")
                    {
                        serde_json::json!({ "Items": movies })
                    } else {
                        serde_json::json!({ "Items": [] })
                    };
                    let (status, body) = if key == "b" && path.contains("/FavoriteItems/") {
                        ("403 Forbidden", String::new())
                    } else if body.is_null() {
                        ("404 Not Found", String::new())
                    } else {
                        ("200 OK", body.to_string())
                    };
                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });
        MockServer {
            url,
            foreign_tokens,
            seen,
            task,
        }
    }

    pub fn member(key: &str, url: &str) -> (OriginTag, JellyfinSession) {
        (
            OriginTag {
                user_id: format!("u-{key}"),
                server_id: format!("srv-{key}"),
                server_name: format!("Server {key}"),
            },
            JellyfinSession {
                server_url: url.to_string(),
                user_id: format!("u-{key}"),
                username: "viewer".into(),
                token: format!("tok-{key}"),
                server_name: Some(format!("Server {key}")),
                server_id: Some(format!("jf-{key}")),
                primary_image_tag: None,
                local_url: Some(url.to_string()),
                remote_url: None,
            },
        )
    }

    pub fn target((tag, session): &(OriginTag, JellyfinSession)) -> MemberTarget {
        MemberTarget {
            tag: tag.clone(),
            session: session.clone(),
            local_url: session.local_url.clone(),
            remote_url: None,
            next_up_limit: RESUME_LIMIT,
            recent: RecentChoices::default(),
        }
    }

    #[test]
    fn missing_link_never_falls_back_by_username_or_server_history() {
        let (_, profile) = member("a", "https://one.example.test");
        let mut second = profile.clone();
        second.user_id = "second".into();
        let server = JellyfinServer {
            id: "srv-a".into(),
            name: "Server A".into(),
            url: profile.server_url.clone(),
            local_url: None,
            remote_url: Some(profile.server_url.clone()),
            last_connected: None,
            last_user_id: Some(profile.user_id.clone()),
            last_username: Some(profile.username.clone()),
            ping_ms: None,
            version: None,
        };
        let mut accounts = vec![profile, second];
        assert_eq!(
            linked_profile(&accounts, &server, "second")
                .unwrap()
                .user_id,
            "second"
        );
        accounts[1].token.clear();
        assert!(linked_profile(&accounts, &server, "second").is_none());
        accounts.pop();
        assert!(linked_profile(&accounts, &server, "second").is_none());
    }

    #[tokio::test]
    async fn a_person_page_asks_their_own_server_by_id_and_the_others_by_name() {
        use serde_json::{Value, json};
        let film = |id: &str, title: &str, year: i32, tmdb: &str| {
            json!({ "Id": id, "Name": title, "Type": "Movie", "ProductionYear": year,
                "ProviderIds": { "Tmdb": tmdb } })
        };
        let home = {
            let films = json!([film("a-heat", "Heat", 1995, "949")]);
            serve(move |path| {
                if path.starts_with("/Users/u-a/Items/ana?") {
                    let bio = json!({ "Id": "ana", "Name": "Ana Actor", "Type": "Person", "Overview": "Born." });
                    return ("200 OK", bio);
                }
                assert!(path.contains("PersonIds=ana"), "{path}");
                ("200 OK", json!({ "Items": films }))
            })
            .await
        };
        let away = {
            let films = json!([
                film("b-heat", "Heat", 1995, "949"),
                film("b-dune", "Dune", 2021, "438631")
            ]);
            serve(move |path| {
                assert!(
                    path.contains("Person=Ana+Actor") && !path.contains("PersonIds"),
                    "{path}"
                );
                ("200 OK", json!({ "Items": films }))
            })
            .await
        };
        let broken = serve(|_| ("401 Unauthorized", Value::Null)).await;

        let told = Arc::new(Mutex::new(Vec::new()));
        let sink = {
            let told = told.clone();
            MemberErrorSink::new(move |server, _| told.lock().unwrap().push(server.to_string()))
        };
        let members = vec![member("a", &home), member("b", &away), member("c", &broken)];
        let pool = PoolView::new(members.clone(), false).with_error_sink(sink.clone());
        let mut person = normalize_jellyfin_item(
            &json!({ "Id": "ana", "Name": "Ana Actor", "Type": "Person" }),
            &home,
        );
        federation::tag_item(&mut person, &pool.members()[0].0);
        let jf = JellyfinService::new();
        let (bio, titles) = pool.fetch_person_page(&jf, &person).await.unwrap();
        assert_eq!(bio.unwrap().overview, "Born.");
        let titles: Vec<_> = titles
            .iter()
            .map(|m| (m.title.as_str(), m.server_count()))
            .collect();
        assert_eq!(titles, [("Dune", 1), ("Heat", 2)]);
        // The server that turned the sign-in down is left out, and the app hears about it.
        assert_eq!(*told.lock().unwrap(), ["srv-c"]);

        // With only failing servers there is no page to show.
        let pool = PoolView::new(members[2..].to_vec(), true).with_error_sink(sink);
        assert!(pool.fetch_person_page(&jf, &person).await.is_err());
        assert!(
            PoolView::default()
                .fetch_person_page(&jf, &person)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn favorite_write_reports_each_servers_outcome() {
        let (mut pool, item) = collision_fixture();
        let a = mock_server("a", true, vec![]).await;
        let b = mock_server("b", false, vec![]).await;
        pool.members[0].1.server_url = a.url.clone();
        pool.members[1].1.server_url = b.url.clone();
        let targets = pool.write_targets(&item, "srv-a", "shared", true, false);
        let results = send_changes(
            Arc::new(JellyfinService::new()),
            targets,
            UserChange::Favorite(true),
            None,
        )
        .await;
        assert_eq!(
            results,
            vec![
                ("srv-a".into(), "shared".into(), true),
                ("srv-b".into(), "shared".into(), false)
            ]
        );
        assert!(
            a.foreign_tokens.lock().unwrap().is_empty()
                && b.foreign_tokens.lock().unwrap().is_empty()
        );
        a.task.abort();
        b.task.abort();
    }

    #[tokio::test]
    async fn failover_skips_wrong_instance_and_never_sends_it_credentials() {
        let wrong = mock_server("wrong", true, vec![]).await;
        let right = mock_server("right", false, vec![]).await;
        let jf = Arc::new(JellyfinService::new());
        let mut request = target(&member("right", &wrong.url));
        let failed = load_member_snapshot(jf.clone(), request.clone()).await;
        assert!(failed.ping.is_err());
        assert!(failed.is_admin.is_none());
        request.remote_url = Some(right.url.clone());
        let verified = load_member_snapshot(jf, request).await;
        assert!(verified.views_err.is_none());
        assert_eq!(verified.loaded_url, right.url);
        assert_eq!(verified.is_admin, Some(false));
        assert!(
            wrong
                .seen
                .lock()
                .unwrap()
                .iter()
                .all(|p| p.starts_with("/System/Info/Public"))
        );
        assert!(wrong.foreign_tokens.lock().unwrap().is_empty());
        assert!(right.foreign_tokens.lock().unwrap().is_empty());
        wrong.task.abort();
        right.task.abort();
    }

    #[tokio::test]
    async fn mismatched_profile_stops_before_any_library_call() {
        let a = mock_server("a", true, vec![]).await;
        let mut req = target(&member("a", &a.url));
        req.session.user_id = "another-user".into();
        let result = load_member_snapshot(Arc::new(JellyfinService::new()), req).await;
        assert!(result.auth_unauthorized);
        assert!(result.is_admin.is_none());
        assert!(result.views.is_empty() && result.movies.is_empty());
        assert_eq!(a.seen.lock().unwrap().len(), 2);
        a.task.abort();
    }

    #[tokio::test]
    async fn known_series_fetches_seasons_alongside_details_for_the_right_profile() {
        let series = serde_json::json!({
            "Id": "parallel-series", "Name": "Show", "Type": "Series"
        });
        let server = mock_server("a", false, vec![series.clone()]).await;
        let a = member("a", &server.url);
        let mut card = crate::normalizer::normalize_jellyfin_item(&series, &server.url);
        federation::tag_item(&mut card, &a.0);
        let pool = PoolView {
            members: vec![a],
            primary_offline: false,
            error_sink: None,
        };
        let jf = JellyfinService::new();
        let (_, show) = tokio::time::timeout(
            Duration::from_secs(5),
            pool.fetch_details_bundle(&jf, &card, None),
        )
        .await
        .unwrap()
        .unwrap();
        let (seasons, selected) = (show.seasons, show.season);
        assert_eq!(seasons.len(), 1);
        assert_eq!(seasons[0].series_id, "parallel-series");
        assert_eq!(seasons[0].origin_user_id.as_deref(), Some("u-a"));
        assert_eq!(selected, Some(seasons[0].key()));
        assert!(server.foreign_tokens.lock().unwrap().is_empty());
        server.task.abort();
    }

    fn collision_fixture() -> (PoolView, MediaItem) {
        let a = member("a", "https://a.example.test");
        let b = member("b", "https://b.example.test");
        let mut copies = Vec::new();
        for ((tag, sess), height, progress) in [(&a, 2160, 3600), (&b, 1080, 0)] {
            let mut copy = crate::normalizer::normalize_jellyfin_item(
                &movie_json("shared", "Heat", "949", height),
                &sess.server_url,
            );
            federation::tag_item(&mut copy, tag);
            copy.playback_position_seconds = Some(progress);
            copy.is_played = Some(progress > 0);
            copies.push(copy);
        }
        (
            PoolView {
                primary_offline: false,
                members: vec![a, b],
                error_sink: None,
            },
            federation::merge_group(copies, MergeBase::First),
        )
    }

    #[test]
    fn colliding_ids_keep_the_selected_version_progress_and_account() {
        let (pool, mut item) = collision_fixture();
        let sources = item.media_sources.as_ref().unwrap();
        let (a, b) = (sources[0].key(), sources[1].key());
        assert_eq!(a.source_id, b.source_id);
        assert_eq!(a.item_id, b.item_id);
        assert_ne!(a, b);
        let (played, sess) = pool.playback_target(&item, Some(&b)).unwrap();
        assert_eq!(sess.user_id, "u-b");
        assert_eq!(played.playback_position_seconds, Some(0));
        assert_eq!(played.is_played, Some(false));
        assert_eq!(played.media_sources.unwrap().len(), 1);
        item.update_copy("srv-b", "shared", |s| s.progress = Some(52));
        assert_eq!(
            pool.playback_target(&item, Some(&a))
                .unwrap()
                .0
                .playback_position_seconds,
            Some(3600)
        );
        assert_eq!(
            pool.playback_target(&item, Some(&b))
                .unwrap()
                .0
                .playback_position_seconds,
            Some(52)
        );
        let writes = pool.write_targets(&item, "srv-b", "shared", false, false);
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].2.as_ref().unwrap().user_id, "u-b");
    }

    #[test]
    fn relinking_another_user_rejects_previous_profiles_sources_and_writes() {
        let (mut pool, item) = collision_fixture();
        let old = item.media_sources.as_ref().unwrap()[1].key();
        pool.members[1].1.user_id = "guest".into();
        assert!(pool.playback_target(&item, Some(&old)).is_none());
        let writes = pool.write_targets(&item, "srv-b", "shared", false, false);
        assert!(writes[0].2.is_none());
    }

    #[test]
    fn offline_primary_allows_default_fallback_but_never_redirects_explicit_actions() {
        let (mut pool, item) = collision_fixture();
        let a = item.media_sources.as_ref().unwrap()[0].key();
        pool.members.remove(0);
        pool.primary_offline = true;
        assert!(pool.get(None).is_none() && pool.get(Some("srv-a")).is_none());
        assert_eq!(pool.playback_target(&item, None).unwrap().1.user_id, "u-b");
        assert!(pool.playback_target(&item, Some(&a)).is_none());
        let writes = pool.write_targets(&item, "srv-b", "shared", true, false);
        assert_eq!(writes.len(), 2);
        assert!(writes[0].2.is_none());
        assert_eq!(writes[1].2.as_ref().unwrap().user_id, "u-b");
    }

    #[tokio::test]
    async fn two_servers_load_merge_and_route_each_request_to_its_own_server() {
        let a = mock_server(
            "a",
            true,
            vec![
                movie_json("a-arrival", "Arrival", "329865", 1080),
                movie_json("a-heat", "Heat", "949", 1080),
            ],
        )
        .await;
        let b = mock_server(
            "b",
            false,
            vec![
                movie_json("b-arrival", "Arrival", "329865", 2160),
                // Same title and year, different film: must stay separate.
                movie_json("b-heat", "Heat", "11111", 720),
            ],
        )
        .await;
        // Offline: a port that was bound and released.
        let offline_url = {
            let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
            format!("http://{}", l.local_addr().unwrap())
        };

        let jf = Arc::new(JellyfinService::new());
        let (ma, mb, mc) = (
            member("a", &a.url),
            member("b", &b.url),
            member("c", &offline_url),
        );
        let snaps =
            join_all([&ma, &mb, &mc].map(|m| load_member_snapshot(jf.clone(), target(m)))).await;
        let (sa, sb, sc) = (&snaps[0], &snaps[1], &snaps[2]);

        // Each server loaded with its own sign-in and is labelled with where it came from.
        assert!(sa.views_err.is_none() && sb.views_err.is_none());
        assert_eq!(sa.is_admin, Some(true));
        assert_eq!(sb.is_admin, Some(false));
        assert_eq!(sa.views[0].origin_server_id.as_deref(), Some("srv-a"));
        assert!(
            sb.movies
                .iter()
                .all(|m| m.origin_server_id.as_deref() == Some("srv-b"))
        );
        // The offline server fails on its own.
        assert!(sc.views_err.is_some() && sc.ping.is_err() && sc.movies.is_empty());

        // One server: lists pass through untouched.
        let single = combine(vec![sa.movies.clone()], federation::merge_catalog);
        assert_eq!(single.len(), 2);
        assert!(single.iter().all(|m| m.merged_origins.is_empty()));

        // Two servers: Arrival (same TMDb id) shows once with both files, the 4K first; the
        // two different films called Heat stay apart.
        let merged = federation::merge_catalog(vec![
            sa.movies.clone(),
            sb.movies.clone(),
            sc.movies.clone(),
        ]);
        assert_eq!(merged.len(), 3);
        let arrival = merged.iter().find(|m| m.title == "Arrival").unwrap();
        assert_eq!(arrival.server_count(), 2);
        assert!(arrival.has_id("a-arrival") && arrival.has_id("b-arrival"));
        let srcs = arrival.media_sources.as_ref().unwrap();
        assert_eq!(srcs.len(), 2);
        assert_eq!(srcs[0].origin_server_id.as_deref(), Some("srv-b"));
        assert_eq!(srcs[0].origin_item_id.as_deref(), Some("b-arrival"));
        assert_eq!(merged.iter().filter(|m| m.title == "Heat").count(), 2);

        // A details page asks every server for its own copy, by its own id.
        let pool = PoolView {
            primary_offline: false,
            members: vec![ma.clone(), mb.clone()],
            error_sink: None,
        };
        let (details, show) = pool.fetch_details_bundle(&jf, arrival, None).await.unwrap();
        assert!(show.seasons.is_empty());
        assert_eq!(details.media_sources.as_ref().map(Vec::len), Some(2));
        assert!(
            a.seen
                .lock()
                .unwrap()
                .iter()
                .any(|p| p.starts_with("/Users/u-a/Items/a-arrival"))
        );
        assert!(
            b.seen
                .lock()
                .unwrap()
                .iter()
                .any(|p| p.starts_with("/Users/u-b/Items/b-arrival"))
        );
        assert!(
            !a.seen
                .lock()
                .unwrap()
                .iter()
                .any(|p| p.contains("b-arrival"))
        );
        assert!(
            !b.seen
                .lock()
                .unwrap()
                .iter()
                .any(|p| p.contains("a-arrival"))
        );

        // With one of its servers offline the title still opens from the other.
        let pool_with_offline = PoolView {
            primary_offline: false,
            members: vec![ma.clone(), mc.clone()],
            error_sink: None,
        };
        let mut half = arrival.clone();
        half.merged_origins[1].server_id = "srv-c".into();
        let (d2, _) = pool_with_offline
            .fetch_details_bundle(&jf, &half, None)
            .await
            .unwrap();
        assert_eq!(d2.origin_server_id.as_deref(), Some("srv-a"));

        // Playing the 4K version goes to server B, with B's id, B's token and only B's files.
        let (played, sess) = pool.playback_target(arrival, Some(&srcs[0].key())).unwrap();
        assert_eq!(
            (played.id.as_str(), sess.token.as_str()),
            ("b-arrival", "tok-b")
        );
        assert!(
            played
                .media_sources
                .as_ref()
                .unwrap()
                .iter()
                .all(|s| s.origin_server_id.as_deref() == Some("srv-b"))
        );
        let stream = crate::normalizer::build_stream_url_with_options(
            &sess.server_url,
            &played.id,
            Some(&srcs[0].id),
            false,
        );
        assert!(
            stream.starts_with(&b.url) && stream.contains("b-arrival"),
            "{stream}"
        );
        let subtitle = crate::normalizer::build_subtitle_stream_url(
            &sess.server_url,
            &played.id,
            Some(&srcs[0].id),
            2,
            "srt",
        )
        .unwrap();
        assert!(subtitle.starts_with(&b.url));
        assert!(subtitle.contains("/Videos/b-arrival/src-b-arrival/Subtitles/2/"));
        let meta = crate::jellyfin::PlaybackReportMeta::new(&played.id, Some(srcs[0].id.clone()));
        jf.report_playback_stopped(&sess.server_url, &meta, 12000000, false, &sess.token)
            .await
            .unwrap();
        assert!(
            b.seen
                .lock()
                .unwrap()
                .iter()
                .any(|p| p == "/Sessions/Playing/Stopped")
        );
        assert!(
            !a.seen
                .lock()
                .unwrap()
                .iter()
                .any(|p| p == "/Sessions/Playing/Stopped")
        );
        // The 1080p version goes to server A.
        let (played_a, sess_a) = pool.playback_target(arrival, Some(&srcs[1].key())).unwrap();
        assert_eq!(
            (played_a.id.as_str(), sess_a.token.as_str()),
            ("a-arrival", "tok-a")
        );

        // Finishing it on B marks A's copy watched, on A, with A's id and token, and B is not
        // written to again.
        let mirror = pool.mirror_targets(arrival, Some("srv-b"), Some("b-arrival"), true);
        assert_eq!(mirror.len(), 1);
        for (s, id) in mirror {
            jf.mark_played(&s.server_url, &s.user_id, &id, &s.token)
                .await
                .unwrap();
        }
        assert!(
            a.seen
                .lock()
                .unwrap()
                .iter()
                .any(|p| p == "/Users/u-a/PlayedItems/a-arrival")
        );
        assert!(
            !b.seen
                .lock()
                .unwrap()
                .iter()
                .any(|p| p.contains("PlayedItems"))
        );
        // A one-server pool never mirrors a copy onto another server, but does mirror to a
        // second distinct item on the same server.
        let only_a = PoolView {
            primary_offline: false,
            members: vec![ma.clone()],
            error_sink: None,
        };
        assert!(
            only_a
                .mirror_targets(arrival, Some("srv-a"), Some("a-arrival"), false)
                .is_empty()
        );

        let same_srv_merged = federation::merge_catalog(vec![
            vec![
                movie_json("a-1080", "Dune", "438631", 1080),
                movie_json("a-4k", "Dune", "438631", 2160),
            ]
            .into_iter()
            .map(|v| {
                let mut m = crate::normalizer::normalize_jellyfin_item(&v, &a.url);
                federation::tag_item(&mut m, &ma.0);
                m
            })
            .collect(),
        ])
        .remove(0);
        let mut same_srv_merged = same_srv_merged;
        for source in same_srv_merged.media_sources.iter_mut().flatten() {
            source.id = "shared-source".to_string();
        }
        let same_srcs = same_srv_merged.media_sources.as_ref().unwrap();
        let (second_file, _) = only_a
            .playback_target(&same_srv_merged, Some(&same_srcs[1].key()))
            .unwrap();
        assert_eq!(second_file.id, "a-1080");
        let (played_4k, _) = only_a
            .playback_target(&same_srv_merged, Some(&same_srcs[0].key()))
            .unwrap();
        assert_eq!(played_4k.id, "a-4k");
        assert_eq!(played_4k.media_sources.as_ref().map(Vec::len), Some(1));
        let same_mirror = only_a.mirror_targets(&played_4k, Some("srv-a"), Some("a-4k"), false);
        assert_eq!(same_mirror.len(), 1);
        assert_eq!(same_mirror[0].1, "a-1080");

        // Routing by origin: an unknown or missing server id never borrows another's session
        // when there are several.
        assert_eq!(pool.get(Some("srv-b")).unwrap().1.token, "tok-b");
        assert_eq!(pool.get(None).unwrap().1.token, "tok-a");
        assert!(pool.get(Some("srv-zzz")).is_none());

        // No server ever saw another server's token.
        assert!(
            a.foreign_tokens.lock().unwrap().is_empty(),
            "{:?}",
            a.foreign_tokens.lock().unwrap()
        );
        assert!(
            b.foreign_tokens.lock().unwrap().is_empty(),
            "{:?}",
            b.foreign_tokens.lock().unwrap()
        );
        a.task.abort();
        b.task.abort();
    }

    /// A server that answers each request path with a status and body.
    pub async fn serve(
        answer: impl Fn(&str) -> (&'static str, serde_json::Value) + Send + Sync + 'static,
    ) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let answer = Arc::new(answer);
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let answer = answer.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    loop {
                        let text = String::from_utf8_lossy(&buf).to_ascii_lowercase();
                        if let Some((head, body)) = text.split_once("\r\n\r\n") {
                            let length = head
                                .lines()
                                .find_map(|l| l.strip_prefix("content-length:"))
                                .map_or(0, |v| v.trim().parse().unwrap());
                            if body.len() >= length {
                                break;
                            }
                        }
                        if sock.read_buf(&mut buf).await.unwrap_or(0) == 0 {
                            return;
                        }
                    }
                    let request = String::from_utf8_lossy(&buf).to_string();
                    let (status, body) = answer(request.split_whitespace().nth(1).unwrap_or(""));
                    let body = if body.is_null() {
                        String::new()
                    } else {
                        body.to_string()
                    };
                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });
        url
    }

    /// Server A holds a two-season show; server B refuses every token.
    async fn one_signed_out() -> (PoolView, MediaItem) {
        let a = serve(|path| {
            let body = if path.starts_with("/Shows/show/Seasons") {
                serde_json::json!({ "Items": [{ "Id": "season-1", "IndexNumber": 1 }] })
            } else if path.starts_with("/Shows/show/Episodes") {
                serde_json::json!({ "Items": [{ "Id": "ep-1", "Name": "Pilot", "Type": "Episode", "IndexNumber": 1, "ParentIndexNumber": 1 }] })
            } else if path.starts_with("/Users/u-a/Items/show") {
                serde_json::json!({ "Id": "show", "Name": "Show", "Type": "Series" })
            } else {
                serde_json::json!({ "Items": [] })
            };
            ("200 OK", body)
        })
        .await;
        let b = serve(|_| ("401 Unauthorized", serde_json::Value::Null)).await;
        let (a, b) = (member("a", &a), member("b", &b));
        let copies = [&a, &b].map(|(tag, session)| {
            let mut copy = crate::normalizer::normalize_jellyfin_item(
                &serde_json::json!({ "Id": "show", "Name": "Show", "Type": "Series", "ProviderIds": { "Tvdb": "1" } }),
                &session.server_url,
            );
            federation::tag_item(&mut copy, tag);
            copy
        });
        (
            PoolView::new(vec![a, b], false),
            federation::merge_group(copies.to_vec(), MergeBase::First),
        )
    }

    fn json(value: &impl serde::Serialize) -> serde_json::Value {
        serde_json::to_value(value).unwrap()
    }

    #[tokio::test]
    async fn a_signed_out_server_is_reported_wherever_the_pool_leaves_it_out() {
        let (quiet, show) = one_signed_out().await;
        let heard = Arc::new(Mutex::new(Vec::new()));
        let sink = {
            let heard = heard.clone();
            MemberErrorSink::new(move |server, err| {
                let expired = crate::jellyfin::is_unauthorized(err);
                heard.lock().unwrap().push((server.to_string(), expired));
            })
        };
        let pool = quiet.clone().with_error_sink(sink.clone());
        let jf = Arc::new(JellyfinService::new());
        let expect_b = |what: &str| {
            let heard = std::mem::take(&mut *heard.lock().unwrap());
            assert!(!heard.is_empty(), "{what} reported nothing");
            assert!(
                heard.iter().all(|h| *h == ("srv-b".to_string(), true)),
                "{what}: {heard:?}"
            );
        };
        let origins = federation::item_origins(&show);
        assert_eq!(origins.len(), 2);

        // Each answer is the same as without a sink.
        let bundle = || pool.fetch_details_bundle(&jf, &show, None);
        let parts = |(details, show): (MediaItem, ShowEpisodes)| {
            assert!(show.upcoming.is_empty());
            json(&(details, show.seasons, show.season, show.episodes))
        };
        let (details, found) = bundle().await.unwrap();
        assert_eq!((found.seasons.len(), found.episodes.len()), (1, 1));
        expect_b("details");
        let plain = quiet.fetch_details_bundle(&jf, &show, None).await.unwrap();
        assert_eq!(parts((details, found)), parts(plain));

        let seasons = pool.fetch_merged_seasons(&jf, &origins).await;
        expect_b("seasons");
        assert_eq!(
            json(&seasons),
            json(&quiet.fetch_merged_seasons(&jf, &origins).await)
        );

        let mut season_origins = federation::season_origins(&seasons[0]);
        season_origins.push(FederatedItemRef {
            item_id: "season-1".into(),
            ..origins[1].clone()
        });
        let episodes = pool
            .fetch_merged_episodes(&jf, &season_origins, &origins)
            .await
            .unwrap();
        expect_b("episodes");
        let plain = quiet
            .fetch_merged_episodes(&jf, &season_origins, &origins)
            .await
            .unwrap();
        assert_eq!(json(&episodes), json(&plain));

        let both = vec![
            ("srv-a".to_string(), "x".to_string()),
            ("srv-b".to_string(), "x".to_string()),
        ];
        let fetch = |_: &OriginTag, s: JellyfinSession, _: String| {
            let jf = jf.clone();
            async move {
                jf.fetch_continue_watching(&s.server_url, &s.user_id, &s.token)
                    .await
            }
        };
        let lists = pool.fan_out(both.clone(), fetch).await;
        expect_b("fan_out");
        assert_eq!(json(&lists), json(&quiet.fan_out(both, fetch).await));

        let targets = pool.write_targets(&show, "srv-a", "show", true, false);
        for change in [
            UserChange::Favorite(true),
            UserChange::Watched(true),
            UserChange::Watched(false),
        ] {
            let sent = send_changes(jf.clone(), targets.clone(), change, Some(&sink)).await;
            expect_b("send_changes");
            assert_eq!(
                sent,
                send_changes(jf.clone(), targets.clone(), change, None).await
            );
            assert_eq!(sent.iter().map(|r| r.2).collect::<Vec<_>>(), [true, false]);
        }

        let writes: Vec<PositionWrite> = targets
            .into_iter()
            .map(|(server_id, item_id, session)| PositionWrite {
                server_id,
                item_id,
                ticks: 0,
                session,
            })
            .collect();
        let outcomes = |r: Vec<(PositionWrite, Result<(), String>)>| {
            r.into_iter().map(|(_, o)| o).collect::<Vec<_>>()
        };
        let sent = outcomes(send_positions(jf.clone(), writes.clone(), Some(&sink)).await);
        expect_b("send_positions");
        assert_eq!(
            sent,
            outcomes(send_positions(jf.clone(), writes, None).await)
        );
        assert_eq!(sent, [Ok(()), Err("HTTP 401 Unauthorized".to_string())]);
    }

    #[tokio::test]
    async fn a_token_that_expires_during_the_episode_preview_is_reported() {
        let url = serve(|path| {
            if path.starts_with("/Users/u-a/Items/show") {
                (
                    "200 OK",
                    serde_json::json!({ "Id": "show", "Name": "Show", "Type": "Series" }),
                )
            } else {
                ("401 Unauthorized", serde_json::Value::Null)
            }
        })
        .await;
        let heard = Arc::new(Mutex::new(0));
        let sink = {
            let heard = heard.clone();
            MemberErrorSink::new(move |server, err| {
                assert_eq!(server, "srv-a");
                assert!(crate::jellyfin::is_unauthorized(err));
                *heard.lock().unwrap() += 1;
            })
        };
        let a = member("a", &url);
        // Not known to be a show yet, so the preview is all that can fail before its seasons.
        let mut card = crate::normalizer::normalize_jellyfin_item(
            &serde_json::json!({ "Id": "show", "Name": "Show" }),
            &url,
        );
        federation::tag_item(&mut card, &a.0);
        let pool = PoolView::new(vec![a], false).with_error_sink(sink);
        let (details, show) = pool
            .fetch_details_bundle(&JellyfinService::new(), &card, None)
            .await
            .unwrap();
        assert_eq!(details.title, "Show");
        assert!(show.seasons.is_empty());
        let heard = *heard.lock().unwrap();
        assert_eq!(heard, 3, "the preview, the seasons and what is to come");
    }

    /// A show on servers that answer with these episodes: `here` have files, and `coming` air in
    /// so many days.
    async fn airing(
        servers: &'static [(
            &'static str,
            &'static [(i32, i32)],
            &'static [(i32, i32, u64)],
        )],
    ) -> (PoolView, MediaItem, Arc<Mutex<Vec<String>>>) {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (mut members, mut copies) = (Vec::new(), Vec::new());
        for &(key, here, coming) in servers {
            let asked = asked.clone();
            let url = serve(move |path| {
                asked.lock().unwrap().push(format!("{key} {path}"));
                let episode = |season: i32, n: i32| {
                    serde_json::json!({ "Id": format!("{key}{season}-{n}"), "Name": "Part", "Type": "Episode",
                        "SeriesId": "show", "ParentIndexNumber": season, "IndexNumber": n })
                };
                let items: Vec<_> = if path.starts_with("/Shows/Upcoming?parentId=show&") {
                    let coming = coming.iter().map(|&(season, n, days)| {
                        let mut raw = episode(season, n);
                        raw["LocationType"] = "Virtual".into();
                        raw["PremiereDate"] = upcoming::in_days(days).into();
                        raw
                    });
                    coming.collect()
                } else if path.starts_with("/Shows/show/Seasons") {
                    assert!(path.contains("&isMissing=false"), "{path}");
                    let numbers: BTreeSet<_> = here.iter().map(|(season, _)| season).collect();
                    let season = |n| serde_json::json!({ "Id": format!("s{n}"), "Name": "Season", "IndexNumber": n });
                    numbers.into_iter().map(season).collect()
                } else if path.starts_with("/Shows/show/Episodes") {
                    assert!(path.contains("&isMissing=false"), "{path}");
                    if key == "broken" && path.contains("enableUserData=false") {
                        return ("500 Error", serde_json::Value::Null);
                    }
                    let of = |s: i32| !path.contains("seasonId=") || path.contains(&format!("seasonId=s{s}&"));
                    let here = here.iter().filter(|(season, _)| of(*season));
                    here.map(|&(season, n)| episode(season, n)).collect()
                } else {
                    let show = serde_json::json!({ "Id": "show", "Name": "Show", "Type": "Series" });
                    return ("200 OK", show);
                };
                ("200 OK", serde_json::json!({ "Items": items }))
            })
            .await;
            let (tag, session) = member(key, &url);
            let mut copy = crate::normalizer::normalize_jellyfin_item(
                &serde_json::json!({ "Id": "show", "Name": "Show", "Type": "Series" }),
                &url,
            );
            federation::tag_item(&mut copy, &tag);
            copies.push(copy);
            members.push((tag, session));
        }
        let show = federation::merge_group(copies, MergeBase::First);
        (PoolView::new(members, false), show, asked)
    }

    fn numbers(show: &ShowEpisodes) -> Vec<String> {
        show.upcoming.iter().map(UpcomingEpisode::number).collect()
    }

    #[tokio::test]
    async fn what_is_to_come_is_asked_for_apart_and_a_file_on_any_server_wins() {
        let (pool, show, asked) =
            airing(&[("a", &[(1, 1)], &[(1, 2, 3), (1, 3, 10), (2, 1, 30)])]).await;
        let jf = JellyfinService::new();
        let (_, found) = pool.fetch_details_bundle(&jf, &show, None).await.unwrap();
        assert_eq!(numbers(&found), ["S01E02", "S01E03", "S02E01"]);
        assert_eq!((found.seasons.len(), found.episodes.len()), (1, 1));
        // One server leaves out itself what it has.
        let light = |p: &String| p.contains("enableUserData=false");
        assert!(!asked.lock().unwrap().iter().any(light));

        // The other server has one early, and a season the first one waits for.
        let (pool, show, asked) = airing(&[
            ("a", &[(1, 1)], &[(1, 2, 3), (1, 3, 10), (2, 1, 30)]),
            ("b", &[(1, 1), (1, 2), (2, 1)], &[]),
        ])
        .await;
        let (_, found) = pool.fetch_details_bundle(&jf, &show, None).await.unwrap();
        assert_eq!(numbers(&found), ["S01E03"]);
        // It can't say what it has, and may have what the first one waits for.
        let (broken, both, _) =
            airing(&[("a", &[(1, 1)], &[(1, 2, 3)]), ("broken", &[(1, 1)], &[])]).await;
        let found = broken.fetch_details_bundle(&jf, &both, None).await.unwrap();
        assert!(found.1.upcoming.is_empty());
        // Asked for that server alone, a page doesn't say what is to come.
        asked.lock().unwrap().clear();
        let (_, found) = pool
            .fetch_details_telling(&jf, &show, None, false, &|_| {})
            .await
            .unwrap();
        assert!(found.upcoming.is_empty());
        let upcoming = |p: &String| p.contains("/Shows/Upcoming");
        assert!(!asked.lock().unwrap().iter().any(upcoming));
    }

    #[tokio::test]
    async fn a_page_stays_on_a_season_that_has_nothing_yet() {
        let (pool, show, _) = airing(&[("a", &[(1, 1), (3, 1)], &[(2, 1, 30), (3, 2, 5)])]).await;
        let jf = JellyfinService::new();
        let on = async |season: &str| {
            let (_, found) = pool
                .fetch_details_bundle(&jf, &show, Some(season.to_owned()))
                .await
                .unwrap();
            (found.season.unwrap(), found.episodes.len())
        };
        assert_eq!(on("unreleased::2").await, ("unreleased::2".to_owned(), 0));
        // It has begun meanwhile.
        assert_eq!(on("unreleased::3").await, ("srv-a::s3".to_owned(), 1));
        // Nothing of it is to come any more.
        assert_eq!(on("unreleased::9").await, ("srv-a::s1".to_owned(), 1));
    }

    #[tokio::test]
    async fn a_server_that_cannot_say_what_is_to_come_changes_nothing_else() {
        let url = serve(|path| {
            let body = match path {
                _ if path.starts_with("/Shows/Upcoming") => {
                    return ("500 Error", serde_json::Value::Null);
                }
                _ if path.contains("/Seasons") => {
                    serde_json::json!({ "Items": [{ "Id": "s1", "IndexNumber": 1 }] })
                }
                _ if path.contains("/Episodes") => {
                    serde_json::json!({ "Items": [{ "Id": "e1", "Type": "Episode" }] })
                }
                _ => serde_json::json!({ "Id": "show", "Name": "Show", "Type": "Series" }),
            };
            ("200 OK", body)
        })
        .await;
        let a = member("a", &url);
        let raw = serde_json::json!({ "Id": "show", "Name": "Show", "Type": "Series" });
        let mut show = crate::normalizer::normalize_jellyfin_item(&raw, &url);
        federation::tag_item(&mut show, &a.0);
        let pool = PoolView::new(vec![a], false);
        let found = pool
            .fetch_details_bundle(&JellyfinService::new(), &show, None)
            .await;
        let found = found.unwrap().1;
        assert_eq!(
            (
                found.seasons.len(),
                found.episodes.len(),
                found.upcoming.len()
            ),
            (1, 1, 0)
        );
    }
}

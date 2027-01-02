//! What the screens ask about titles: a library tab, a title's page, search, marking a title
//! watched or favourite, and which copy to play.

use std::time::{Duration, Instant};

use anyhow::Context as _;

use super::{Events, Health, ItemRef, LibraryStore, PlaybackCopy, State, StoreEvent};
use crate::federation;
use crate::i18n::{tr, trf};
use crate::library::{
    PoolView, ShowEpisodes, UserChange, ViewCategory, add_watched_copies, classify_library,
    combine, search_items, send_changes,
};
use crate::models::{FederatedItemRef, LibraryView, MediaItem, SeasonItem, SourceKey};
use crate::normalizer::normalize_jellyfin_item;
use crate::upcoming::{self, UpcomingEpisode};

/// How many details pages are kept, for going back to and as those that were loaded ahead.
const PAGES_KEPT: usize = 40;
/// How many seasons' episodes are kept.
const SEASONS_KEPT: usize = 40;
/// What was loaded less than this ago isn't loaded ahead again.
const FRESH: Duration = Duration::from_secs(5 * 60);
/// How many of a show's seasons are loaded ahead, those nearest to the one shown.
const SEASONS_AHEAD: usize = 6;

/// A title's page.
#[derive(Debug, Clone)]
pub struct DetailsPage {
    pub item: MediaItem,
    /// The version chosen to begin with: the opened copy's, on a server that answers.
    pub source: Option<SourceKey>,
    pub seasons: Vec<SeasonItem>,
    /// The key of the season `episodes` are from.
    pub season: Option<String>,
    pub episodes: Vec<MediaItem>,
    /// A show's episodes that haven't come out yet, as [`Self::shown`] needs them.
    pub upcoming: Vec<UpcomingEpisode>,
    /// What is in it, when it is a collection.
    pub titles: Vec<MediaItem>,
    /// They couldn't be listed.
    pub titles_failed: bool,
    /// Other servers have this title too, and [`LibraryStore::details`] with `merged` adds what
    /// they know.
    pub more_copies: bool,
    /// The copies that were asked for it.
    pub(super) asked: Vec<FederatedItemRef>,
    /// When all of it was loaded, unless something may have changed since.
    pub loaded: Option<Instant>,
}

/// A season's episodes, by its key.
pub(super) struct SeasonKept {
    key: String,
    /// The servers and ids of the copies they are from.
    copies: Vec<(String, String)>,
    at: Instant,
    episodes: Vec<MediaItem>,
}

/// A library tab's titles, in the server's order.
pub struct LibraryTab<'a> {
    pub view: &'a LibraryView,
    pub category: ViewCategory,
    pub items: &'a [MediaItem],
    /// Changes whenever titles are added, removed or moved.
    pub version: u64,
    /// More may still arrive.
    pub loading: bool,
}

impl LibraryStore {
    /// The library tabs that hold videos.
    pub fn views(&self) -> Vec<LibraryView> {
        self.lock()
            .lib
            .views
            .iter()
            .filter(|v| {
                !matches!(
                    classify_library(v),
                    ViewCategory::Music | ViewCategory::Playlists | ViewCategory::LiveTv
                )
            })
            .cloned()
            .collect()
    }

    /// Fetch a tab's titles when the merged catalogs don't answer for it: a kind of library that
    /// isn't part of them, or one of several libraries of the same kind.
    pub async fn load_tab(&self, view_id: &str) -> anyhow::Result<()> {
        // Home and its tabs show at launch before the servers have answered.
        let servers = self.lock().view(view_id).map(LibraryView::targets);
        let servers: Vec<_> = servers.into_iter().flatten().map(|(id, _)| id).collect();
        self.any_settled(&servers).await;
        let online = |st: &State| servers.iter().filter(|id| st.member_is_online(id)).count();
        loop {
            let (view, epoch, asked) = {
                let st = self.lock();
                let view = st
                    .view(view_id)
                    .context(tr("This library isn't available"))?;
                if !st.needs_own_request(view) || st.tabs.contains_key(view_id) {
                    return Ok(());
                }
                (view.clone(), st.epoch(), online(&st))
            };
            let kind = match classify_library(&view) {
                ViewCategory::YouTube => Some("youtube".to_owned()),
                _ => view.collection_type.clone(),
            };
            let (pool, _) = self.pool();
            let jf = self.0.jf.clone();
            let lists = pool
                .fan_out(view.targets(), move |_, session, id| {
                    let (jf, kind) = (jf.clone(), kind.clone());
                    async move {
                        let (url, uid, token) =
                            (&session.server_url, &session.user_id, &session.token);
                        jf.fetch_library_media(url, uid, token, Some(&id), kind.as_deref(), None)
                            .await
                    }
                })
                .await;
            let items = combine(lists, |lists| {
                let mut merged = federation::merge_catalog(lists);
                federation::sort_by_title(&mut merged);
                merged
            });
            let kept = self.update_at(epoch, |st, _| {
                let whole = online(st) <= asked;
                if whole {
                    st.tabs.insert(view.id, items);
                    st.revision += 1;
                }
                whole
            });
            // When another of its servers answered meanwhile, its titles are missing.
            if kept != Some(false) {
                return Ok(());
            }
        }
    }

    /// Read a tab. `read` runs under the lock: copy out what's needed and return.
    pub fn with_tab<R>(&self, view_id: &str, read: impl FnOnce(LibraryTab) -> R) -> Option<R> {
        let st = self.lock();
        let view = st.view(view_id)?;
        let category = classify_library(view);
        let own = st.tabs.get(view_id);
        let items: &[MediaItem] = match (own, category) {
            (Some(own), _) => own,
            (None, ViewCategory::Movies) => &st.lib.movies,
            (None, ViewCategory::TvShows) => &st.lib.shows,
            (None, ViewCategory::YouTube) if !st.needs_own_request(view) => &st.lib.youtube,
            (None, _) => &[],
        };
        let loading = match own {
            Some(_) => false,
            None => st.needs_own_request(view) || st.members.iter().any(|m| m.catalogs_pending),
        };
        Some(read(LibraryTab {
            view,
            category,
            items,
            version: st.revision,
            loading,
        }))
    }

    /// Titles whose name or genre contains `query`, and whether more may turn up because a
    /// library is still loading.
    pub fn search(&self, query: &str, limit: usize) -> (Vec<MediaItem>, bool) {
        let st = self.lock();
        let sources = st
            .lib
            .movies
            .iter()
            .chain(&st.lib.shows)
            .chain(&st.lib.youtube)
            .chain(st.tabs.values().flatten());
        let found = search_items(sources, query, limit);
        (found, st.members.iter().any(|m| m.catalogs_pending))
    }

    /// The page as far as it is known without asking a server.
    pub fn known_details(&self, item: &ItemRef) -> Option<DetailsPage> {
        let known = self.remembered_details(item);
        let season = known.as_ref().and_then(|p| p.season.as_deref());
        if let Some(page) = self.page_without_servers(item, season) {
            return Some(page);
        }
        known.map(|page| self.with_download_first(page))
    }

    fn remembered_details(&self, item: &ItemRef) -> Option<DetailsPage> {
        let st = self.lock();
        if let Some(page) = st.page(item) {
            let mut page = page.clone();
            page.more_copies |= st.has_more_copies(&page);
            return Some(page);
        }
        let card = st.full_card(st.find(item)?);
        Some(DetailsPage {
            source: st.first_source(card, item),
            more_copies: federation::item_origins(card).len() > 1,
            asked: Vec::new(),
            item: card.clone(),
            seasons: Vec::new(),
            season: None,
            episodes: Vec::new(),
            upcoming: Vec::new(),
            titles: Vec::new(),
            titles_failed: false,
            loaded: None,
        })
    }

    /// Load a title's page, with the episodes of `season` (a season's key) for a show. Without
    /// `merged` only the copy that was opened is asked, so a slow server doesn't hold the page
    /// up; ask again with it when the page says there are more copies. What a show has so far is
    /// told of with [`StoreEvent::PageArrived`]. Of a downloaded title there is always a page.
    pub async fn details(
        &self,
        item: &ItemRef,
        season: Option<String>,
        merged: bool,
    ) -> anyhow::Result<DetailsPage> {
        let generation = self.generation();
        // A slow server with another copy doesn't hold the page up.
        self.settled(&item.server_id).await;
        if !self.is_online(&item.server_id) {
            self.copies_settled(item).await;
        }
        if let Some(page) = self.page_without_servers(item, season.as_deref()) {
            return Ok(page);
        }
        match self.ask_for_details(item, season.clone(), merged).await {
            Ok(page) => Ok(self.with_download_first(page)),
            Err(err) if generation == self.generation() => {
                let page = self.page_from_disk(item, season.as_deref());
                page.ok_or(err)
            }
            Err(err) => Err(err),
        }
    }

    async fn ask_for_details(
        &self,
        item: &ItemRef,
        season: Option<String>,
        merged: bool,
    ) -> anyhow::Result<DetailsPage> {
        let generation = self.generation();
        let known = {
            let st = self.lock();
            st.find(item).map(|m| st.full_card(m).clone())
        };
        let card = match known {
            Some(card) => card,
            None => {
                self.settled(&item.server_id).await;
                self.stub(item)
            }
        };
        let copies = federation::item_origins(&card);
        // A page restored at launch comes before the servers have answered.
        self.settled(&item.server_id).await;
        if merged || !self.is_online(&item.server_id) {
            for copy in &copies {
                self.settled(&copy.server_id).await;
            }
        }
        let (pool, _) = self.pool();
        let mut asked = card.clone();
        if !merged && copies.len() > 1 {
            let opened =
                |o: &&FederatedItemRef| o.server_id == item.server_id && o.item_id == item.item_id;
            let copy = copies
                .iter()
                .find(opened)
                .into_iter()
                .chain(&copies)
                .find(|o| pool.get(Some(&o.server_id)).is_some())
                .context(tr("The servers this title is on aren't connected"))?;
            asked.id = copy.item_id.clone();
            asked.origin_server_id = Some(copy.server_id.clone());
            asked.origin_server_name = Some(copy.server_name.clone());
            asked.origin_user_id = copy.user_id.clone();
            asked.merged_origins.clear();
        }
        let online = |o: &FederatedItemRef| pool.get(Some(&o.server_id)).is_some();
        let asked_copies: Vec<_> = federation::item_origins(&asked)
            .into_iter()
            .filter(online)
            .collect();
        let early = |show: &ShowEpisodes| {
            self.update_for(generation, |st, events| {
                st.page_arrived(item, &card, show, events)
            });
        };
        let more_copies = !merged && copies.len() > 1;
        // Another copy may have what this one still waits for.
        let (details, show) = pool
            .fetch_details_telling(&self.0.jf, &asked, season, !more_copies, &early)
            .await?;
        let titles = if details.is_collection() {
            pool.fetch_collection_titles(&self.0.jf, &details).await
        } else {
            Ok(Vec::new())
        };
        self.update_for(generation, |st, _| {
            let titles = titles.ok().or_else(|| {
                let listed = st.page(item).map(|p| p.titles.clone());
                listed.filter(|titles| !titles.is_empty())
            });
            let mut seasons = show.seasons.iter();
            if let Some(season) = seasons.find(|s| Some(s.key()) == show.season) {
                st.remember_season(season, &show.episodes);
            }
            let upcoming = match st.page(item) {
                Some(known) if more_copies => known.still_to_come(&show.seasons),
                _ => show.upcoming,
            };
            let page = DetailsPage {
                source: st.first_source(&details, item),
                more_copies,
                asked: asked_copies,
                item: details,
                seasons: show.seasons,
                season: show.season,
                episodes: show.episodes,
                upcoming,
                titles_failed: titles.is_none(),
                titles: titles.unwrap_or_default(),
                loaded: Some(Instant::now()),
            };
            st.remember_page(page.clone());
            page
        })
        .context(super::another_profile())
    }

    /// Switch a show's page to another season.
    pub async fn select_season(&self, item: &ItemRef, season: &str) -> anyhow::Result<DetailsPage> {
        let generation = self.generation();
        if let Some(page) = self.page_without_servers(item, Some(season)) {
            return Ok(page);
        }
        let asked = self.ask_for_season(item, season).await;
        asked.or_else(|err| {
            let page = self.page_from_disk(item, Some(season));
            // Another season isn't what was asked for.
            let page = page.filter(|p| p.season.as_deref() == Some(season));
            page.filter(|_| generation == self.generation()).ok_or(err)
        })
    }

    async fn ask_for_season(&self, item: &ItemRef, season: &str) -> anyhow::Result<DetailsPage> {
        let generation = self.generation();
        let mut page = self
            .lock()
            .page(item)
            .cloned()
            .context(tr("Open the show again"))?;
        let chosen = page.seasons.iter().find(|s| s.key() == season).cloned();
        let kept = chosen.as_ref().and_then(|chosen| {
            let st = self.lock();
            st.fresh_season(chosen).map(<[_]>::to_vec)
        });
        let known = kept.is_some();
        page.episodes = match (kept, &chosen) {
            (Some(episodes), _) => episodes,
            (None, Some(chosen)) => self.fetch_season(&page.item, chosen).await?,
            // No server has anything of an unreleased one.
            _ if upcoming::unreleased_season(season).is_some() => Vec::new(),
            _ => anyhow::bail!(tr("This season isn't listed any more")),
        };
        upcoming::drop_loaded(&mut page.upcoming, &page.episodes);
        page.season = Some(season.to_owned());
        self.update_for(generation, |st, _| {
            if let Some(chosen) = chosen.as_ref().filter(|_| !known) {
                st.remember_season(chosen, &page.episodes);
            }
            st.remember_page(page.clone());
        })
        .context(super::another_profile())?;
        Ok(page)
    }

    async fn fetch_season(
        &self,
        show: &MediaItem,
        season: &SeasonItem,
    ) -> anyhow::Result<Vec<MediaItem>> {
        let (pool, _) = self.pool();
        let show = federation::item_origins(show);
        pool.fetch_merged_episodes(&self.0.jf, &federation::season_origins(season), &show)
            .await
    }

    /// Load the pages of `items` that may be opened next, so that they are there at once. It goes
    /// on until the future is dropped.
    pub async fn load_ahead(&self, items: &[ItemRef]) {
        for item in items {
            let Ok(_turn) = self.0.ahead.acquire().await else {
                return;
            };
            let known = {
                let st = self.lock();
                !st.member_is_online(&item.server_id) || st.page(item).is_some_and(|p| p.is_fresh())
            };
            if !known && let Err(err) = self.details(item, None, false).await {
                log::debug!("A page wasn't loaded ahead: {err:#}");
            }
        }
    }

    /// Load the episodes of the seasons next to the one a show's page is on.
    pub async fn load_seasons_ahead(&self, item: &ItemRef) {
        let generation = self.generation();
        let Some(page) = self.lock().page(item).cloned() else {
            return;
        };
        let shown = page
            .seasons
            .iter()
            .position(|s| Some(s.key()) == page.season)
            .unwrap_or(0);
        let mut seasons: Vec<_> = page.seasons.iter().enumerate().collect();
        // The next one goes before the one before.
        seasons.sort_by_key(|(i, _)| (i.abs_diff(shown), *i < shown));
        for (_, season) in seasons.into_iter().skip(1).take(SEASONS_AHEAD) {
            if self.lock().fresh_season(season).is_some() {
                continue;
            }
            let Ok(_turn) = self.0.ahead.acquire().await else {
                return;
            };
            match self.fetch_season(&page.item, season).await {
                Ok(episodes) => {
                    self.update_for(generation, |st, _| st.remember_season(season, &episodes));
                }
                Err(err) => log::debug!("A season wasn't loaded ahead: {err:#}"),
            }
        }
    }

    pub(super) fn is_online(&self, server_id: &str) -> bool {
        self.lock().member_is_online(server_id)
    }

    /// A title nothing is known about but its ids, as after the app was restarted on its page.
    pub(super) fn stub(&self, item: &ItemRef) -> MediaItem {
        let st = self.lock();
        let member = st.member(&item.server_id);
        let url = member.map_or("", |m| m.session.server_url.as_str());
        let mut stub = normalize_jellyfin_item(&serde_json::json!({ "Id": item.item_id }), url);
        stub.media_type = None;
        stub.series_id = item.series_id.clone();
        stub.season_id = item.season_id.clone();
        stub.origin_server_id = Some(item.server_id.clone());
        stub.origin_user_id = Some(item.user_id.clone()).filter(|id| !id.is_empty());
        stub.origin_server_name = member.map(|m| m.tag.server_name.clone());
        stub
    }

    pub async fn set_watched(&self, item: &ItemRef, watched: bool) {
        self.change(item, UserChange::Watched(watched)).await;
    }

    pub async fn set_favorite(&self, item: &ItemRef, favorite: bool) {
        self.change(item, UserChange::Favorite(favorite)).await;
    }

    /// Make a change to a copy, to its siblings on the same server, and to other servers' copies
    /// when this profile keeps them in step.
    async fn change(&self, item: &ItemRef, change: UserChange) {
        if !self.copies_settled(item).await {
            return;
        }
        let (pool, generation) = self.pool();
        let (card, listed, targets, target) = {
            let st = self.lock();
            let cross_server = st.members.len() > 1
                && match change {
                    UserChange::Favorite(_) => st.links.sync_favorites,
                    UserChange::Watched(_) => st.links.sync_watched,
                    UserChange::Progress(_) => false,
                };
            let card = st
                .find(item)
                .map(|m| st.full_card(m).clone())
                .or_else(|| st.season_card(item));
            // The mark goes to the copy that makes the title show as it does, or nothing would
            // change on it. A title can be marked as watched on another copy, but not unmarked.
            let shown = card.as_ref().and_then(|card| card.shown_copy());
            let shown = shown.filter(|copy| match change {
                UserChange::Watched(true) => pool.get(Some(&copy.server_id)).is_some(),
                UserChange::Watched(false) => true,
                _ => false,
            });
            let target = shown.map_or_else(
                || item.clone(),
                |copy| ItemRef {
                    server_id: copy.server_id.clone(),
                    user_id: copy.user_id.clone().unwrap_or_default(),
                    item_id: copy.item_id.clone(),
                    series_id: copy.series_id.clone(),
                    season_id: copy.season_id.clone(),
                },
            );
            let (server, id) = (&target.server_id, &target.item_id);
            let targets = card
                .as_ref()
                .map(|card| pool.write_targets(card, server, id, cross_server, false));
            let listed = st.page(item).map(|p| p.titles.clone()).unwrap_or_default();
            (card, listed, targets, target)
        };
        let targets = targets.unwrap_or_else(|| {
            let session = pool.get(Some(&item.server_id)).map(|(_, s)| s.clone());
            vec![(item.server_id.clone(), item.item_id.clone(), session)]
        });
        if pool.get(Some(&target.server_id)).is_none() {
            if let UserChange::Watched(watched) = change
                && self.mark_download(&target, watched)
            {
                return;
            }
            self.update(|_, events| {
                events.push(StoreEvent::error(tr("This version's server is offline")));
            });
            return;
        }
        let sink = self.sink(generation);
        let along = async {
            match &card {
                Some(card) => pool.marked_along(&self.0.jf, card, change, listed).await,
                None => Vec::new(),
            }
        };
        let (results, along) = tokio::join!(
            send_changes(self.0.jf.clone(), targets, change, Some(&sink)),
            along
        );
        let along = |server: &str| {
            let along = along.iter().filter(move |a| a.server_id == server);
            along.cloned().collect::<Vec<_>>()
        };
        if let UserChange::Watched(_) = change {
            // Where it was left doesn't count any more, even if the server hasn't heard of it.
            for (server, id, _) in results.iter().filter(|(_, _, ok)| *ok) {
                if let Some((_, session)) = pool.get(Some(server)) {
                    // Of a title that nobody confirmed, the server may still have to hear.
                    let along = along(server);
                    let sure = along.iter().filter(|a| a.confirmed);
                    for id in sure.flat_map(|a| &a.ids).chain([id]) {
                        self.0.progress.forget(server, &session.user_id, id);
                    }
                }
            }
        }
        self.update_for(generation, |st, events| {
            let total = results.len();
            let mut saved = 0;
            for (server, id, ok) in results {
                if ok {
                    st.apply(&server, &id, change, events);
                    for id in along(&server).iter().flat_map(|a| &a.ids) {
                        st.apply(&server, id, change, events);
                    }
                    saved += 1;
                }
            }
            events.push(if saved < total {
                StoreEvent::error(trf(
                    "Updated {} of {} copies. Check server connections and sign-ins.",
                    &[&saved, &total],
                ))
            } else {
                StoreEvent::info(match change {
                    UserChange::Watched(true) => tr("Marked as watched"),
                    UserChange::Watched(false) => tr("Marked as unwatched"),
                    UserChange::Favorite(true) => tr("Added to favorites"),
                    UserChange::Favorite(false) => tr("Removed from favorites"),
                    UserChange::Progress(_) => return,
                })
            });
        });
    }
}

/// The copy to play among the servers in `pool`: the version picked, else the first.
pub(super) fn copy_among(
    pool: &PoolView,
    card: &MediaItem,
    source: Option<&SourceKey>,
) -> anyhow::Result<PlaybackCopy> {
    let (item, session) = pool
        .playback_target(card, source)
        .context(tr("The server this version is on isn't connected"))?;
    let source = item
        .media_sources
        .iter()
        .flatten()
        .find(|s| source.is_none_or(|key| s.matches(key)))
        .map(|s| s.key());
    Ok(PlaybackCopy {
        item,
        session,
        source,
    })
}

/// The version to choose first: one of the copy to go on with, else of the one that was opened,
/// else the first on a server that is `reachable`.
pub(super) fn source_to_offer(
    item: &MediaItem,
    opened: &ItemRef,
    reachable: impl Fn(Option<&str>) -> bool,
) -> Option<SourceKey> {
    let usable = || {
        let all = item.media_sources.iter().flatten();
        all.filter(|s| reachable(s.origin_server_id.as_deref()))
    };
    let begun = item.copy_in_progress();
    begun
        .and_then(|copy| usable().find(|s| s.is_of(copy)))
        .or_else(|| {
            usable().find(|s| {
                s.origin_server_id.as_deref() == Some(opened.server_id.as_str())
                    && s.origin_item_id.as_deref() == Some(opened.item_id.as_str())
            })
        })
        .or_else(|| usable().next())
        .map(|s| s.key())
}

fn copies_of(season: &SeasonItem) -> Vec<(String, String)> {
    let copies = federation::season_origins(season).into_iter();
    copies.map(|o| (o.server_id, o.item_id)).collect()
}

impl DetailsPage {
    fn is_fresh(&self) -> bool {
        self.loaded.is_some_and(|at| at.elapsed() < FRESH)
    }

    fn was_asked(&self, server_id: &str, item_id: &str) -> bool {
        let mut asked = self.asked.iter();
        asked.any(|o| o.server_id == server_id && o.item_id == item_id)
    }

    /// What is known to come, for while the page lists only `seasons`. Of a season that was on it
    /// and isn't among them nothing is said, or it would look as if it hadn't begun.
    fn still_to_come(&self, seasons: &[SeasonItem]) -> Vec<UpcomingEpisode> {
        let lists = |seasons: &[SeasonItem], n| seasons.iter().any(|s| s.season_number == n);
        let upcoming = self.upcoming.iter();
        upcoming
            .filter(|e| lists(seasons, e.season) || !lists(&self.seasons, e.season))
            .cloned()
            .collect()
    }

    /// What to show of its seasons and of the episodes that haven't come out yet.
    pub fn shown(&self) -> upcoming::Shown {
        let season = self.season.as_deref();
        upcoming::shown(&self.upcoming, &self.seasons, season, &self.episodes)
    }
}

impl State {
    fn member_is_online(&self, server_id: &str) -> bool {
        self.member(server_id)
            .is_some_and(|m| m.health == Health::Online)
    }

    /// The seasons of a show whose page is still being loaded, and maybe the episodes.
    fn page_arrived(
        &mut self,
        opened: &ItemRef,
        card: &MediaItem,
        show: &ShowEpisodes,
        events: &mut Events,
    ) {
        let ShowEpisodes {
            seasons,
            season,
            episodes,
            upcoming: _,
        } = show.clone();
        let known = self.page(opened).cloned();
        // Episodes shown already stay until the new ones are there.
        let shown = known
            .as_ref()
            .filter(|p| episodes.is_empty() && p.season == season)
            .map(|p| p.episodes.clone());
        // What is still to come is known last.
        let upcoming = known.as_ref().map(|p| p.still_to_come(&seasons));
        self.remember_page(DetailsPage {
            source: known
                .as_ref()
                .and_then(|p| p.source.clone())
                .or_else(|| self.first_source(card, opened)),
            more_copies: federation::item_origins(card).len() > 1,
            asked: known.as_ref().map(|p| p.asked.clone()).unwrap_or_default(),
            item: known.map_or_else(|| card.clone(), |p| p.item),
            seasons,
            season,
            episodes: shown.unwrap_or(episodes),
            upcoming: upcoming.unwrap_or_default(),
            titles: Vec::new(),
            titles_failed: false,
            loaded: None,
        });
        events.push(StoreEvent::PageArrived {
            server_id: opened.server_id.clone(),
            item_id: opened.item_id.clone(),
        });
    }

    /// The episodes of `season` as they were just loaded, unless it has another copy since.
    pub(super) fn fresh_season(&self, season: &SeasonItem) -> Option<&[MediaItem]> {
        let (key, copies) = (season.key(), copies_of(season));
        let kept = self.seasons.iter().find(|s| s.key == key)?;
        (kept.copies == copies && kept.at.elapsed() < FRESH).then_some(&kept.episodes)
    }

    pub(super) fn remember_season(&mut self, season: &SeasonItem, episodes: &[MediaItem]) {
        if episodes.is_empty() {
            return;
        }
        let key = season.key();
        self.seasons.retain(|s| s.key != key);
        if self.seasons.len() >= SEASONS_KEPT {
            self.seasons.remove(0);
        }
        self.seasons.push(SeasonKept {
            key,
            copies: copies_of(season),
            at: Instant::now(),
            episodes: episodes.to_vec(),
        });
    }

    fn view(&self, id: &str) -> Option<&LibraryView> {
        self.lib.views.iter().find(|v| v.id == id)
    }

    fn needs_own_request(&self, view: &LibraryView) -> bool {
        let category = classify_library(view);
        let alike = |v: &&LibraryView| classify_library(v) == category;
        let several = self.lib.views.iter().filter(alike).count() > 1;
        let catalog = match category {
            ViewCategory::Movies => &self.lib.movies,
            ViewCategory::TvShows => &self.lib.shows,
            // Home brings the first one's videos.
            ViewCategory::YouTube => return several,
            _ => return true,
        };
        several || (catalog.is_empty() && !self.members.iter().any(|m| m.catalogs_pending))
    }

    /// The catalogs' or a tab's card for `item`, when it lists more copies: rows such as Continue
    /// Watching hold only the copies that belong there.
    pub(super) fn full_card<'a>(&'a self, item: &'a MediaItem) -> &'a MediaItem {
        self.lib
            .movies
            .iter()
            .chain(&self.lib.shows)
            .chain(self.tabs.values().flatten())
            .find(|m| {
                m.merged_origins.len() > item.merged_origins.len()
                    && m.has_origin(item.origin_server_id.as_deref(), &item.id)
            })
            .unwrap_or(item)
    }

    /// Whether a server that answers has a copy that wasn't asked for `page`. Its library may
    /// have come later.
    fn has_more_copies(&self, page: &DetailsPage) -> bool {
        let copies = federation::item_origins(self.full_card(&page.item));
        let asked = |o: &&FederatedItemRef| page.was_asked(&o.server_id, &o.item_id);
        let mut others = copies.iter().filter(|o| !asked(o));
        others.any(|o| self.member_is_online(&o.server_id))
    }

    /// The version to choose first, on a server that answers.
    fn first_source(&self, item: &MediaItem, opened: &ItemRef) -> Option<SourceKey> {
        source_to_offer(item, opened, |server| {
            let id = server.unwrap_or(&self.primary_id);
            self.member(id).is_some_and(|m| m.health == Health::Online)
        })
    }

    fn page(&self, item: &ItemRef) -> Option<&DetailsPage> {
        self.pages
            .iter()
            .rev()
            .find(|p| {
                // The copy that was opened can have failed while another one answered.
                p.item.has_origin(Some(&item.server_id), &item.item_id)
                    || p.was_asked(&item.server_id, &item.item_id)
            })
    }

    fn remember_page(&mut self, page: DetailsPage) {
        self.pages.retain(|p| !p.item.same_card(&page.item));
        if self.pages.len() >= PAGES_KEPT {
            // The pages of its episodes, loaded ahead, don't push out the show's that is open.
            let oldest = self.pages.iter().position(|p| p.seasons.is_empty());
            self.pages.remove(oldest.unwrap_or(0));
        }
        self.pages.push(page);
    }

    /// A season, as something that can be marked watched on every server holding it.
    fn season_card(&self, item: &ItemRef) -> Option<MediaItem> {
        let season = self.pages.iter().rev().flat_map(|p| &p.seasons).find(|s| {
            federation::season_origins(s)
                .iter()
                .any(|o| o.server_id == item.server_id && o.item_id == item.item_id)
        })?;
        let mut card = normalize_jellyfin_item(
            &serde_json::json!({ "Id": season.id, "Name": season.name, "Type": "Season" }),
            "",
        );
        card.origin_server_id = season.origin_server_id.clone();
        card.origin_user_id = season.origin_user_id.clone();
        card.merged_origins = season.merged_origins.clone();
        Some(card)
    }

    /// Note a change to one copy everywhere it is shown.
    pub(super) fn apply(
        &mut self,
        server: &str,
        id: &str,
        change: UserChange,
        events: &mut Events,
    ) {
        let snap = self.snapshots.get(server);
        for episode in snap.map_or(Vec::new(), |s| s.watched_along(id, change)) {
            self.apply(server, &episode, change, events);
        }
        let lib = &mut self.lib;
        for list in [
            &mut lib.continue_watching,
            &mut lib.next_up,
            &mut lib.recent,
            &mut lib.recent_movies,
            &mut lib.recent_shows,
            &mut lib.movies,
            &mut lib.shows,
            &mut lib.youtube,
            &mut lib.hero,
        ]
        .into_iter()
        .chain(lib.recent_libraries.iter_mut().map(|row| &mut row.items))
        .chain(self.tabs.values_mut())
        .chain(self.people.iter_mut().map(|(_, page)| &mut page.titles))
        {
            for item in list {
                change.apply_to(item, server, id);
            }
        }
        if matches!(change, UserChange::Watched(true)) {
            let recent = [
                &mut lib.recent,
                &mut lib.recent_movies,
                &mut lib.recent_shows,
            ];
            let of_libraries = lib.recent_libraries.iter_mut().map(|row| &mut row.items);
            let cards = lib.movies.iter().chain(&lib.shows);
            add_watched_copies(
                recent.into_iter().chain(of_libraries).flatten(),
                cards.filter(|m| m.has_origin(Some(server), id)),
            );
        }
        if let Some(snap) = self.snapshots.get_mut(server) {
            snap.apply_change(id, change);
            self.unsaved.insert(server.to_owned());
        }
        for item in self.picks.get_mut(server).into_iter().flatten() {
            change.apply_to(item, server, id);
        }
        let kept = self.seasons.iter_mut().flat_map(|s| &mut s.episodes);
        let pages = self.pages.iter_mut();
        let shown = pages.flat_map(|p| {
            let titles = p.titles.iter_mut();
            p.episodes.iter_mut().chain(titles).chain([&mut p.item])
        });
        for item in kept.chain(shown) {
            let of = [&item.series_id, &item.season_id];
            if matches!(change, UserChange::Watched(_))
                && item.origin_server_id.as_deref() == Some(server)
                && of.iter().any(|of| of.as_deref() == Some(id))
            {
                // A show or a season is marked with all of its episodes.
                let id = item.id.clone();
                change.apply_to(item, server, &id);
            } else {
                change.apply_to(item, server, id);
            }
        }
        for page in &mut self.pages {
            if let UserChange::Watched(watched) = change {
                for season in &mut page.seasons {
                    if season.id == id && season.origin_server_id.as_deref() == Some(server) {
                        season.is_played = Some(watched);
                    }
                }
            }
        }
        if matches!(change, UserChange::Watched(true)) {
            self.lib.continue_watching.retain(|m| {
                !m.has_origin(Some(server), id) || m.playback_position_seconds.unwrap_or(0) > 0
            });
        }
        events.push(StoreEvent::ItemUpdated {
            server_id: server.to_owned(),
            item_id: id.to_owned(),
        });
    }
}

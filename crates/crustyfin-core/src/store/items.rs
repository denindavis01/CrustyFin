//! What the screens ask about titles: a library tab, a title's page, search, marking a title
//! watched or favourite, and which copy to play.

use anyhow::{Context as _, ensure};

use super::{Events, Health, ItemRef, LibraryStore, PlaybackCopy, State, StoreEvent};
use crate::federation;
use crate::i18n::{tr, trf};
use crate::library::{
    UserChange, ViewCategory, classify_library, combine, search_items, send_changes,
};
use crate::models::{FederatedItemRef, LibraryView, MediaItem, SeasonItem, SourceKey};
use crate::normalizer::normalize_jellyfin_item;

/// How many details pages are kept for going back to.
const PAGES_KEPT: usize = 8;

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
    /// Other servers have this title too, and [`LibraryStore::details`] with `merged` adds what
    /// they know.
    pub more_copies: bool,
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
        let (view, epoch) = {
            let st = self.lock();
            let view = st
                .view(view_id)
                .context(tr("This library isn't available"))?;
            if !st.needs_own_request(view) || st.tabs.contains_key(view_id) {
                return Ok(());
            }
            (view.clone(), st.epoch())
        };
        let kind = view.collection_type.clone();
        let (pool, _) = self.pool();
        let jf = self.0.jf.clone();
        let lists = pool
            .fan_out(view.targets(), move |_, session, id| {
                let (jf, kind) = (jf.clone(), kind.clone());
                async move {
                    let (url, uid, token) = (&session.server_url, &session.user_id, &session.token);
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
        self.update_at(epoch, |st, _| {
            st.tabs.insert(view.id, items);
            st.revision += 1;
        });
        Ok(())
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
            (None, ViewCategory::YouTube) => &st.lib.youtube,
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
        let st = self.lock();
        if let Some(page) = st.page(item) {
            return Some(page.clone());
        }
        let card = st.full_card(st.find(item)?);
        Some(DetailsPage {
            source: st.first_source(card, item),
            more_copies: card.server_count() > 1,
            item: card.clone(),
            seasons: Vec::new(),
            season: None,
            episodes: Vec::new(),
        })
    }

    /// Load a title's page, with the episodes of `season` (a season's key) for a show. Without
    /// `merged` only the copy that was opened is asked, so a slow server doesn't hold the page
    /// up; ask again with it when the page says there are more copies.
    pub async fn details(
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
        for copy in &copies {
            // A page restored at launch comes before the servers have answered.
            self.settled(&copy.server_id).await;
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
        let (details, seasons, season, episodes) = pool
            .fetch_details_bundle(&self.0.jf, &asked, season)
            .await?;
        self.update_for(generation, |st, _| {
            let page = DetailsPage {
                source: st.first_source(&details, item),
                more_copies: !merged && copies.iter().any(|c| c.server_id != item.server_id),
                item: details,
                seasons,
                season,
                episodes,
            };
            st.remember_page(page.clone());
            page
        })
        .context(super::another_profile())
    }

    /// Switch a show's page to another season.
    pub async fn select_season(&self, item: &ItemRef, season: &str) -> anyhow::Result<DetailsPage> {
        let generation = self.generation();
        let mut page = self
            .lock()
            .page(item)
            .cloned()
            .context(tr("Open the show again"))?;
        let chosen = page
            .seasons
            .iter()
            .find(|s| s.key() == season)
            .context(tr("This season isn't listed any more"))?;
        let (pool, _) = self.pool();
        page.episodes = pool
            .fetch_merged_episodes(
                &self.0.jf,
                &federation::season_origins(chosen),
                &federation::item_origins(&page.item),
            )
            .await?;
        page.season = Some(season.to_owned());
        self.update_for(generation, |st, _| st.remember_page(page.clone()))
            .context(super::another_profile())?;
        Ok(page)
    }

    /// A title nothing is known about but its ids, as after the app was restarted on its page.
    fn stub(&self, item: &ItemRef) -> MediaItem {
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
        let (pool, generation) = self.pool();
        let targets = {
            let st = self.lock();
            let cross_server = st.members.len() > 1
                && match change {
                    UserChange::Favorite(_) => st.links.sync_favorites,
                    UserChange::Watched(_) => st.links.sync_watched,
                    UserChange::Progress(_) => false,
                };
            st.find(item)
                .map(|m| st.full_card(m).clone())
                .or_else(|| st.season_card(item))
                .map(|card| {
                    pool.write_targets(&card, &item.server_id, &item.item_id, cross_server, false)
                })
        };
        let targets = targets.unwrap_or_else(|| {
            let session = pool.get(Some(&item.server_id)).map(|(_, s)| s.clone());
            vec![(item.server_id.clone(), item.item_id.clone(), session)]
        });
        if pool.get(Some(&item.server_id)).is_none() {
            self.update(|_, events| {
                events.push(StoreEvent::error(tr("This version's server is offline")));
            });
            return;
        }
        let sink = self.sink(generation);
        let results = send_changes(self.0.jf.clone(), targets, change, Some(&sink)).await;
        self.update_for(generation, |st, events| {
            let total = results.len();
            let mut saved = 0;
            for (server, id, ok) in results {
                if ok {
                    st.apply(&server, &id, change, events);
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

    /// The copy of a title to play: the version picked, else the first on a server that answers.
    /// `generation` is the one the screen was drawn under; after switching profiles its choice
    /// means nothing.
    pub(super) fn copy_to_play(
        &self,
        card: &MediaItem,
        source: Option<&SourceKey>,
        generation: u64,
    ) -> anyhow::Result<PlaybackCopy> {
        let (pool, current) = self.pool();
        ensure!(generation == current, super::another_profile());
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
}

impl State {
    fn view(&self, id: &str) -> Option<&LibraryView> {
        self.lib.views.iter().find(|v| v.id == id)
    }

    fn needs_own_request(&self, view: &LibraryView) -> bool {
        let category = classify_library(view);
        let catalog = match category {
            ViewCategory::Movies => &self.lib.movies,
            ViewCategory::TvShows => &self.lib.shows,
            ViewCategory::YouTube => return false,
            _ => return true,
        };
        let alike = |v: &&LibraryView| classify_library(v) == category;
        let several = self.lib.views.iter().filter(alike).count() > 1;
        several || (catalog.is_empty() && !self.members.iter().any(|m| m.catalogs_pending))
    }

    /// The catalogs' card for `item`, when it lists more copies: rows such as Continue Watching
    /// hold only the copies that belong there.
    pub(super) fn full_card<'a>(&'a self, item: &'a MediaItem) -> &'a MediaItem {
        self.lib
            .movies
            .iter()
            .chain(&self.lib.shows)
            .find(|m| {
                m.merged_origins.len() > item.merged_origins.len()
                    && m.has_origin(item.origin_server_id.as_deref(), &item.id)
            })
            .unwrap_or(item)
    }

    /// The version to choose first: one of the copy that was opened, else the first whose server
    /// answers.
    pub(super) fn first_source(&self, item: &MediaItem, opened: &ItemRef) -> Option<SourceKey> {
        let online = |server: Option<&str>| {
            let id = server.unwrap_or(&self.primary_id);
            self.member(id).is_some_and(|m| m.health == Health::Online)
        };
        let usable = || {
            item.media_sources
                .iter()
                .flatten()
                .filter(|s| online(s.origin_server_id.as_deref()))
        };
        usable()
            .find(|s| {
                s.origin_server_id.as_deref() == Some(opened.server_id.as_str())
                    && s.origin_item_id.as_deref() == Some(opened.item_id.as_str())
            })
            .or_else(|| usable().next())
            .map(|s| s.key())
    }

    fn page(&self, item: &ItemRef) -> Option<&DetailsPage> {
        self.pages
            .iter()
            .rev()
            .find(|p| p.item.has_origin(Some(&item.server_id), &item.item_id))
    }

    fn remember_page(&mut self, page: DetailsPage) {
        self.pages.retain(|p| !p.item.same_card(&page.item));
        if self.pages.len() >= PAGES_KEPT {
            self.pages.remove(0);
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
        .chain(self.tabs.values_mut())
        .chain(self.people.iter_mut().map(|(_, page)| &mut page.titles))
        {
            for item in list {
                change.apply_to(item, server, id);
            }
        }
        if let Some(snap) = self.snapshots.get_mut(server) {
            snap.apply_change(id, change);
        }
        for page in &mut self.pages {
            change.apply_to(&mut page.item, server, id);
            for episode in &mut page.episodes {
                change.apply_to(episode, server, id);
            }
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

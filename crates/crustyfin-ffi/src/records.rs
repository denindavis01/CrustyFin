//! What the screens are given, made from the core's own types. Cards carry only what a card shows:
//! a library can have thousands.

use crustyfin_core::credits::{born_line, credits};
use crustyfin_core::i18n::{tr, trf};
use crustyfin_core::library::{
    CatalogFilterMode, CatalogSortBy, HomeRow, ViewCategory, classify_library,
    landscape_thumbnail_urls,
};
use crustyfin_core::models::{
    CastMember, HomeSectionKind, JellyfinSession, LibraryView, MediaItem, MediaSourceItem,
    SeasonItem, SourceKey,
};
use crustyfin_core::normalizer::{build_user_avatar_url, normalize_server_url};
use crustyfin_core::store::{self, DetailsPage, Health, ItemRef, PersonRef, ServerRow, StoreEvent};
use crustyfin_core::upcoming::{UpcomingEpisode, unreleased_season};

/// Which title, on which server. It survives the app being closed, so screens keep it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ItemKey {
    pub server_id: String,
    pub user_id: String,
    pub item_id: String,
    pub series_id: Option<String>,
    pub season_id: Option<String>,
}

impl From<ItemRef> for ItemKey {
    fn from(r: ItemRef) -> Self {
        Self {
            server_id: r.server_id,
            user_id: r.user_id,
            item_id: r.item_id,
            series_id: r.series_id,
            season_id: r.season_id,
        }
    }
}

impl From<ItemKey> for ItemRef {
    fn from(k: ItemKey) -> Self {
        Self {
            server_id: k.server_id,
            user_id: k.user_id,
            item_id: k.item_id,
            series_id: k.series_id,
            season_id: k.season_id,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ItemKind {
    Movie,
    Show,
    Episode,
    Collection,
    Other,
}

fn kind_of(item: &MediaItem) -> ItemKind {
    match item.media_type.as_deref().unwrap_or("") {
        t if t.eq_ignore_ascii_case("Movie") => ItemKind::Movie,
        t if t.eq_ignore_ascii_case("Series") => ItemKind::Show,
        t if t.eq_ignore_ascii_case("Episode") => ItemKind::Episode,
        _ if item.is_collection() => ItemKind::Collection,
        _ => ItemKind::Other,
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Card {
    pub key: ItemKey,
    /// The same card keeps its id when a list is loaded again.
    pub id: String,
    pub kind: ItemKind,
    pub title: String,
    /// The line below the title.
    pub subtitle: String,
    pub poster: Option<String>,
    /// A 16:9 picture, and what to show when there is none.
    pub wide: Option<String>,
    pub wide_fallback: Option<String>,
    /// Watched and not being watched again: with [`Self::progress`] it is never both.
    pub played: bool,
    pub favorite: bool,
    /// How much has been watched, from 0 to 1, when it was left part way.
    pub progress: Option<f32>,
    pub minutes_left: Option<i64>,
    /// Where it is, when that is on several servers. [`Self::key`] is one of them.
    pub copies: Vec<CardCopy>,
    /// Which server it is on, when several are shown together.
    pub server: Option<String>,
}

pub(crate) fn card(item: &MediaItem, shows_servers: bool) -> Card {
    let (wide, wide_fallback) = landscape_thumbnail_urls(item);
    let total = item.total_duration_seconds.unwrap_or(0);
    let position = item.playback_position_seconds.unwrap_or(0);
    let started = total > 0 && position > 0 && position < total;
    Card {
        key: ItemRef::of(item).into(),
        id: item.ui_key(),
        kind: kind_of(item),
        title: item.title.clone(),
        subtitle: subtitle(item, shows_servers),
        poster: url(&item.poster_url),
        wide: url(&wide),
        wide_fallback: url(&wide_fallback),
        played: item.is_watched(),
        favorite: item.is_favorite.unwrap_or(false),
        progress: started.then(|| (position as f32 / total as f32).clamp(0.01, 0.99)),
        minutes_left: started.then(|| ((total - position) / 60).max(1)),
        copies: copies(item),
        server: shows_servers.then(|| server_badge(item)).flatten(),
    }
}

/// One server's copy of a title.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CardCopy {
    pub server_id: String,
    pub item_id: String,
}

fn copies(item: &MediaItem) -> Vec<CardCopy> {
    let copies = crustyfin_core::federation::item_origins(item);
    if copies.len() < 2 {
        return Vec::new();
    }
    let copies = copies.into_iter().map(|c| CardCopy {
        server_id: c.server_id,
        item_id: c.item_id,
    });
    copies.collect()
}

pub(crate) fn cards<'a>(
    items: impl IntoIterator<Item = &'a MediaItem>,
    shows_servers: bool,
) -> Vec<Card> {
    items.into_iter().map(|m| card(m, shows_servers)).collect()
}

/// Which server it is on matters more than the picture's size, and a card has little room.
pub(crate) fn subtitle(item: &MediaItem, shows_servers: bool) -> String {
    let show = item
        .series_title
        .as_deref()
        .filter(|s| !s.trim().is_empty());
    let number = episode_number(item);
    let year = (item.year > 0).then(|| item.year.to_string());
    let parts: Vec<String> = match show {
        Some(show) => [Some(show.to_owned()), number]
            .into_iter()
            .flatten()
            .collect(),
        None => {
            let quality = text(&item.resolution).filter(|_| !shows_servers || year.is_none());
            [year, quality].into_iter().flatten().collect()
        }
    };
    parts.join(" • ")
}

pub(crate) fn episode_number(item: &MediaItem) -> Option<String> {
    Some(format!(
        "S{:02}E{:02}",
        item.season_number?, item.episode_number?
    ))
}

fn server_badge(item: &MediaItem) -> Option<String> {
    match item.server_count() {
        n if n > 1 => Some(trf("{} servers", &[&n])),
        _ => item.origin_server_name.clone().filter(|s| !s.is_empty()),
    }
}

fn text(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_owned())
}

fn url(s: &str) -> Option<String> {
    text(s)
}

/// What is known about a title besides its name.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Facts {
    pub overview: String,
    pub tagline: Option<String>,
    pub year: Option<i32>,
    pub minutes: Option<i64>,
    pub official_rating: Option<String>,
    pub score: Option<f32>,
    pub quality: Option<String>,
    pub genres: Vec<String>,
    pub backdrop: Option<String>,
    /// The title drawn as a picture.
    pub logo: Option<String>,
}

pub(crate) fn facts(item: &MediaItem) -> Facts {
    Facts {
        overview: item.overview.clone(),
        tagline: item.tagline.as_deref().and_then(text),
        year: Some(item.year).filter(|y| *y > 0),
        minutes: Some(item.duration_minutes).filter(|m| *m > 0),
        official_rating: item.official_rating.as_deref().and_then(text),
        score: item.community_rating.filter(|s| *s > 0.0),
        quality: text(&item.resolution),
        genres: item.genres.clone(),
        backdrop: url(&item.backdrop_url),
        logo: item.logo_url.as_deref().and_then(url),
    }
}

/// A title in the spotlight at the top of Home.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Spotlight {
    pub card: Card,
    pub facts: Facts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum HomeSection {
    Spotlight,
    /// The libraries themselves, in [`CardRow::libraries`].
    Libraries,
    ContinueWatching,
    RecentMovies,
    RecentShows,
    Recent,
    /// A row for each library.
    RecentLibraries,
    NextUp,
}

impl From<HomeSectionKind> for HomeSection {
    fn from(k: HomeSectionKind) -> Self {
        match k {
            HomeSectionKind::HeroSpotlight => Self::Spotlight,
            HomeSectionKind::Libraries => Self::Libraries,
            HomeSectionKind::ContinueWatching => Self::ContinueWatching,
            HomeSectionKind::RecentlyAddedMovies => Self::RecentMovies,
            HomeSectionKind::RecentlyAddedShows => Self::RecentShows,
            HomeSectionKind::RecentlyAddedAll => Self::Recent,
            HomeSectionKind::RecentlyAddedLibraries => Self::RecentLibraries,
            HomeSectionKind::NextUpEpisodes => Self::NextUp,
        }
    }
}

impl From<HomeSection> for HomeSectionKind {
    fn from(s: HomeSection) -> Self {
        match s {
            HomeSection::Spotlight => Self::HeroSpotlight,
            HomeSection::Libraries => Self::Libraries,
            HomeSection::ContinueWatching => Self::ContinueWatching,
            HomeSection::RecentMovies => Self::RecentlyAddedMovies,
            HomeSection::RecentShows => Self::RecentlyAddedShows,
            HomeSection::Recent => Self::RecentlyAddedAll,
            HomeSection::RecentLibraries => Self::RecentlyAddedLibraries,
            HomeSection::NextUp => Self::NextUpEpisodes,
        }
    }
}

impl HomeSection {
    /// The row a card can be taken off.
    pub(crate) fn removable(self) -> Option<HomeRow> {
        match self {
            Self::ContinueWatching => Some(HomeRow::ContinueWatching),
            Self::NextUp => Some(HomeRow::NextUp),
            _ => None,
        }
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Spotlight => tr("Spotlight"),
            Self::Libraries => tr("Libraries"),
            Self::ContinueWatching => tr("Continue Watching"),
            Self::RecentMovies => tr("Recently Added Movies"),
            Self::RecentShows => tr("Recently Added Shows"),
            Self::Recent => tr("Recently Added"),
            Self::RecentLibraries => tr("Recently Added by Library"),
            Self::NextUp => tr("Next Up"),
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CardRow {
    pub section: HomeSection,
    pub title: String,
    pub cards: Vec<Card>,
    /// The library, when each has its own row in this section.
    #[uniffi(default = None)]
    pub library_id: Option<String>,
    /// What [`HomeSection::Libraries`] has instead of cards.
    #[uniffi(default = [])]
    pub libraries: Vec<MediaLibrary>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Home {
    pub spotlight: Vec<Spotlight>,
    /// The rows this profile wants, in its order, without the empty ones.
    pub rows: Vec<CardRow>,
    /// A server may still add to it.
    pub loading: bool,
    /// What the next launch starts with, once that is known. Its pictures can be fetched ahead.
    #[uniffi(default = None)]
    pub next_launch: Option<Spotlight>,
}

/// A part of Home that can be turned off or moved.
#[derive(Debug, Clone, uniffi::Record)]
pub struct HomeSectionChoice {
    pub section: HomeSection,
    pub title: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct HomeSettings {
    pub sections: Vec<HomeSectionChoice>,
    /// The size of the cards, from 50 to 130.
    pub card_percent: u32,
    /// How high the spotlight is, from 50 to 100.
    pub spotlight_percent: u32,
    /// Leave watched titles out of the Recently Added rows.
    #[uniffi(default = false)]
    pub hide_watched_recent: bool,
    /// The libraries that can have a row of their own.
    #[uniffi(default = [])]
    pub recent_libraries: Vec<LibraryChoice>,
    /// The libraries that can have a card in [`HomeSection::Libraries`].
    #[uniffi(default = [])]
    pub libraries: Vec<LibraryChoice>,
    /// Whose settings these are.
    #[uniffi(default = "")]
    pub profile: String,
}

/// Whether a library is shown in a section of Home that lets each be chosen.
#[derive(Debug, Clone, uniffi::Record)]
pub struct LibraryChoice {
    pub id: String,
    pub name: String,
    pub shown: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LibraryKind {
    Movies,
    Shows,
    YouTube,
    Other,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct MediaLibrary {
    pub id: String,
    pub name: String,
    pub kind: LibraryKind,
    /// A 16:9 picture.
    #[uniffi(default = None)]
    pub image: Option<String>,
}

impl From<&LibraryView> for MediaLibrary {
    fn from(view: &LibraryView) -> Self {
        Self {
            id: view.id.clone(),
            name: view.name.clone(),
            kind: match classify_library(view) {
                ViewCategory::Movies => LibraryKind::Movies,
                ViewCategory::TvShows => LibraryKind::Shows,
                ViewCategory::YouTube => LibraryKind::YouTube,
                _ => LibraryKind::Other,
            },
            image: view.image_url.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SortBy {
    Title,
    TitleDescending,
    RecentlyAdded,
    Score,
    Newest,
    Oldest,
    Longest,
}

impl From<SortBy> for CatalogSortBy {
    fn from(s: SortBy) -> Self {
        match s {
            SortBy::Title => Self::TitleAsc,
            SortBy::TitleDescending => Self::TitleDesc,
            SortBy::RecentlyAdded => Self::AddedDesc,
            SortBy::Score => Self::RatingDesc,
            SortBy::Newest => Self::YearDesc,
            SortBy::Oldest => Self::YearAsc,
            SortBy::Longest => Self::DurationDesc,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum WatchFilter {
    All,
    Unwatched,
    Favorites,
}

impl From<WatchFilter> for CatalogFilterMode {
    fn from(s: WatchFilter) -> Self {
        match s {
            WatchFilter::All => Self::All,
            WatchFilter::Unwatched => Self::Unwatched,
            WatchFilter::Favorites => Self::Favorites,
        }
    }
}

/// What a library screen lists.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LibraryQuery {
    pub library_id: String,
    pub sort: SortBy,
    pub filter: WatchFilter,
    pub genre: Option<String>,
}

/// Part of a library's titles. The first part starts the list over; later parts continue it.
#[derive(Debug, Clone, uniffi::Record)]
pub struct LibraryPart {
    pub name: String,
    pub cards: Vec<Card>,
    /// How many titles the whole list has.
    pub total: u32,
    /// The genres to choose from. Only with the first part.
    pub genres: Vec<String>,
    /// Changes whenever the list does. A part with another version belongs to another list.
    pub version: u64,
    /// More titles may still arrive from the servers.
    pub loading: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SearchResults {
    pub cards: Vec<Card>,
    /// A library is still loading, so more may turn up.
    pub loading: bool,
}

/// Someone credited on a title. Like [`ItemKey`], screens keep it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PersonKey {
    /// The server of the title they were credited on.
    pub server_id: String,
    pub person_id: String,
    pub name: String,
}

impl From<PersonKey> for PersonRef {
    fn from(k: PersonKey) -> Self {
        Self {
            server_id: k.server_id,
            person_id: k.person_id,
            name: k.name,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Person {
    pub key: PersonKey,
    /// Whom they play.
    pub role: Option<String>,
    pub image: Option<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct PersonPage {
    /// When and where they were born, as a line of text.
    pub born: Option<String>,
    pub about: String,
    /// The movies and shows they worked on, newest first.
    pub titles: Vec<Card>,
}

pub(crate) fn person_page(page: &store::PersonPage, shows_servers: bool) -> PersonPage {
    let about = page.about.as_ref();
    PersonPage {
        born: about.and_then(born_line),
        about: about.map_or(String::new(), |p| p.overview.trim().to_owned()),
        titles: cards(&page.titles, shows_servers),
    }
}

/// One file of a title, on one server.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct VersionKey {
    pub user_id: Option<String>,
    pub server_id: Option<String>,
    pub item_id: Option<String>,
    pub source_id: String,
}

impl From<SourceKey> for VersionKey {
    fn from(k: SourceKey) -> Self {
        Self {
            user_id: k.user_id,
            server_id: k.server_id,
            item_id: k.item_id,
            source_id: k.source_id,
        }
    }
}

impl From<VersionKey> for SourceKey {
    fn from(k: VersionKey) -> Self {
        Self {
            user_id: k.user_id,
            server_id: k.server_id,
            item_id: k.item_id,
            source_id: k.source_id,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Version {
    pub key: VersionKey,
    pub name: String,
    /// Picture, sound and size, as "1080p • HEVC • AC3 5.1 • 4.2 GB".
    pub detail: String,
    pub server: Option<String>,
}

fn version(src: &MediaSourceItem, shows_servers: bool) -> Version {
    let stream = |kind: &str| {
        src.media_streams
            .iter()
            .filter(|s| s.stream_type.eq_ignore_ascii_case(kind))
            .max_by_key(|s| s.is_default.unwrap_or(false))
    };
    let mut detail = Vec::new();
    if let Some(video) = stream("Video") {
        detail.extend(
            video
                .height
                .map(|h| picture_size(video.width.unwrap_or(0), h).to_owned()),
        );
        detail.extend(text(&video.codec.to_uppercase()));
    }
    if let Some(audio) = stream("Audio") {
        let layout = audio.channel_layout.as_deref().and_then(text);
        let codec = audio.codec.to_uppercase();
        detail.extend(text(&format!("{codec} {}", layout.unwrap_or_default())));
    }
    detail.extend(src.size.filter(|b| *b > 0).map(file_size));
    Version {
        key: src.key().into(),
        name: src.name.clone(),
        detail: detail.join(" • "),
        server: src.origin_server_name.clone().filter(|_| shows_servers),
    }
}

/// A picture's size by the names and limits the core uses for whole titles. Wide films are cropped,
/// so the width counts too.
fn picture_size(width: i32, height: i32) -> &'static str {
    match (width, height) {
        (w, h) if w >= 3200 || h >= 1800 => "4K",
        (w, h) if w >= 2400 || h >= 1350 => "1440p",
        (w, h) if w >= 1600 || h >= 900 => "1080p",
        (w, h) if w >= 1100 || h >= 650 => "720p",
        _ => "480p",
    }
}

fn file_size(bytes: i64) -> String {
    let gb = bytes as f64 / 1e9;
    if gb >= 1.0 {
        trf("{} GB", &[&format!("{gb:.1}")])
    } else {
        let mb = (bytes as f64 / 1e6).max(1.0);
        trf("{} MB", &[&format!("{mb:.0}")])
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Season {
    pub key: String,
    pub name: String,
    pub played: bool,
    /// Nothing of it is on a server yet.
    #[uniffi(default = false)]
    pub unreleased: bool,
}

/// An episode that hasn't come out yet. There is nothing to play, mark or download.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Upcoming {
    /// "S02E01".
    pub number: String,
    pub title: String,
    pub overview: String,
    /// The day it comes out, such as "Tomorrow".
    pub day: String,
    pub picture: Option<String>,
    pub fallback: Option<String>,
}

/// The episode of a show that comes out next.
#[derive(Debug, Clone, uniffi::Record)]
pub struct NextEpisode {
    /// "Next episode airs tomorrow".
    pub line: String,
    /// Its number and title.
    pub name: String,
    /// The key of its season.
    pub season: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Episode {
    pub card: Card,
    pub number: Option<i32>,
    pub minutes: Option<i64>,
    pub overview: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Details {
    pub card: Card,
    pub facts: Facts,
    /// For an episode: its show and number.
    pub show: Option<String>,
    pub number: Option<String>,
    pub directors: Vec<Person>,
    pub writers: Vec<Person>,
    pub cinematographers: Vec<Person>,
    pub cast: Vec<Person>,
    pub versions: Vec<Version>,
    /// The version to start with.
    pub version: Option<VersionKey>,
    pub seasons: Vec<Season>,
    pub season: Option<String>,
    pub episodes: Vec<Episode>,
    /// What is in it, when it is a collection.
    pub titles: Vec<Card>,
    /// They couldn't be listed.
    pub titles_failed: bool,
    /// Other servers have it too and weren't asked yet.
    pub more_copies: bool,
    /// Which sign-in it was made under. It goes with `play`.
    pub generation: u64,
    #[uniffi(default = None)]
    pub next: Option<NextEpisode>,
    /// The season's episodes that haven't come out yet.
    #[uniffi(default = [])]
    pub upcoming: Vec<Upcoming>,
}

pub(crate) fn details(page: &DetailsPage, generation: u64, shows_servers: bool) -> Details {
    let item = &page.item;
    let is_episode = kind_of(item) == ItemKind::Episode;
    let shown = page.shown();
    let credits = credits(item.people.as_deref().unwrap_or_default());
    let people =
        |list: &[CastMember]| -> Vec<Person> { list.iter().map(|p| person(p, item)).collect() };
    Details {
        card: card(item, shows_servers),
        facts: facts(item),
        show: item.series_title.clone().filter(|_| is_episode),
        number: episode_number(item).filter(|_| is_episode),
        directors: people(&credits.directors),
        writers: people(&credits.writers),
        cinematographers: people(&credits.cinematographers),
        cast: people(&credits.cast),
        versions: item
            .media_sources
            .iter()
            .flatten()
            .map(|s| version(s, shows_servers))
            .collect(),
        version: page.source.clone().map(Into::into),
        seasons: shown.seasons.iter().map(season).collect(),
        season: shown.season,
        episodes: page
            .episodes
            .iter()
            .map(|e| Episode {
                card: card(e, shows_servers),
                number: e.episode_number,
                minutes: Some(e.duration_minutes).filter(|m| *m > 0),
                overview: e.overview.clone(),
            })
            .collect(),
        titles: page.titles.iter().map(|t| card(t, shows_servers)).collect(),
        titles_failed: page.titles_failed,
        more_copies: page.more_copies,
        generation,
        next: shown.next.map(|(episode, season)| NextEpisode {
            line: episode.headline(),
            name: [episode.number(), episode.title].join("  •  "),
            season,
        }),
        upcoming: shown.episodes.into_iter().map(upcoming).collect(),
    }
}

fn upcoming(episode: UpcomingEpisode) -> Upcoming {
    Upcoming {
        number: episode.number(),
        day: episode.day(),
        picture: url(&episode.picture),
        fallback: url(&episode.picture_fallback),
        title: episode.title,
        overview: episode.overview,
    }
}

/// Someone credited on `title`.
fn person(p: &CastMember, title: &MediaItem) -> Person {
    let is_guest = p.member_type.as_deref() == Some("GuestStar");
    Person {
        key: PersonKey {
            server_id: title.origin_server_id.clone().unwrap_or_default(),
            person_id: p.id.trim().to_owned(),
            name: p.name.trim().to_owned(),
        },
        role: p
            .role
            .as_deref()
            .and_then(text)
            .or_else(|| is_guest.then(|| tr("Guest star").to_owned())),
        image: p.image_url.as_deref().and_then(url),
    }
}

fn season(s: &SeasonItem) -> Season {
    Season {
        key: s.key(),
        name: s.name.clone(),
        played: s.is_played.unwrap_or(false),
        unreleased: unreleased_season(&s.key()).is_some(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ServerHealth {
    Connecting,
    Online,
    Offline,
    NeedsSignIn,
}

impl From<Health> for ServerHealth {
    fn from(h: Health) -> Self {
        match h {
            Health::Connecting => Self::Connecting,
            Health::Online => Self::Online,
            Health::Offline => Self::Offline,
            Health::NeedsSignIn => Self::NeedsSignIn,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Server {
    pub id: String,
    pub name: String,
    /// The name, told apart from another server's when they are the same.
    pub label: String,
    pub address: String,
    /// The second address, when it has both a local and a remote one.
    pub other_address: Option<String>,
    /// The one of them in use, once the server answered there.
    pub address_in_use: Option<String>,
    /// The one of them it was told to use. `None`: the first that answers.
    pub chosen_address: Option<String>,
    /// The signed-in profile is on it.
    pub is_primary: bool,
    /// Whose library it adds to the Unified Library.
    pub linked_user: Option<String>,
    /// How it is doing, when its library is shown.
    pub health: Option<ServerHealth>,
}

impl From<ServerRow> for Server {
    fn from(row: ServerRow) -> Self {
        let address = normalize_server_url(&row.server.url);
        let (local, remote) = row.server.normalized_endpoints();
        Self {
            other_address: [local, remote]
                .into_iter()
                .flatten()
                .find(|url| *url != address),
            address_in_use: row.address,
            chosen_address: row.chosen_address,
            id: row.server.id,
            name: row.server.name,
            label: row.label,
            address,
            is_primary: row.is_primary,
            linked_user: row.linked_user,
            health: row.health.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Profile {
    pub server_id: String,
    pub user_id: String,
    pub name: String,
    pub image: Option<String>,
    /// Its sign-in is saved; otherwise the password is needed again.
    pub signed_in: bool,
}

pub(crate) fn profile(session: &JellyfinSession, server_id: String) -> Profile {
    Profile {
        server_id,
        user_id: session.user_id.clone(),
        name: session.username.clone(),
        image: build_user_avatar_url(
            &session.server_url,
            &session.user_id,
            session.primary_image_tag.as_deref(),
        ),
        signed_in: !session.token.is_empty(),
    }
}

/// Who is signed in, and what else is saved.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Accounts {
    pub active: Option<Profile>,
    /// The signed-in profile has to sign in again.
    pub expired: bool,
    pub servers: Vec<Server>,
    pub profiles: Vec<Profile>,
    pub unified: bool,
    pub sync_watched: bool,
    pub sync_favorites: bool,
    /// All libraries of a kind are one, whatever their names.
    pub combine_by_kind: bool,
    /// Only the best copy of a title is offered.
    pub best_copy_only: bool,
}

/// Someone a server lists on its own sign-in page.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PublicUser {
    pub id: String,
    pub name: String,
    pub image: Option<String>,
    pub has_password: bool,
}

#[derive(Debug, Clone, uniffi::Enum)]
pub enum CoreEvent {
    /// Home, a library or its search results changed.
    LibraryChanged,
    /// One copy of a title was marked, or its position moved.
    ItemChanged { server_id: String, item_id: String },
    /// Part of a page that is being loaded is there: `known_details` has it.
    PageArrived { server_id: String, item_id: String },
    /// A server came, went, or finished loading.
    ServersChanged,
    /// Another profile is signed in, or none.
    AccountChanged,
    /// The signed-in profile has to sign in again.
    SessionExpired,
    /// The list of downloads or how far they are.
    DownloadsChanged,
    /// Something to tell the person. `undo` goes to `CrustyCore.undo`.
    Message {
        text: String,
        is_error: bool,
        undo: Option<u64>,
    },
}

impl From<StoreEvent> for CoreEvent {
    fn from(event: StoreEvent) -> Self {
        match event {
            StoreEvent::LibraryUpdated { .. } => Self::LibraryChanged,
            StoreEvent::ItemUpdated { server_id, item_id } => {
                Self::ItemChanged { server_id, item_id }
            }
            StoreEvent::PageArrived { server_id, item_id } => {
                Self::PageArrived { server_id, item_id }
            }
            StoreEvent::MemberStatus => Self::ServersChanged,
            StoreEvent::AccountChanged => Self::AccountChanged,
            StoreEvent::SessionExpired => Self::SessionExpired,
            StoreEvent::Toast {
                message,
                is_error,
                undo,
            } => Self::Message {
                text: message,
                is_error,
                undo,
            },
        }
    }
}

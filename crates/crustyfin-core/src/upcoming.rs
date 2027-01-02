//! Episodes that haven't come out yet, as far as a show's servers know of them. They have no file,
//! so they are never a [`MediaItem`]: nothing that plays, downloads or marks titles can take one.
//!
//! Jellyfin lists them when its TMDb or TheTVDB plugin is set to add them. Most servers don't.

use std::collections::BTreeSet;

use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveTime, TimeDelta, TimeZone};
use serde_json::Value;

use crate::credits::long_date;
use crate::i18n::{tr, trf};
use crate::models::{MediaItem, SeasonItem};
use crate::normalizer::{build_image_url, normalize_jellyfin_item};

/// Starts the key of a season none of whose episodes are on a server yet.
const SEASON_KEY: &str = "unreleased::";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpcomingEpisode {
    pub season: i32,
    pub episode: i32,
    pub title: String,
    pub overview: String,
    pub airs: NaiveDate,
    pub picture: String,
    pub picture_fallback: String,
    /// The show's poster, for a season that has none of its own.
    poster: String,
}

impl UpcomingEpisode {
    /// "S02E01".
    pub fn number(&self) -> String {
        format!("S{:02}E{:02}", self.season, self.episode)
    }

    /// The day it comes out: "Today", "Tomorrow" or "9 January 2027".
    pub fn day(&self) -> String {
        self.day_from(today())
    }

    fn day_from(&self, today: NaiveDate) -> String {
        match self.days_from(today) {
            0 => tr("Today").to_owned(),
            1 => tr("Tomorrow").to_owned(),
            _ => self.date(),
        }
    }

    /// "Next episode airs on 9 January 2027".
    pub fn headline(&self) -> String {
        self.headline_from(today())
    }

    fn headline_from(&self, today: NaiveDate) -> String {
        match self.days_from(today) {
            0 => tr("Next episode airs today").to_owned(),
            1 => tr("Next episode airs tomorrow").to_owned(),
            _ => trf("Next episode airs on {}", &[&self.date()]),
        }
    }

    fn days_from(&self, today: NaiveDate) -> i64 {
        (self.airs - today).num_days()
    }

    fn date(&self) -> String {
        let date = self.airs.to_string();
        long_date(Some(&date)).unwrap_or(date)
    }
}

/// Today where the user is.
pub(crate) fn today() -> NaiveDate {
    Local::now().date_naive()
}

/// The day a server means with an air date. It keeps a day as midnight, either in UTC or in its
/// own time zone, which is most likely the user's too. Of another zone the nearest UTC midnight is
/// right, unless the server is 13 or 14 hours ahead of UTC or 12 behind it.
fn air_day(date: &str, zone: &impl TimeZone) -> Option<NaiveDate> {
    let at = DateTime::parse_from_rfc3339(date.trim()).ok()?.to_utc();
    // Jellyfin writes 0001-01-01 for "unknown".
    if at.year() <= 1 {
        return None;
    }
    let local = at.with_timezone(zone).naive_local();
    if at.time() != NaiveTime::MIN && local.time() == NaiveTime::MIN {
        return Some(local.date());
    }
    Some((at + TimeDelta::hours(12)).date_naive())
}

/// Whether the server only knows of it and has no file.
pub(crate) fn is_virtual(raw: &Value) -> bool {
    raw["LocationType"].as_str() == Some("Virtual")
}

/// The season and episode numbers of an episode; a file can hold more than one.
fn numbers(raw: &Value) -> Vec<(i32, i32)> {
    let number = |key: &str| raw[key].as_i64().and_then(|n| i32::try_from(n).ok());
    let (Some(season), Some(first)) = (number("ParentIndexNumber"), number("IndexNumber")) else {
        return Vec::new();
    };
    // No file holds hundreds of episodes.
    let last =
        number("IndexNumberEnd").filter(|last| (first..first.saturating_add(100)).contains(last));
    (first..=last.unwrap_or(first))
        .map(|n| (season, n))
        .collect()
}

/// The episodes with a file among what servers answered.
pub(crate) fn on_servers<'a>(answers: impl IntoIterator<Item = &'a Value>) -> BTreeSet<(i32, i32)> {
    let real = answers.into_iter().filter(|raw| !is_virtual(raw));
    real.flat_map(numbers).collect()
}

/// The episodes without a file in what each server answered, with its address. One without a date
/// or a number is left out: it may be an old one that is missing.
pub(crate) fn unreleased(answers: &[(String, Vec<Value>)]) -> Vec<UpcomingEpisode> {
    let real = on_servers(answers.iter().flat_map(|(_, list)| list));
    let mut found: Vec<UpcomingEpisode> = Vec::new();
    for (url, raw) in answers
        .iter()
        .flat_map(|(url, list)| list.iter().map(move |raw| (url, raw)))
    {
        if !is_virtual(raw) {
            continue;
        }
        let airs = raw["PremiereDate"]
            .as_str()
            .and_then(|date| air_day(date, &Local));
        let (Some(&(season, episode)), Some(airs)) = (numbers(raw).first(), airs) else {
            continue;
        };
        let known = |e: &UpcomingEpisode| (e.season, e.episode) == (season, episode);
        if real.contains(&(season, episode)) || found.iter().any(known) {
            continue;
        }
        let item = normalize_jellyfin_item(raw, url);
        let (picture, picture_fallback) = crate::library::landscape_thumbnail_urls(&item);
        let show = item.series_id.as_deref().unwrap_or_default();
        found.push(UpcomingEpisode {
            season,
            episode,
            airs,
            picture,
            picture_fallback,
            poster: build_image_url(url, show, "Primary", None, Some(600), Some(90)),
            title: item.title,
            overview: item.overview,
        });
    }
    found.sort_by_key(|e| (e.season, e.episode));
    found
}

/// Whether `episodes` has it.
fn is_among(episode: &UpcomingEpisode, episodes: &[MediaItem]) -> bool {
    let number = (Some(episode.season), Some(episode.episode));
    let mut numbers = episodes.iter().map(|m| (m.season_number, m.episode_number));
    numbers.any(|n| n == number)
}

/// Forget those that turned out to be on a server.
pub fn drop_loaded(upcoming: &mut Vec<UpcomingEpisode>, loaded: &[MediaItem]) {
    upcoming.retain(|e| !is_among(e, loaded));
}

/// The number of a season that [`shown`] added, from its key.
pub fn unreleased_season(key: &str) -> Option<i32> {
    key.strip_prefix(SEASON_KEY)?.parse().ok()
}

/// Whether something of `season` is still to come.
pub(crate) fn has_season(upcoming: &[UpcomingEpisode], season: i32) -> bool {
    let today = today();
    upcoming
        .iter()
        .any(|e| e.season == season && e.airs >= today)
}

/// What a show's page shows of the episodes to come.
#[derive(Debug, Clone, Default)]
pub struct Shown {
    /// The show's seasons, and among them those that have nothing on a server yet. Only for
    /// showing: see [`unreleased_season`].
    pub seasons: Vec<SeasonItem>,
    /// The key of the season the page is on.
    pub season: Option<String>,
    /// The episode that comes out next, and the key of its season.
    pub next: Option<(UpcomingEpisode, String)>,
    /// Those of the season the page is on.
    pub episodes: Vec<UpcomingEpisode>,
}

/// Work out what to show now. An episode counts as unreleased up to and including the day it airs.
/// The day after it is an episode the server doesn't have, like any other.
///
/// `seasons` are those on the servers, `selected` is the key of the one the page is on, and
/// `loaded` are its episodes.
pub fn shown(
    upcoming: &[UpcomingEpisode],
    seasons: &[SeasonItem],
    selected: Option<&str>,
    loaded: &[MediaItem],
) -> Shown {
    shown_on(today(), upcoming, seasons, selected, loaded)
}

fn shown_on(
    today: NaiveDate,
    upcoming: &[UpcomingEpisode],
    seasons: &[SeasonItem],
    selected: Option<&str>,
    loaded: &[MediaItem],
) -> Shown {
    let coming: Vec<_> = upcoming
        .iter()
        .filter(|e| e.airs >= today && !is_among(e, loaded))
        .collect();
    let mut all = seasons.to_vec();
    // Specials that are all there is to come go last.
    let usual = coming.iter().filter(|e| e.season != 0);
    let specials = coming.iter().filter(|e| e.season == 0);
    for episode in usual.chain(specials) {
        if !all.iter().any(|s| s.season_number == episode.season) {
            all.insert(place_of(&all, episode.season), season_of(episode));
        }
    }
    let season = match selected {
        Some(key) => all.iter().find(|s| s.contains_key(key)),
        None => all.first(),
    };
    let of_season = |e: &&&UpcomingEpisode| season.is_some_and(|s| s.season_number == e.season);
    let next = coming
        .iter()
        .min_by_key(|e| (e.season == 0, e.airs, e.season, e.episode));
    Shown {
        next: next.and_then(|e| {
            let season = all.iter().find(|s| s.season_number == e.season)?;
            Some(((*e).clone(), season.key()))
        }),
        episodes: coming
            .iter()
            .filter(of_season)
            .map(|e| (*e).clone())
            .collect(),
        season: season.map(SeasonItem::key),
        seasons: all,
    }
}

/// Where season `number` goes among seasons in the server's order, which may have the specials
/// first or last.
fn place_of(seasons: &[SeasonItem], number: i32) -> usize {
    if number == 0 {
        return seasons.len();
    }
    let before = |s: &SeasonItem| (1..number).contains(&s.season_number);
    let after = |s: &SeasonItem| s.season_number > number;
    match seasons.iter().rposition(before) {
        Some(last) => last + 1,
        None => seasons.iter().position(after).unwrap_or(seasons.len()),
    }
}

fn season_of(episode: &UpcomingEpisode) -> SeasonItem {
    SeasonItem {
        origin_user_id: None,
        id: format!("{SEASON_KEY}{}", episode.season),
        name: match episode.season {
            0 => tr("Specials").to_owned(),
            n => trf("Season {}", &[&n]),
        },
        series_id: String::new(),
        series_name: None,
        season_number: episode.season,
        overview: None,
        poster_url: Some(episode.poster.clone()),
        backdrop_url: None,
        is_played: None,
        episode_count: None,
        primary_image_tag: None,
        origin_server_id: None,
        merged_origins: Vec::new(),
    }
}

/// Days from now as a server writes them, for tests that go through [`today`].
#[cfg(test)]
pub(crate) fn in_days(days: u64) -> String {
    format!("{}T00:00:00.0000000Z", today() + chrono::Days::new(days))
}

#[cfg(test)]
mod tests {
    use chrono::FixedOffset;
    use serde_json::json;

    use super::*;

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    fn raw(season: i32, episode: i32, date: &str) -> Value {
        json!({
            "Id": format!("s{season}e{episode}"), "Name": format!("Part {episode}"), "Type": "Episode",
            "SeriesId": "show", "ParentIndexNumber": season, "IndexNumber": episode,
            "PremiereDate": date, "LocationType": "Virtual", "Overview": "What happens",
        })
    }

    fn coming(season: i32, episode: i32, airs: &str) -> UpcomingEpisode {
        let list = vec![raw(season, episode, &format!("{airs}T00:00:00Z"))];
        unreleased(&[("http://a".into(), list)]).remove(0)
    }

    fn season(number: i32) -> SeasonItem {
        let raw = json!({ "Id": format!("s{number}"), "Name": format!("Season {number}"), "IndexNumber": number });
        crate::normalizer::normalize_season_item(&raw, "http://a")
    }

    #[test]
    fn an_air_date_is_the_day_the_server_means() {
        let zone = |minutes: i32| FixedOffset::east_opt(minutes * 60).unwrap();
        let (utc, india, new_york) = (zone(0), zone(330), zone(-300));
        // Midnight UTC is that day, wherever the user is.
        for zone in [utc, india, new_york] {
            assert_eq!(
                air_day("2027-01-09T00:00:00.0000000Z", &zone),
                Some(day("2027-01-09"))
            );
        }
        // The server's own midnight, where the user is.
        assert_eq!(
            air_day("2027-01-08T18:30:00.0000000Z", &india),
            Some(day("2027-01-09"))
        );
        assert_eq!(
            air_day("2027-01-09T05:00:00.0000000Z", &new_york),
            Some(day("2027-01-09"))
        );
        assert_eq!(
            air_day("2027-01-08T12:00:00Z", &zone(720)),
            Some(day("2027-01-09"))
        );
        // And read from elsewhere.
        assert_eq!(
            air_day("2027-01-08T18:30:00Z", &new_york),
            Some(day("2027-01-09"))
        );
        assert_eq!(
            air_day("2027-01-09T05:00:00Z", &india),
            Some(day("2027-01-09"))
        );
        assert_eq!(
            air_day("2027-01-08T12:00:00Z", &utc),
            Some(day("2027-01-09"))
        );
        // With an offset it is the same moment.
        assert_eq!(
            air_day("2027-01-09T00:00:00+05:30", &utc),
            Some(day("2027-01-09"))
        );
        for unknown in ["", "soon", "2027-01-09", "0001-01-01T00:00:00.0000000Z"] {
            assert_eq!(air_day(unknown, &utc), None, "{unknown}");
        }
    }

    #[test]
    fn only_dated_and_numbered_episodes_without_a_file_are_unreleased() {
        let date = "2027-01-09T00:00:00Z";
        let mut undated = raw(1, 5, date);
        undated.as_object_mut().unwrap().remove("PremiereDate");
        let mut unnumbered = raw(1, 6, date);
        unnumbered.as_object_mut().unwrap().remove("IndexNumber");
        let mut double = raw(1, 3, date);
        double["LocationType"] = json!("FileSystem");
        double["IndexNumberEnd"] = json!(4);
        let a = vec![
            raw(2, 1, date),
            raw(1, 4, date),
            undated,
            unnumbered,
            raw(1, 7, date),
        ];
        // The other server has the double episode, and another name for the last one.
        let mut other = raw(1, 7, date);
        other["Name"] = json!("Other");
        let found = unreleased(&[
            ("http://a".into(), a),
            ("http://b".into(), vec![double, other]),
        ]);
        let numbers: Vec<_> = found.iter().map(|e| e.number()).collect();
        assert_eq!(numbers, ["S01E07", "S02E01"]);
        assert_eq!(
            (&*found[0].title, &*found[0].overview),
            ("Part 7", "What happens")
        );
        assert!(
            found[0].picture.starts_with("http://a/Items/show/"),
            "{}",
            found[0].picture
        );
    }

    #[test]
    fn an_episode_is_coming_until_the_day_it_airs_is_over() {
        let upcoming = [coming(1, 3, "2027-01-09"), coming(1, 4, "2027-01-16")];
        let seasons = [season(1)];
        let on = |today: &str| {
            let shown = shown_on(day(today), &upcoming, &seasons, None, &[]);
            let line = shown
                .next
                .map(|(e, _)| (e.number(), e.headline_from(day(today))));
            (shown.episodes.len(), line)
        };
        let line = |number: &str, text: &str| Some((number.to_owned(), text.to_owned()));
        assert_eq!(
            on("2027-01-07"),
            (2, line("S01E03", "Next episode airs on 9 January 2027"))
        );
        assert_eq!(
            on("2027-01-08"),
            (2, line("S01E03", "Next episode airs tomorrow"))
        );
        assert_eq!(
            on("2027-01-09"),
            (2, line("S01E03", "Next episode airs today"))
        );
        assert_eq!(
            on("2027-01-10"),
            (1, line("S01E04", "Next episode airs on 16 January 2027"))
        );
        assert_eq!(on("2027-01-17"), (0, None));
        assert_eq!(upcoming[0].day_from(day("2027-01-09")), "Today");
        assert_eq!(upcoming[0].day_from(day("2027-01-08")), "Tomorrow");
        assert_eq!(upcoming[0].day_from(day("2027-01-01")), "9 January 2027");
    }

    #[test]
    fn a_season_with_nothing_on_a_server_is_shown_in_its_place() {
        let today = day("2027-01-01");
        let upcoming = [
            coming(0, 9, "2027-01-02"),
            coming(2, 1, "2027-02-01"),
            coming(4, 1, "2028-01-01"),
        ];
        let order = |real: &[i32]| {
            let real: Vec<_> = real.iter().map(|n| season(*n)).collect();
            let shown = shown_on(today, &upcoming, &real, None, &[]);
            shown
                .seasons
                .iter()
                .map(|s| s.season_number)
                .collect::<Vec<_>>()
        };
        assert_eq!(order(&[0, 1, 3]), [0, 1, 2, 3, 4]);
        assert_eq!(order(&[1, 3, 0]), [1, 2, 3, 4, 0]);
        assert_eq!(order(&[3]), [2, 3, 4, 0]);
        assert_eq!(order(&[]), [2, 4, 0]);

        let real = [season(1)];
        let shown = shown_on(today, &upcoming, &real, Some("unreleased::2"), &[]);
        assert_eq!(shown.season.as_deref(), Some("unreleased::2"));
        assert_eq!(shown.episodes.len(), 1);
        // A special isn't what someone waits for when there is a real episode to come.
        let (next, of) = shown.next.unwrap();
        assert_eq!(
            (next.number().as_str(), of.as_str()),
            ("S02E01", "unreleased::2")
        );
        let names: Vec<_> = shown
            .seasons
            .iter()
            .map(|s| (s.name.as_str(), s.is_played))
            .collect();
        assert_eq!(names[1..3], [("Season 2", None), ("Season 4", None)]);
        assert_eq!(unreleased_season("unreleased::2"), Some(2));
        assert_eq!(unreleased_season(&real[0].key()), None);
        // Once it is over nothing else is taken for it.
        let later = shown_on(
            day("2027-02-02"),
            &upcoming,
            &real,
            Some("unreleased::2"),
            &[],
        );
        assert_eq!((later.season, later.episodes.len()), (None, 0));
    }

    #[test]
    fn an_episode_that_is_loaded_is_not_coming() {
        let upcoming = [coming(1, 3, "2027-01-09"), coming(1, 4, "2027-01-16")];
        let mut file = raw(1, 3, "2027-01-09T00:00:00Z");
        file["LocationType"] = json!("FileSystem");
        let loaded = [normalize_jellyfin_item(&file, "http://a")];
        let shown = shown_on(
            day("2027-01-01"),
            &upcoming,
            &[season(1)],
            Some("s1"),
            &loaded,
        );
        let left: Vec<_> = shown.episodes.iter().map(|e| e.episode).collect();
        assert_eq!((left, shown.next.unwrap().0.episode), (vec![4], 4));
    }
}

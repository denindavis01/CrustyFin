//! Which card a Home row shows for a title, and taking cards off a row and putting them back.

use crate::{federation, i18n::tr, models::MediaItem};

/// A Home row a title can be taken off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeRow {
    ContinueWatching,
    NextUp,
}

impl HomeRow {
    pub fn name(self) -> &'static str {
        match self {
            Self::ContinueWatching => tr("Continue Watching"),
            Self::NextUp => tr("Next Up"),
        }
    }
}

/// The shows `item` belongs to, as (server, show id): a show's own copies, or an episode's shows.
pub fn shows_of(item: &MediaItem) -> Vec<(String, String)> {
    let is_show = item
        .media_type
        .as_deref()
        .is_some_and(|t| t.eq_ignore_ascii_case("Series"));
    federation::item_origins(item)
        .into_iter()
        .filter_map(|o| {
            let show = if is_show {
                Some(o.item_id)
            } else {
                o.series_id
            }?;
            Some((o.server_id, show)).filter(|(_, s)| !s.is_empty())
        })
        .collect()
}

/// How a toast names a Continue Watching title: an episode by its show and number.
pub fn row_title(item: &MediaItem) -> String {
    match (
        item.series_title.as_deref(),
        item.season_number,
        item.episode_number,
    ) {
        (Some(show), Some(s), Some(e)) if !show.trim().is_empty() => {
            format!("{show} S{s:02}E{e:02}")
        }
        _ => item.title.clone(),
    }
}

pub fn show_title(card: &MediaItem) -> String {
    card.series_title
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| card.title.clone())
}

/// Choose a 16:9 landscape thumbnail URI and fallback URI for horizontal card strips.
///
/// Episodes without their own `Thumb` or `Primary` still may receive `thumb_url = Some(poster_url)`
/// (the series vertical poster) from normalization; prefer `backdrop_url` when available so
/// landscape cards avoid cropping a vertical series poster.
pub fn landscape_thumbnail_urls(item: &MediaItem) -> (String, String) {
    let primary_thumb = item.thumb_url.as_deref().map(str::trim).filter(|u| {
        !u.is_empty() && (*u != item.poster_url.trim() || item.backdrop_url.trim().is_empty())
    });
    let primary = primary_thumb
        .or_else(|| {
            let bd = item.backdrop_url.trim();
            (!bd.is_empty()).then_some(bd)
        })
        .unwrap_or_else(|| item.poster_url.trim())
        .to_string();
    let fallback = if !item.poster_url.trim().is_empty() {
        item.poster_url.clone()
    } else {
        item.backdrop_url.clone()
    };
    (primary, fallback)
}

/// Remove the cards `pick` chooses, noting where each was.
pub fn take_where(
    list: &mut Vec<MediaItem>,
    pick: impl Fn(&MediaItem) -> bool,
) -> Vec<(usize, MediaItem)> {
    let mut taken = Vec::new();
    let mut i = 0;
    list.retain(|m| {
        let keep = !pick(m);
        if !keep {
            taken.push((i, m.clone()));
        }
        i += 1;
        keep
    });
    taken
}

/// Put cards back where they were, first to last, skipping any the list has again by now.
pub fn restore(list: &mut Vec<MediaItem>, cards: Vec<(usize, MediaItem)>) {
    for (i, card) in cards {
        if !list.iter().any(|m| m.same_card(&card)) {
            list.insert(i.min(list.len()), card);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::normalizer::normalize_jellyfin_item;

    fn item(server: &str, id: &str, kind: &str, series: Option<&str>) -> MediaItem {
        let mut m = normalize_jellyfin_item(
            &serde_json::json!({ "Id": id, "Name": id, "Type": kind, "SeriesId": series }),
            "http://jf",
        );
        m.origin_server_id = Some(server.into());
        m.origin_user_id = Some("me".into());
        m
    }

    fn ids(list: &[MediaItem]) -> Vec<&str> {
        list.iter().map(|m| m.id.as_str()).collect()
    }

    #[test]
    fn taken_cards_go_back_where_they_were_once() {
        let mut row: Vec<_> = ["a", "b", "c", "d"]
            .iter()
            .map(|id| item("home", id, "Movie", None))
            .collect();
        let taken = take_where(&mut row, |m| m.id == "b" || m.id == "d");
        assert_eq!(ids(&row), ["a", "c"]);
        // A reload brought "d" back meanwhile: it isn't doubled.
        row.push(item("home", "d", "Movie", None));
        restore(&mut row, taken);
        assert_eq!(ids(&row), ["a", "b", "c", "d"]);
    }

    #[test]
    fn a_show_and_its_episodes_share_a_next_up_card_on_their_own_server_only() {
        let show = item("home", "bob", "Series", None);
        let episode = item("home", "bob-e3", "Episode", Some("bob"));
        let elsewhere = item("away", "bob-e3", "Episode", Some("bob"));
        let movie = item("home", "heat", "Movie", None);
        assert_eq!(shows_of(&show), [("home".to_string(), "bob".to_string())]);
        assert_eq!(shows_of(&episode), shows_of(&show));
        assert_ne!(shows_of(&elsewhere), shows_of(&show));
        assert!(shows_of(&movie).is_empty());
    }

    #[test]
    fn toasts_name_an_episode_by_its_show() {
        let mut ep = item("home", "e1", "Episode", Some("bob"));
        ep.title = "Currahee".into();
        ep.series_title = Some("Band of Brothers".into());
        ep.season_number = Some(1);
        ep.episode_number = Some(1);
        assert_eq!(row_title(&ep), "Band of Brothers S01E01");
        assert_eq!(show_title(&ep), "Band of Brothers");
        let film = item("home", "heat", "Movie", None);
        assert_eq!(row_title(&film), film.title);
    }
}

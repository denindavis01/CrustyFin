//! Quick search over the loaded lists.

use std::collections::HashSet;

use crate::{federation, models::MediaItem};

/// The first `limit` items of `sources` whose title, genre or album artist contains `query`.
/// An empty query matches everything.
pub fn search_items<'a>(
    sources: impl IntoIterator<Item = &'a MediaItem>,
    query: &str,
    limit: usize,
) -> Vec<MediaItem> {
    let q = query.trim().to_lowercase();
    let mut seen = HashSet::new();
    let mut results = Vec::new();
    for item in sources {
        // A title shows once: the same item in several lists, or another server's copy of
        // a title already listed.
        let copies: Vec<(String, String)> = federation::item_origins(item)
            .into_iter()
            .map(|o| (o.server_id, o.item_id))
            .collect();
        if copies.iter().any(|c| seen.contains(c)) {
            continue;
        }
        seen.extend(copies);
        if q.is_empty()
            || item.title.to_lowercase().contains(&q)
            || item.genres.iter().any(|g| g.to_lowercase().contains(&q))
            || item
                .album_artist
                .as_deref()
                .map(|a| a.to_lowercase().contains(&q))
                .unwrap_or(false)
        {
            results.push(item.clone());
            if results.len() >= limit {
                break;
            }
        }
    }
    results
}

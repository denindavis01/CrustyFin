//! Home as a server last returned it, kept on the device so that the next launch has something to
//! show before the server answers.

use serde::{Deserialize, Serialize};

use super::pool::MemberSnapshot;
use crate::federation::{self, OriginTag};
use crate::models::{LibraryView, MediaItem};

/// One server's part of Home. The full libraries aren't in it: they are large, and wait for the
/// server.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SavedHome {
    views: Vec<LibraryView>,
    continue_watching: Vec<MediaItem>,
    next_up: Vec<MediaItem>,
    recent: Vec<MediaItem>,
    recent_movies: Vec<MediaItem>,
    recent_shows: Vec<MediaItem>,
    recent_libraries: Vec<(String, Vec<MediaItem>)>,
    /// The next launch's spotlight, in its order.
    spotlight: Vec<MediaItem>,
}

impl SavedHome {
    pub fn of(snapshot: &MemberSnapshot, spotlight: Vec<MediaItem>) -> Self {
        Self {
            views: snapshot.views.clone(),
            continue_watching: snapshot.continue_watching.clone(),
            next_up: snapshot.next_up.clone(),
            recent: snapshot.recent.clone(),
            recent_movies: snapshot.recent_movies.clone(),
            recent_shows: snapshot.recent_shows.clone(),
            recent_libraries: snapshot.recent_libraries.clone(),
            spotlight,
        }
    }

    /// The Home rows, not [live](MemberSnapshot::is_live) yet, and the spotlight.
    /// They are tagged anew, as the server may have been renamed.
    pub fn into_snapshot(mut self, tag: &OriginTag) -> (MemberSnapshot, Vec<MediaItem>) {
        federation::tag_views(&mut self.views, tag);
        for items in [
            &mut self.continue_watching,
            &mut self.next_up,
            &mut self.recent,
            &mut self.recent_movies,
            &mut self.recent_shows,
            &mut self.spotlight,
        ]
        .into_iter()
        .chain(self.recent_libraries.iter_mut().map(|(_, items)| items))
        {
            federation::tag_items(items, tag);
        }
        let snapshot = MemberSnapshot {
            views: self.views,
            continue_watching: self.continue_watching,
            next_up: self.next_up,
            recent: self.recent,
            recent_movies: self.recent_movies,
            recent_shows: self.recent_shows,
            recent_libraries: self.recent_libraries,
            ..MemberSnapshot::empty(tag)
        };
        (snapshot, self.spotlight)
    }
}

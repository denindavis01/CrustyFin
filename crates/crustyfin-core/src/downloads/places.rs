//! Where downloaded titles are, for as long as their server can't say. What plays here is noted
//! at once, and what the server says counts whenever it has heard all of that.

use std::collections::HashMap;

use anyhow::Result;
use rusqlite::{OptionalExtension as _, params};

use super::{Account, Downloads};
use crate::cache::CacheManager;
use crate::jellyfin::{ItemMarks, JellyfinService};
use crate::library::TICKS_PER_SECOND;
use crate::models::JellyfinSession;

pub(super) const TABLES: &str = "
    CREATE TABLE IF NOT EXISTS download_places (
        server_id TEXT NOT NULL,
        user_id TEXT NOT NULL,
        item_id TEXT NOT NULL,
        position_secs INTEGER NOT NULL,
        watched INTEGER NOT NULL,
        marks TEXT,
        PRIMARY KEY (server_id, user_id, item_id)
    );";

/// So many titles are asked about at once. Their ids are in the address.
const ASKED_AT_ONCE: usize = 40;

#[derive(Debug, Clone, Default)]
pub(crate) struct Place {
    pub position_secs: i64,
    pub watched: bool,
    /// What the server had when it was last seen.
    pub marks: Option<ItemMarks>,
}

impl Place {
    fn of(marks: &ItemMarks) -> Self {
        Self {
            position_secs: marks.playback_position_ticks / TICKS_PER_SECOND,
            watched: marks.played,
            marks: Some(marks.clone()),
        }
    }
}

impl CacheManager {
    pub(super) fn place(&self, account: &Account, item_id: &str) -> Result<Option<Place>> {
        let conn = self.db_lock();
        let found = conn.query_row(
            "SELECT position_secs, watched, marks FROM download_places
             WHERE server_id = ?1 AND user_id = ?2 AND item_id = ?3",
            [&account.server_id, &account.user_id, item_id],
            |row| {
                let marks: Option<String> = row.get(2)?;
                Ok(Place {
                    position_secs: row.get(0)?,
                    watched: row.get(1)?,
                    marks: marks.and_then(|m| serde_json::from_str(&m).ok()),
                })
            },
        );
        Ok(found.optional()?)
    }

    pub(crate) fn is_downloaded(&self, server: &str, user: &str, item: &str) -> bool {
        let sql = "SELECT EXISTS (SELECT 1 FROM downloads
                   WHERE server_id = ?1 AND user_id = ?2 AND item_id = ?3)";
        let found = self
            .db_lock()
            .query_row(sql, [server, user, item], |r| r.get(0));
        found.unwrap_or(false)
    }

    fn is_untold(&self, account: &Account, item: &str) -> bool {
        let sql = "SELECT EXISTS (SELECT 1 FROM progress
                   WHERE server_id = ?1 AND user_id = ?2 AND item_id = ?3)";
        let title = [&account.server_id, &account.user_id, item];
        let found = self.db_lock().query_row(sql, title, |r| r.get(0));
        found.unwrap_or(true)
    }

    /// Something happened to a title on this device. Only downloaded ones are kept.
    pub(crate) fn note_place(
        &self,
        (server, user, item): (&str, &str, &str),
        position_secs: i64,
        watched: bool,
    ) -> Result<()> {
        self.db_lock().execute(
            "INSERT INTO download_places (server_id, user_id, item_id, position_secs, watched)
             SELECT ?1, ?2, ?3, ?4, ?5 WHERE EXISTS (SELECT 1 FROM downloads
                 WHERE server_id = ?1 AND user_id = ?2 AND item_id = ?3)
             ON CONFLICT DO UPDATE SET
                 position_secs = excluded.position_secs, watched = excluded.watched",
            params![server, user, item, position_secs, watched],
        )?;
        Ok(())
    }

    /// The server says how it is. That doesn't count while it hasn't heard everything.
    pub(crate) fn note_marks(
        &self,
        (server, user, item): (&str, &str, &str),
        marks: &ItemMarks,
    ) -> Result<bool> {
        let place = Place::of(marks);
        let changed = self.db_lock().execute(
            "INSERT INTO download_places (server_id, user_id, item_id, position_secs, watched, marks)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6 WHERE EXISTS (SELECT 1 FROM downloads
                 WHERE server_id = ?1 AND user_id = ?2 AND item_id = ?3)
             AND NOT EXISTS (SELECT 1 FROM progress
                 WHERE server_id = ?1 AND user_id = ?2 AND item_id = ?3)
             ON CONFLICT DO UPDATE SET position_secs = excluded.position_secs,
                 watched = excluded.watched, marks = excluded.marks",
            params![
                server,
                user,
                item,
                place.position_secs,
                place.watched,
                serde_json::to_string(marks)?
            ],
        )?;
        Ok(changed > 0)
    }

    /// Forget the places of titles that aren't downloaded any more.
    pub(super) fn drop_old_places(&self) -> Result<()> {
        self.db_lock().execute(
            "DELETE FROM download_places AS p WHERE NOT EXISTS (SELECT 1 FROM downloads d
                 WHERE d.server_id = p.server_id AND d.user_id = p.user_id
                 AND d.item_id = p.item_id)",
            [],
        )?;
        Ok(())
    }
}

impl Downloads {
    /// Ask the server where its downloaded titles are by now, so that this is known when it is
    /// out of reach. `session` is the one of `account`.
    pub async fn look_again(&self, session: &JellyfinSession, account: &Account) -> Result<()> {
        let mut ids: Vec<_> = self.list(account).into_iter().map(|d| d.item_id).collect();
        ids.sort();
        ids.dedup();
        // The server is being told about these, and what it says now would be old by then.
        ids.retain(|id| !self.0.cache.is_untold(account, id));
        for ids in ids.chunks(ASKED_AT_ONCE) {
            let there = self.0.jf.marks_of(session, ids).await?;
            for (item, marks) in there {
                let title = (&*account.server_id, &*account.user_id, &*item);
                self.0.cache.note_marks(title, &marks)?;
            }
        }
        if !ids.is_empty() {
            self.tell();
        }
        Ok(())
    }

    /// What the server had about a title when it was last seen.
    pub fn marks(&self, account: &Account, item_id: &str) -> Option<ItemMarks> {
        self.0.cache.place(account, item_id).ok()??.marks
    }
}

impl JellyfinService {
    /// Like [`Self::item_marks`] for several titles. Those the server doesn't have are left out.
    async fn marks_of(
        &self,
        session: &JellyfinSession,
        ids: &[String],
    ) -> Result<HashMap<String, ItemMarks>> {
        let raw = self
            .items_by_id(&session.server_url, &session.user_id, ids, &session.token)
            .await?;
        let marks = raw.iter().filter_map(|item| {
            let id = item["Id"].as_str()?.to_owned();
            Some((id, serde_json::from_value(item["UserData"].clone()).ok()?))
        });
        Ok(marks.collect())
    }
}

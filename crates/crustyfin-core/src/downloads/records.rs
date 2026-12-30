//! The downloads as the database has them.

use anyhow::Result;
use rusqlite::{OptionalExtension as _, Row, params};

use super::transfer::Mark;
use super::{Account, Change, Download, Kind, Reason, SavedTitle, State};
use crate::cache::CacheManager;

/// `kind` and `variant` leave room for music and for converted, smaller files.
pub(crate) const TABLES: &str = "
    CREATE TABLE IF NOT EXISTS downloads (
        id TEXT PRIMARY KEY,
        server_id TEXT NOT NULL,
        user_id TEXT NOT NULL,
        item_id TEXT NOT NULL,
        source_id TEXT NOT NULL,
        kind TEXT NOT NULL,
        variant TEXT NOT NULL DEFAULT 'original',
        state TEXT NOT NULL,
        reason TEXT,
        place INTEGER NOT NULL,
        root TEXT NOT NULL,
        folder TEXT NOT NULL,
        file TEXT NOT NULL,
        committed INTEGER NOT NULL DEFAULT 0,
        size INTEGER,
        last_modified TEXT,
        source_tag TEXT,
        finished INTEGER,
        title TEXT NOT NULL,
        stage TEXT NOT NULL DEFAULT '',
        changed TEXT,
        UNIQUE (server_id, user_id, source_id, variant, stage)
    );";

/// The `stage` of a file that will take another one's place once it is whole. What it replaced
/// then has `replaced:` with its id until its files are gone. All others have none.
const UPDATE: &str = "update";

const COLUMNS: &str = "id, server_id, user_id, item_id, source_id, kind, state, reason, root, \
                       folder, file, committed, size, last_modified, source_tag, finished, title, \
                       stage, changed";

/// The names in the database are the ones serde gives.
fn to_text<T: serde::Serialize>(value: &T) -> Result<String> {
    Ok(serde_json::to_string(value)?)
}

fn from_text<T: serde::de::DeserializeOwned>(row: &Row<'_>, column: usize) -> rusqlite::Result<T> {
    let text: String = row.get(column)?;
    serde_json::from_str(&text).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, err.into())
    })
}

fn number(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<u64>> {
    let n: Option<i64> = row.get(column)?;
    Ok(n.map(|n| u64::try_from(n).unwrap_or(0)))
}

fn read(row: &Row<'_>) -> rusqlite::Result<Download> {
    let reason: Option<String> = row.get(7)?;
    let root: String = row.get(8)?;
    let stage: String = row.get(17)?;
    let changed: Option<String> = row.get(18)?;
    Ok(Download {
        id: row.get(0)?,
        account: Account {
            server_id: row.get(1)?,
            user_id: row.get(2)?,
        },
        item_id: row.get(3)?,
        source_id: row.get(4)?,
        kind: from_text(row, 5)?,
        state: from_text(row, 6)?,
        reason: reason.and_then(|r| serde_json::from_str(&r).ok()),
        root: root.into(),
        folder: row.get(9)?,
        file: row.get(10)?,
        mark: Mark {
            committed: number(row, 11)?.unwrap_or(0),
            total: number(row, 12)?,
            last_modified: row.get(13)?,
        },
        source_tag: row.get(14)?,
        finished: row.get(15)?,
        title: from_text(row, 16)?,
        is_update: stage == UPDATE,
        changed: changed.and_then(|c| serde_json::from_str(&c).ok()),
    })
}

/// Say where the title is by now.
fn with_place(cache: &CacheManager, mut download: Download) -> Result<Download> {
    if let Some(place) = cache.place(&download.account, &download.item_id)? {
        download.title.item.playback_position_seconds = Some(place.position_secs);
        download.title.item.is_played = Some(place.watched);
        let last_played = place.marks.and_then(|m| m.last_played());
        download.title.item.set_last_played(last_played);
    }
    Ok(download)
}

impl CacheManager {
    /// Adds a download at the end of the queue, unless that file is there already.
    pub(super) fn add_download(&self, d: &Download) -> Result<bool> {
        let added = self.db_lock().execute(
            "INSERT INTO downloads (id, server_id, user_id, item_id, source_id, kind, state, reason,
                 root, folder, file, committed, size, last_modified, source_tag, finished, title, stage, place)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18,
                 (SELECT COALESCE(MAX(place), 0) + 1 FROM downloads)
             WHERE true
             ON CONFLICT DO NOTHING",
            params![
                d.id,
                d.account.server_id,
                d.account.user_id,
                d.item_id,
                d.source_id,
                to_text::<Kind>(&d.kind)?,
                to_text::<State>(&d.state)?,
                d.reason.as_ref().map(to_text::<Reason>).transpose()?,
                d.root.to_string_lossy(),
                d.folder,
                d.file,
                d.mark.committed as i64,
                d.mark.total.map(|n| n as i64),
                d.mark.last_modified,
                d.source_tag,
                d.finished,
                to_text::<SavedTitle>(&d.title)?,
                if d.is_update { UPDATE } else { "" },
            ],
        )?;
        Ok(added == 1)
    }

    /// Every account's downloads, in the order of the queue. One that can't be read is left out.
    pub(super) fn all_downloads(&self) -> Result<Vec<Download>> {
        let found: Vec<Download> = {
            let conn = self.db_lock();
            let sql =
                format!("SELECT {COLUMNS} FROM downloads WHERE stage IN ('', ?1) ORDER BY place");
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([UPDATE], read)?;
            rows.filter_map(|row| {
                row.inspect_err(|err| log::warn!("A download can't be read: {err}"))
                    .ok()
            })
            .collect()
        };
        found.into_iter().map(|d| with_place(self, d)).collect()
    }

    pub(super) fn download(&self, id: &str) -> Result<Option<Download>> {
        let sql = format!("SELECT {COLUMNS} FROM downloads WHERE id = ?1");
        let found = self.db_lock().query_row(&sql, [id], read).optional()?;
        found.map(|d| with_place(self, d)).transpose()
    }

    /// Whether there is any, readable or not.
    pub(super) fn has_downloads(&self) -> Result<bool> {
        let sql = "SELECT EXISTS (SELECT 1 FROM downloads)";
        Ok(self.db_lock().query_row(sql, [], |row| row.get(0))?)
    }

    /// Change the state, if it is one of `from` until now. What the download itself has to say
    /// so never undoes what someone just asked for.
    pub(super) fn set_download_state(
        &self,
        id: &str,
        from: &[State],
        to: State,
        reason: Option<Reason>,
    ) -> Result<bool> {
        let from: Vec<_> = from.iter().map(to_text).collect::<Result<_>>()?;
        let reason = reason.as_ref().map(to_text).transpose()?;
        let to = to_text(&to)?;
        let conn = self.db_lock();
        let mut changed = false;
        for from in from {
            changed |= conn.execute(
                "UPDATE downloads SET state = ?1, reason = ?2 WHERE id = ?3 AND state = ?4",
                params![to, reason, id, from],
            )? > 0;
            if changed {
                break;
            }
        }
        Ok(changed)
    }

    /// What ran when the app ended goes on.
    pub(super) fn requeue_running_downloads(&self) -> Result<()> {
        self.db_lock().execute(
            "UPDATE downloads SET state = ?1 WHERE state = ?2",
            [to_text(&State::Queued)?, to_text(&State::Running)?],
        )?;
        Ok(())
    }

    pub(super) fn note_download(&self, id: &str, mark: &Mark) -> Result<()> {
        self.db_lock().execute(
            "UPDATE downloads SET committed = ?1, size = ?2, last_modified = ?3 WHERE id = ?4",
            params![
                mark.committed as i64,
                mark.total.map(|n| n as i64),
                mark.last_modified,
                id
            ],
        )?;
        Ok(())
    }

    /// Keep what the server told about the title and which file it has.
    pub(super) fn describe_download(&self, d: &Download) -> Result<()> {
        self.db_lock().execute(
            "UPDATE downloads SET title = ?1, source_tag = ?2, file = ?3 WHERE id = ?4",
            params![to_text(&d.title)?, d.source_tag, d.file, d.id],
        )?;
        Ok(())
    }

    /// The file is whole. One that is an update takes the place of the file before it, whose
    /// files are left to [`Self::replaced_downloads`].
    pub(super) fn finish_download(&self, id: &str, at: i64) -> Result<bool> {
        let mut conn = self.db_lock();
        let all = conn.transaction()?;
        all.execute(
            "UPDATE downloads SET stage = 'replaced:' || id
             WHERE stage = '' AND EXISTS (SELECT 1 FROM downloads AS new
                 WHERE new.id = ?1 AND new.stage = ?2 AND new.server_id = downloads.server_id
                 AND new.user_id = downloads.user_id AND new.source_id = downloads.source_id
                 AND new.variant = downloads.variant)",
            [id, UPDATE],
        )?;
        let changed = all.execute(
            "UPDATE downloads SET state = ?1, reason = NULL, finished = ?2, stage = '',
             changed = NULL WHERE id = ?3",
            params![to_text(&State::Done)?, at, id],
        )?;
        all.commit()?;
        Ok(changed > 0)
    }

    /// Those that a newer file took the place of, and that still have files.
    pub(super) fn replaced_downloads(&self) -> Result<Vec<Download>> {
        let conn = self.db_lock();
        let sql = format!("SELECT {COLUMNS} FROM downloads WHERE stage LIKE 'replaced:%'");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], read)?;
        Ok(rows.filter_map(|row| row.ok()).collect())
    }

    /// Note how a finished download compares with what its server has now. Returns whether that
    /// is news.
    pub(super) fn note_change(&self, id: &str, changed: Option<Change>) -> Result<bool> {
        let changed = changed.as_ref().map(to_text).transpose()?;
        let noted = self.db_lock().execute(
            "UPDATE downloads SET changed = ?1 WHERE id = ?2 AND changed IS NOT ?1",
            params![changed, id],
        )?;
        Ok(noted > 0)
    }

    /// An update of a file that is deleted goes on as an ordinary download.
    pub(super) fn delete_download(&self, id: &str) -> Result<()> {
        let mut conn = self.db_lock();
        let all = conn.transaction()?;
        all.execute("DELETE FROM downloads WHERE id = ?1", [id])?;
        all.execute(
            "UPDATE downloads SET stage = '' WHERE stage = ?1 AND NOT EXISTS (
                 SELECT 1 FROM downloads AS old
                 WHERE old.stage = '' AND old.server_id = downloads.server_id
                 AND old.user_id = downloads.user_id AND old.source_id = downloads.source_id
                 AND old.variant = downloads.variant)",
            [UPDATE],
        )?;
        all.commit()?;
        Ok(())
    }
}

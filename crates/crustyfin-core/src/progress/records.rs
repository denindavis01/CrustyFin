//! What waits for a server, as the database has it.

use anyhow::Result;
use rusqlite::params;

use super::{Left, Note};
use crate::cache::CacheManager;

pub(crate) const TABLES: &str = "
    CREATE TABLE IF NOT EXISTS progress (
        server_id TEXT NOT NULL,
        user_id TEXT NOT NULL,
        item_id TEXT NOT NULL,
        note TEXT NOT NULL,
        PRIMARY KEY (server_id, user_id, item_id)
    );";

/// Where 1.0.1 and earlier on Android kept where titles were left.
const OLD_KEY: &str = "unfinished_playbacks";

#[derive(serde::Deserialize)]
struct OldNote {
    server_id: String,
    user_id: String,
    item_id: String,
    source_id: String,
    play_session_id: String,
    position_secs: f64,
    duration_secs: f64,
    #[serde(default)]
    was_played: bool,
    noted: i64,
}

impl From<OldNote> for Note {
    fn from(old: OldNote) -> Self {
        let mut note = Note::about(&old.server_id, &old.user_id, &old.item_id);
        note.left = Some(Left {
            source_id: Some(old.source_id),
            play_session_id: Some(old.play_session_id),
            begun: false,
            position_secs: old.position_secs,
            duration_secs: old.duration_secs,
            was_played: old.was_played,
            at: old.noted,
        });
        note
    }
}

impl CacheManager {
    /// One that can't be read stays where it is: a later version may know it.
    pub(super) fn progress_notes(&self) -> Result<Vec<Note>> {
        let conn = self.db_lock();
        let mut stmt = conn.prepare("SELECT note FROM progress")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut notes = Vec::new();
        for row in rows {
            match serde_json::from_str(&row?) {
                Ok(note) => notes.push(note),
                Err(err) => log::warn!("Saved progress can't be read: {err}"),
            }
        }
        Ok(notes)
    }

    pub(super) fn save_progress_note(&self, note: &Note) -> Result<()> {
        self.db_lock().execute(
            "INSERT OR REPLACE INTO progress (server_id, user_id, item_id, note)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                note.server_id,
                note.user_id,
                note.item_id,
                serde_json::to_string(note)?
            ],
        )?;
        let (secs, watched) = note.place();
        let title = (&*note.server_id, &*note.user_id, &*note.item_id);
        self.note_place(title, secs, watched)
    }

    pub(super) fn delete_progress_note(&self, (server, user, item): &super::Key) -> Result<()> {
        self.db_lock().execute(
            "DELETE FROM progress WHERE server_id = ?1 AND user_id = ?2 AND item_id = ?3",
            [server, user, item],
        )?;
        Ok(())
    }

    /// Take over what an earlier version kept, once.
    pub(super) fn adopt_old_progress(&self) -> Result<()> {
        let Some(saved) = self.get_setting(OLD_KEY)? else {
            return Ok(());
        };
        match serde_json::from_str::<Vec<OldNote>>(&saved) {
            Ok(old) => {
                for note in old {
                    self.save_progress_note(&note.into())?;
                }
            }
            Err(err) => log::warn!("Where titles were left before the update is lost: {err}"),
        }
        self.delete_setting(OLD_KEY)
    }
}

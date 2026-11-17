use anyhow::Result;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedItem {
    pub id: String,
    pub name: String,
    pub media_type: String,
    pub container: String,
    pub primary_image_tag: Option<String>,
    pub playback_position_ticks: i64,
    pub run_time_ticks: i64,
    pub local_path: Option<String>,
    pub updated_at: i64,
}

pub struct CacheManager {
    db: Arc<Mutex<Connection>>,
    pub cache_dir: PathBuf,
}

impl CacheManager {
    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }
    pub fn new<P: AsRef<Path>>(cache_dir: P) -> Result<Self> {
        let dir = cache_dir.as_ref().to_path_buf();
        std::fs::create_dir_all(&dir)?;

        let db_path = dir.join("crustyfin_cache.db");
        let conn = Connection::open(&db_path)?;

        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA temp_store = MEMORY;
             PRAGMA mmap_size = 268435456;
             
             CREATE TABLE IF NOT EXISTS media_cache (
                 id TEXT PRIMARY KEY,
                 name TEXT NOT NULL,
                 media_type TEXT NOT NULL,
                 container TEXT NOT NULL,
                 primary_image_tag TEXT,
                 playback_position_ticks INTEGER NOT NULL DEFAULT 0,
                 run_time_ticks INTEGER NOT NULL DEFAULT 0,
                 local_path TEXT,
                 updated_at INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS server_profiles (
                 id TEXT PRIMARY KEY,
                 server_url TEXT NOT NULL,
                 user_id TEXT NOT NULL,
                 username TEXT NOT NULL,
                 auth_token TEXT NOT NULL,
                 is_active INTEGER NOT NULL DEFAULT 1
             );",
        )?;

        Ok(Self {
            db: Arc::new(Mutex::new(conn)),
            cache_dir: dir,
        })
    }

    pub fn insert_media(&self, item: &CachedItem) -> Result<()> {
        let conn = self.db.lock().unwrap();
        conn.execute(
            "INSERT INTO media_cache (id, name, media_type, container, primary_image_tag, playback_position_ticks, run_time_ticks, local_path, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                 name = excluded.name,
                 playback_position_ticks = excluded.playback_position_ticks,
                 local_path = excluded.local_path,
                 updated_at = excluded.updated_at;",
            params![
                item.id,
                item.name,
                item.media_type,
                item.container,
                item.primary_image_tag,
                item.playback_position_ticks,
                item.run_time_ticks,
                item.local_path,
                item.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn save_profile(
        &self,
        server_url: &str,
        user_id: &str,
        username: &str,
        auth_token: &str,
    ) -> Result<()> {
        let conn = self.db.lock().unwrap();
        conn.execute(
            "INSERT INTO server_profiles (id, server_url, user_id, username, auth_token, is_active)
             VALUES (?1, ?2, ?3, ?4, ?5, 1)
             ON CONFLICT(id) DO UPDATE SET
                 server_url = excluded.server_url,
                 username = excluded.username,
                 auth_token = excluded.auth_token,
                 is_active = 1;",
            params![user_id, server_url, user_id, username, auth_token],
        )?;
        Ok(())
    }

    pub fn delete_profile(&self, user_id: &str) -> Result<()> {
        let conn = self.db.lock().unwrap();
        conn.execute(
            "DELETE FROM server_profiles WHERE user_id = ?1",
            params![user_id],
        )?;
        Ok(())
    }

    pub fn clear_profiles(&self) -> Result<()> {
        let conn = self.db.lock().unwrap();
        conn.execute("DELETE FROM server_profiles", [])?;
        Ok(())
    }
}

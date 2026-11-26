#![allow(dead_code)]

use anyhow::Result;
use rusqlite::{params, Connection};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::models::{
    CachedItem, JellyfinServer, JellyfinSession, MpvEngineSettings, UserMediaPreferences,
};
use super::normalizer::normalize_server_url;

pub fn default_cache_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(std::env::temp_dir);
    base.join("CrustyFin")
}

pub fn profile_scoped_key(server_url: &str, user_id_or_name: &str) -> String {
    let clean = normalize_server_url(server_url).to_lowercase();
    format!("{}::{}", clean, user_id_or_name.trim())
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
                 server_name TEXT,
                 server_id TEXT,
                 primary_image_tag TEXT,
                 is_active INTEGER NOT NULL DEFAULT 1
             );

             CREATE TABLE IF NOT EXISTS saved_servers (
                 id TEXT PRIMARY KEY,
                 name TEXT NOT NULL,
                 url TEXT NOT NULL,
                 last_connected TEXT,
                 last_user_id TEXT,
                 last_username TEXT,
                 ping_ms INTEGER,
                 version TEXT
             );

             CREATE TABLE IF NOT EXISTS app_settings (
                 key TEXT PRIMARY KEY,
                 value TEXT NOT NULL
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
        server_name: Option<&str>,
        server_id: Option<&str>,
        primary_image_tag: Option<&str>,
    ) -> Result<()> {
        let clean_url = normalize_server_url(server_url);
        let scoped_id = profile_scoped_key(&clean_url, user_id);
        let conn = self.db.lock().unwrap();
        let _ = conn.execute(
            "DELETE FROM server_profiles WHERE user_id = ?1 AND lower(server_url) = lower(?2) AND id != ?3",
            params![user_id, clean_url, scoped_id],
        );
        conn.execute(
            "INSERT INTO server_profiles (id, server_url, user_id, username, auth_token, server_name, server_id, primary_image_tag, is_active)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1)
             ON CONFLICT(id) DO UPDATE SET
                 server_url = excluded.server_url,
                 username = excluded.username,
                 auth_token = excluded.auth_token,
                 server_name = excluded.server_name,
                 server_id = excluded.server_id,
                 primary_image_tag = excluded.primary_image_tag,
                 is_active = 1;",
            params![scoped_id, clean_url, user_id, username, auth_token, server_name, server_id, primary_image_tag],
        )?;
        Ok(())
    }

    pub fn get_saved_profiles(&self) -> Result<Vec<JellyfinSession>> {
        let conn = self.db.lock().unwrap();
        let mut stmt = conn.prepare("SELECT server_url, user_id, username, auth_token, server_name, server_id, primary_image_tag FROM server_profiles WHERE is_active = 1")?;
        let rows = stmt.query_map([], |row| {
            Ok(JellyfinSession {
                server_url: row.get(0)?,
                user_id: row.get(1)?,
                username: row.get(2)?,
                token: row.get(3)?,
                server_name: row.get(4)?,
                server_id: row.get(5)?,
                primary_image_tag: row.get(6)?,
            })
        })?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn delete_profile(&self, server_url: Option<&str>, user_id: &str) -> Result<()> {
        let conn = self.db.lock().unwrap();
        if let Some(url) = server_url {
            let clean = normalize_server_url(url);
            let scoped_id = profile_scoped_key(&clean, user_id);
            conn.execute(
                "DELETE FROM server_profiles WHERE id = ?1 OR (user_id = ?2 AND lower(server_url) = lower(?3))",
                params![scoped_id, user_id, clean],
            )?;
        } else {
            conn.execute(
                "DELETE FROM server_profiles WHERE user_id = ?1",
                params![user_id],
            )?;
        }
        Ok(())
    }

    pub fn clear_profiles(&self) -> Result<()> {
        let conn = self.db.lock().unwrap();
        conn.execute("DELETE FROM server_profiles", [])?;
        Ok(())
    }

    // Servers
    pub fn get_saved_servers(&self) -> Result<Vec<JellyfinServer>> {
        let conn = self.db.lock().unwrap();
        let mut stmt = conn.prepare("SELECT id, name, url, last_connected, last_user_id, last_username, ping_ms, version FROM saved_servers ORDER BY last_connected DESC")?;
        let rows = stmt.query_map([], |row| {
            Ok(JellyfinServer {
                id: row.get(0)?,
                name: row.get(1)?,
                url: row.get(2)?,
                last_connected: row.get(3)?,
                last_user_id: row.get(4)?,
                last_username: row.get(5)?,
                ping_ms: row.get(6)?,
                version: row.get(7)?,
            })
        })?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn save_server(&self, server: &JellyfinServer) -> Result<()> {
        let conn = self.db.lock().unwrap();
        conn.execute(
            "INSERT INTO saved_servers (id, name, url, last_connected, last_user_id, last_username, ping_ms, version)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
                 name = excluded.name,
                 url = excluded.url,
                 last_connected = excluded.last_connected,
                 last_user_id = excluded.last_user_id,
                 last_username = excluded.last_username,
                 ping_ms = excluded.ping_ms,
                 version = excluded.version;",
            params![
                server.id,
                server.name,
                server.url,
                server.last_connected,
                server.last_user_id,
                server.last_username,
                server.ping_ms,
                server.version,
            ],
        )?;
        Ok(())
    }

    pub fn remove_server(&self, server_id_or_url: &str) -> Result<()> {
        let conn = self.db.lock().unwrap();
        conn.execute(
            "DELETE FROM saved_servers WHERE id = ?1 OR url = ?1",
            params![server_id_or_url],
        )?;
        Ok(())
    }

    // App Settings
    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        let conn = self.db.lock().unwrap();
        let mut stmt = conn.prepare("SELECT value FROM app_settings WHERE key = ?1")?;
        let mut rows = stmt.query(params![key])?;
        if let Some(row) = rows.next()? {
            let val: String = row.get(0)?;
            Ok(Some(val))
        } else {
            Ok(None)
        }
    }

    pub fn set_setting(&self, key: &str, val: &str) -> Result<()> {
        let conn = self.db.lock().unwrap();
        conn.execute(
            "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value;",
            params![key, val],
        )?;
        Ok(())
    }

    pub fn delete_setting(&self, key: &str) -> Result<()> {
        let conn = self.db.lock().unwrap();
        conn.execute("DELETE FROM app_settings WHERE key = ?1", params![key])?;
        Ok(())
    }

    pub fn get_active_session(&self) -> Option<JellyfinSession> {
        let raw = self.get_setting("active_session").ok().flatten()?;
        serde_json::from_str::<JellyfinSession>(&raw).ok()
    }

    pub fn set_active_session(&self, session: Option<&JellyfinSession>) -> Result<()> {
        match session {
            Some(s) => {
                let json = serde_json::to_string(s)?;
                self.set_setting("active_session", &json)
            }
            None => self.delete_setting("active_session"),
        }
    }

    pub fn get_media_prefs(&self) -> UserMediaPreferences {
        self.get_setting("media_preferences")
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn set_media_prefs(&self, prefs: &UserMediaPreferences) -> Result<()> {
        let json = serde_json::to_string(prefs)?;
        self.set_setting("media_preferences", &json)
    }

    pub fn get_mpv_settings(&self) -> MpvEngineSettings {
        self.get_setting("mpv_settings")
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn set_mpv_settings(&self, settings: &MpvEngineSettings) -> Result<()> {
        let json = serde_json::to_string(settings)?;
        self.set_setting("mpv_settings", &json)
    }
}

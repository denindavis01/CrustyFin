//! Sign-in tokens are encrypted on Windows with DPAPI, for the signed-in Windows account. Other
//! systems rely on the database file's permissions.

use std::sync::Arc;

#[cfg(target_os = "windows")]
use base64::Engine as _;
use crustyfin_core::secrets::SecretStore;

/// How this computer keeps sign-in tokens.
pub fn store() -> Arc<dyn SecretStore> {
    #[cfg(target_os = "windows")]
    {
        Arc::new(DpapiStore)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Arc::new(crustyfin_core::secrets::PlainStore)
    }
}

#[cfg(target_os = "windows")]
const SECRET_DPAPI_PREFIX: &str = "dpapi:v1:";

#[cfg(target_os = "windows")]
pub struct DpapiStore;

#[cfg(target_os = "windows")]
impl SecretStore for DpapiStore {
    fn protect(&self, plaintext: &str) -> String {
        if plaintext.is_empty() || plaintext.starts_with(SECRET_DPAPI_PREFIX) {
            return plaintext.to_string();
        }
        use windows::Win32::Foundation::{HLOCAL, LocalFree};
        use windows::Win32::Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData,
        };

        let mut data_bytes = plaintext.as_bytes().to_vec();
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: data_bytes.len() as u32,
            pbData: data_bytes.as_mut_ptr(),
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();
        let ok = unsafe {
            CryptProtectData(
                &in_blob,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok.is_ok() && !out_blob.pbData.is_null() && out_blob.cbData > 0 {
            let encrypted =
                unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) };
            let b64 = base64::engine::general_purpose::STANDARD.encode(encrypted);
            unsafe {
                let _ = LocalFree(Some(HLOCAL(out_blob.pbData.cast())));
            }
            format!("{}{}", SECRET_DPAPI_PREFIX, b64)
        } else {
            log::warn!("DPAPI encryption failed; refusing to persist unprotected secret");
            String::new()
        }
    }

    fn unprotect(&self, stored: &str) -> String {
        let Some(b64) = stored.strip_prefix(SECRET_DPAPI_PREFIX) else {
            // Legacy plaintext row prior to DPAPI migration
            return stored.to_string();
        };
        let Ok(mut cipher) = base64::engine::general_purpose::STANDARD.decode(b64) else {
            return String::new();
        };
        use windows::Win32::Foundation::{HLOCAL, LocalFree};
        use windows::Win32::Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData,
        };

        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: cipher.len() as u32,
            pbData: cipher.as_mut_ptr(),
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();
        let ok = unsafe {
            CryptUnprotectData(
                &in_blob,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok.is_ok() && !out_blob.pbData.is_null() {
            let plain_slice =
                unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) };
            let out = String::from_utf8_lossy(plain_slice).into_owned();
            unsafe {
                let _ = LocalFree(Some(HLOCAL(out_blob.pbData.cast())));
            }
            out
        } else {
            log::warn!("Failed decrypting DPAPI-protected credential");
            String::new()
        }
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    use crate::backend::cache::CacheManager;

    const URL: &str = "http://192.168.2.104:8096";

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("crustyfin-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// The database as another program sees it.
    fn raw(dir: &std::path::Path) -> rusqlite::Connection {
        rusqlite::Connection::open(dir.join("crustyfin_cache.db")).unwrap()
    }

    fn save(cache: &CacheManager, user: &str, token: &str) {
        cache
            .save_profile(URL, user, "viewer", token, None, None, None)
            .unwrap();
    }

    #[test]
    fn tokens_are_encrypted_in_the_database_and_read_back() {
        let dir = temp_dir("dpapi");
        let cache = CacheManager::with_secrets(&dir, store()).unwrap();
        save(&cache, "user-1", "tok-secret-xyz");
        let profile = cache.get_saved_profiles().unwrap().remove(0);
        assert_eq!(profile.token, "tok-secret-xyz");
        cache.set_active_session(Some(&profile)).unwrap();
        assert_eq!(cache.get_active_session().unwrap().token, "tok-secret-xyz");

        let db = raw(&dir);
        for sql in [
            "SELECT auth_token FROM server_profiles",
            "SELECT value FROM app_settings WHERE key = 'active_session'",
        ] {
            let stored: String = db.query_row(sql, [], |r| r.get(0)).unwrap();
            assert!(stored.starts_with(SECRET_DPAPI_PREFIX), "{sql}");
            assert!(!stored.contains("tok-secret-xyz"), "{sql}");
        }
        drop((cache, db));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rows_saved_by_earlier_versions_still_read() {
        let dir = temp_dir("dpapi-legacy");
        let cache = CacheManager::with_secrets(&dir, store()).unwrap();
        for user in ["encrypted", "plain", "broken"] {
            save(&cache, user, "placeholder");
        }
        let db = raw(&dir);
        for (user, stored) in [
            ("encrypted", DpapiStore.protect("tok-encrypted")),
            ("plain", "tok-plain".to_string()),
            ("broken", format!("{SECRET_DPAPI_PREFIX}bm90IGEgYmxvYg==")),
        ] {
            db.execute(
                "UPDATE server_profiles SET auth_token = ?1 WHERE user_id = ?2",
                [stored.as_str(), user],
            )
            .unwrap();
        }
        let token = |user: &str| {
            let profiles = cache.get_saved_profiles().unwrap();
            profiles
                .into_iter()
                .find(|p| p.user_id == user)
                .unwrap()
                .token
        };
        assert_eq!(token("encrypted"), "tok-encrypted");
        assert_eq!(token("plain"), "tok-plain");
        assert_eq!(token("broken"), "");
        drop((cache, db));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

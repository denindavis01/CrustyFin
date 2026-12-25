//! How sign-in tokens are kept in the database.

/// Encrypts what must not sit in the database as plain text.
pub trait SecretStore: Send + Sync {
    /// What to store for `plaintext`, or an empty string when it can't be protected; it is then
    /// not saved at all.
    fn protect(&self, plaintext: &str) -> String;

    /// The plain text of what [`protect`](Self::protect) returned, or an empty string when it
    /// can't be read here, which counts as signed out.
    fn unprotect(&self, stored: &str) -> String;
}

/// Stores secrets as they are, for systems where the file's permissions protect them.
pub struct PlainStore;

impl SecretStore for PlainStore {
    fn protect(&self, plaintext: &str) -> String {
        plaintext.to_string()
    }

    fn unprotect(&self, stored: &str) -> String {
        if is_encrypted(stored) {
            String::new()
        } else {
            stored.to_string()
        }
    }
}

/// Whether another store encrypted `stored`: those begin with their scheme and version, such as
/// `dpapi:v1:`.
fn is_encrypted(stored: &str) -> bool {
    let mut parts = stored.splitn(3, ':');
    let (Some(scheme), Some(version), Some(_)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !scheme.is_empty()
        && scheme.bytes().all(|b| b.is_ascii_lowercase())
        && version
            .strip_prefix('v')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_round_trips_and_other_stores_values_read_as_signed_out() {
        for secret in [
            "0123456789abcdef",
            "",
            "{\"token\":\"a:v1:b\"}",
            "a:b:c",
            "v1:x",
        ] {
            assert_eq!(PlainStore.unprotect(&PlainStore.protect(secret)), secret);
        }
        for foreign in ["dpapi:v1:AQAAANCMnd8=", "aks:v1:abc"] {
            assert_eq!(PlainStore.unprotect(foreign), "");
        }
    }
}

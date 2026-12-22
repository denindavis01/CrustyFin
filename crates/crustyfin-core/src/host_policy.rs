//! Which addresses the app may talk to. The desktop has no policy; the Android app always does.

use std::sync::RwLock;

use reqwest::Url;

/// Keeps a signed-in request, and any redirect it gets, on the server it was meant for.
#[derive(Debug, Default)]
pub struct HostPolicy {
    /// Test builds may reach only these origins; `None` allows any.
    allowed: Option<Vec<Url>>,
    /// The addresses of the servers signed in to, each with the path Jellyfin lives under.
    bases: RwLock<Vec<Url>>,
}

impl HostPolicy {
    /// For a released app, where people type in their own server.
    pub fn any_host() -> Self {
        Self::default()
    }

    /// For test builds: nothing outside `origins` is contacted.
    pub fn only(origins: Vec<Url>) -> Self {
        Self {
            allowed: Some(origins),
            bases: RwLock::default(),
        }
    }

    /// Replaces the servers signed in to.
    pub fn set_bases(&self, bases: Vec<Url>) {
        *self.bases.write().unwrap_or_else(|e| e.into_inner()) = bases;
    }

    pub fn allows(&self, url: &Url) -> bool {
        self.allowed
            .as_ref()
            .is_none_or(|allowed| allowed.iter().any(|a| a.origin() == url.origin()))
    }

    /// Whether a request first sent to `first` may go on to `next`. Several servers can share one
    /// host, so the same host isn't enough: `next` stays under the path `first` belongs to.
    pub fn allows_hop(&self, first: &Url, next: &Url) -> bool {
        if !self.allows(next) || first.origin() != next.origin() {
            return false;
        }
        let bases = self.bases.read().unwrap_or_else(|e| e.into_inner());
        bases
            .iter()
            .filter(|base| is_under(base, first))
            .max_by_key(|base| base_path(base).len())
            .is_none_or(|base| is_under(base, next))
    }
}

fn base_path(base: &Url) -> &str {
    base.path().trim_end_matches('/')
}

/// Whether `url` is `base` or something below it: `/jf` covers `/jf/Items`, not `/jfx`.
pub fn is_under(base: &Url, url: &Url) -> bool {
    base.origin() == url.origin()
        && url
            .path()
            .strip_prefix(base_path(base))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn only_listed_origins_are_allowed() {
        let policy = HostPolicy::only(vec![url("http://10.0.2.2:18096")]);
        assert!(policy.allows(&url("http://10.0.2.2:18096/jf/Items")));
        for other in [
            "http://10.0.2.2:9999/",
            "https://10.0.2.2:18096/",
            "http://10.0.2.20:18096/",
            "http://10.0.2.2:18096@example.com/",
        ] {
            assert!(!policy.allows(&url(other)), "{other}");
        }
        assert!(HostPolicy::any_host().allows(&url("https://example.com/")));
    }

    #[test]
    fn a_path_is_under_its_base_only_at_a_boundary() {
        let base = url("http://h/jf/");
        for inside in ["http://h/jf", "http://h/jf/", "http://h/jf/Items?x=1"] {
            assert!(is_under(&base, &url(inside)), "{inside}");
        }
        for outside in [
            "http://h/",
            "http://h/jfx/Items",
            "http://h/jf/../Items",
            "http://h/jf/%2e%2e/Items",
            "http://h:81/jf/Items",
        ] {
            assert!(!is_under(&base, &url(outside)), "{outside}");
        }
        assert!(is_under(&url("http://h"), &url("http://h/Items")));
    }

    #[test]
    fn a_hop_stays_under_the_longest_base_the_request_began_at() {
        let policy = HostPolicy::any_host();
        let (root, nested) = (url("http://h/Items"), url("http://h/jf/Items"));
        // Nobody is signed in yet, so only the origin counts.
        assert!(policy.allows_hop(&nested, &root));
        policy.set_bases(vec![url("http://h/"), url("http://h/jf")]);
        assert!(policy.allows_hop(&nested, &url("http://h/jf/Users")));
        assert!(!policy.allows_hop(&nested, &root));
        assert!(policy.allows_hop(&root, &nested));
        assert!(!policy.allows_hop(&root, &url("http://other/Items")));
        assert!(!policy.allows_hop(&root, &url("https://h/Items")));
    }
}

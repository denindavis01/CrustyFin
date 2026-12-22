//! Telling saved servers apart: their labels, their addresses, and which one a sign-in belongs to.

use crate::federation::OriginTag;
use crate::models::{JellyfinServer, JellyfinSession};
use crate::normalizer::{is_probable_local_url, normalize_server_url, server_host_label};

/// The saved server a session belongs to: its id and display name.
pub fn origin_tag_for_session(saved: &[JellyfinServer], sess: &JellyfinSession) -> OriginTag {
    if let Some(srv) = saved.iter().find(|s| s.matches_url(&sess.server_url)) {
        return OriginTag {
            user_id: sess.user_id.clone(),
            server_id: srv.id.clone(),
            server_name: server_display_label(saved, srv),
        };
    }
    let host = server_host_label(&sess.server_url);
    OriginTag {
        user_id: sess.user_id.clone(),
        server_id: sess
            .server_id
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| crate::cache::server_endpoint_id(&sess.server_url)),
        server_name: sess
            .server_name
            .clone()
            .filter(|n| !n.is_empty())
            .unwrap_or(host),
    }
}

/// The LAN and remote addresses to try for `session`: its saved server's, else its own.
pub fn endpoints_for_session(
    saved: &[JellyfinServer],
    session: &JellyfinSession,
) -> (Option<String>, Option<String>) {
    if let Some(srv) = saved.iter().find(|s| s.matches_url(&session.server_url)) {
        let (mut l, mut r) = srv.normalized_endpoints();
        let active = normalize_server_url(&session.server_url);
        if !active.is_empty() && !srv.matches_url(&active) {
            if is_probable_local_url(&active) && l.is_none() {
                l = Some(active);
            } else if r.is_none() {
                r = Some(active);
            }
        }
        return (l, r);
    }
    let mut temp = JellyfinServer {
        id: session.server_id.clone().unwrap_or_default(),
        name: session.server_name.clone().unwrap_or_default(),
        url: session.server_url.clone(),
        local_url: session.local_url.clone(),
        remote_url: session.remote_url.clone(),
        last_connected: None,
        last_user_id: None,
        last_username: None,
        ping_ms: None,
        version: None,
    };
    if temp.local_url.is_none() && temp.remote_url.is_none() {
        let clean = normalize_server_url(&temp.url);
        if is_probable_local_url(&clean) {
            temp.local_url = Some(clean);
        } else if !clean.is_empty() {
            temp.remote_url = Some(clean);
        }
    }
    temp.normalized_endpoints()
}

/// A server's name, with its host when another saved server has the same name.
pub fn server_display_label(saved: &[JellyfinServer], server: &JellyfinServer) -> String {
    let duplicate_name = saved
        .iter()
        .filter(|s| s.name.eq_ignore_ascii_case(&server.name))
        .count()
        > 1;
    if duplicate_name {
        let host = server_host_label(&server.url);
        if saved.iter().any(|s| {
            s.id != server.id
                && s.name.eq_ignore_ascii_case(&server.name)
                && server_host_label(&s.url) == host
        }) {
            return format!("{} ({})", server.name, server.url);
        }
        if !host.is_empty() {
            return format!("{} ({})", server.name, host);
        }
    }
    server.name.clone()
}

//! Releases on GitHub: which of two versions is newer, where a release's files may come from, and
//! the checksums they are published with. The desktop's updater, its mpv downloads and the Android
//! app's updater share it.

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    for token in raw.split_whitespace() {
        let trimmed = token.trim().trim_start_matches(['v', 'V']);
        let core = trimmed.split(['-', '+', ',', ';']).next().unwrap_or("");
        let mut parts = core.split('.');
        let Some(Ok(major)) = parts.next().map(str::parse::<u64>) else {
            continue;
        };
        let Some(Ok(minor)) = parts.next().map(str::parse::<u64>) else {
            continue;
        };
        let patch = parts
            .next()
            .and_then(|p| p.parse::<u64>().ok())
            .unwrap_or(0);
        return Some((major, minor, patch));
    }
    None
}

pub fn is_newer_semver(candidate: &str, current: &str) -> bool {
    // Unparseable tags (e.g. "nightly") are never treated as newer: offering them would prompt
    // users into arbitrary side-grades or downgrades.
    match (parse_semver(candidate), parse_semver(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// Hosts that serve GitHub release assets (the `browser_download_url` on github.com redirects to
/// one of the CDN hosts). Update payloads may only be fetched from these, over https.
const TRUSTED_RELEASE_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "github-releases.githubusercontent.com",
];

pub fn is_trusted_release_url(url: &url::Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none_or(|p| p == 443)
        && url
            .host_str()
            .is_some_and(|h| TRUSTED_RELEASE_HOSTS.iter().any(|t| h.eq_ignore_ascii_case(t)))
}

pub fn validate_release_asset_url(raw: &str) -> Result<String> {
    let safe = validate_external_http_url(raw)?;
    let parsed = url::Url::parse(&safe).context("Invalid release asset URL")?;
    if !is_trusted_release_url(&parsed) {
        bail!("Refusing to download from untrusted location {}", parsed.host_str().unwrap_or("?"));
    }
    Ok(safe)
}

pub fn validate_external_http_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        anyhow::bail!("Refusing to open malformed external URL");
    }
    let parsed = url::Url::parse(trimmed).context("Invalid external URL")?;
    match parsed.scheme() {
        "http" | "https" => {}
        other => anyhow::bail!("Unsupported external URL scheme '{}'", other),
    }
    if parsed.host_str().is_none() || !parsed.username().is_empty() || parsed.password().is_some() {
        anyhow::bail!("Refusing external URL without valid public host or with embedded credentials");
    }
    Ok(parsed.to_string())
}

#[derive(Debug, Clone, Deserialize)]
pub struct GhReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GhReleaseResponse {
    pub tag_name: String,
    pub html_url: String,
    pub published_at: Option<String>,
    /// What is new, as Markdown.
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub assets: Vec<GhReleaseAsset>,
}

pub fn select_checksum_asset<'a>(
    assets: &'a [GhReleaseAsset],
    target_name: Option<&str>,
) -> Option<&'a GhReleaseAsset> {
    if let Some(tname) = target_name {
        let specific = format!("{}.sha256", tname);
        if let Some(hit) = assets.iter().find(|a| a.name.eq_ignore_ascii_case(&specific)) {
            return Some(hit);
        }
    }
    assets.iter().find(|a| {
        a.name.eq_ignore_ascii_case("SHA256SUMS.txt")
            || a.name.eq_ignore_ascii_case("SHA256SUMS")
            || a.name.eq_ignore_ascii_case("checksums.txt")
    })
}

pub fn parse_expected_sha256(manifest: &str, asset_name: &str) -> Option<String> {
    for line in manifest.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        match parts.next() {
            Some(file_col) => {
                let clean_file = file_col.trim_start_matches('*');
                let fname = Path::new(clean_file)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(clean_file);
                if fname.eq_ignore_ascii_case(asset_name) {
                    return Some(hash.to_ascii_lowercase());
                }
            }
            None => {
                // Single-file *.sha256 containing bare digest
                return Some(hash.to_ascii_lowercase());
            }
        }
    }
    None
}

/// The changes of a release in brief: the headlines under each heading of its "What's New", as
/// `("Added", ["Your phone as a remote", …])`. With `mobile`, those marked "(desktop)" are left out.
pub fn headlines(body: &str, mobile: bool) -> Vec<(String, Vec<String>)> {
    let news = body
        .lines()
        .skip_while(|line| !line.starts_with("### What's New"))
        .skip(1)
        .take_while(|line| !line.starts_with("### "));
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for line in news {
        if let Some(heading) = line.strip_prefix("#### ") {
            groups.push((heading.trim().into(), Vec::new()));
        } else if let (Some(entry), Some((_, headlines))) = (line.strip_prefix("- "), groups.last_mut()) {
            // "**Headline** (desktop): and then the details."
            let bold = entry.strip_prefix("**").and_then(|rest| rest.split_once("**"));
            let (headline, details) = bold.unwrap_or_else(|| entry.split_once(". ").unwrap_or((entry, "")));
            let plain = headline.replace(['`', '*'], "");
            let plain = plain.trim().trim_end_matches([':', '.']);
            if !(plain.is_empty() || mobile && details.trim_start().starts_with("(desktop)")) {
                headlines.push(plain.into());
            }
        }
    }
    groups.retain(|(_, headlines)| !headlines.is_empty());
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_parsing_and_comparison_work() {
        assert_eq!(parse_semver("v0.2.0"), Some((0, 2, 0)));
        assert_eq!(parse_semver("mpv v0.42.0 Copyright"), Some((0, 42, 0)));
        assert!(is_newer_semver("v0.2.1", "0.2.0"));
        assert!(is_newer_semver("v0.43.0", "mpv v0.42.0"));
        assert!(!is_newer_semver("v0.2.0", "0.2.0"));
        assert!(!is_newer_semver("v0.1.9", "0.2.0"));
        // Non-semver tags must never be offered as an "update".
        assert!(!is_newer_semver("nightly", "1.1.0"));
        assert!(!is_newer_semver("v1.1.0", "dev-build"));
    }

    #[test]
    fn release_downloads_are_pinned_to_https_github_hosts() {
        let ok = [
            "https://github.com/denindavis01/CrustyFin/releases/download/v1.2.0/CrustyFin.exe",
            "https://objects.githubusercontent.com/github-production-release-asset/1/2?x=1",
            "https://release-assets.githubusercontent.com/github-production-release-asset/1/2",
        ];
        for u in ok {
            assert!(validate_release_asset_url(u).is_ok(), "{u}");
        }
        let bad = [
            "http://github.com/denindavis01/CrustyFin/releases/download/v1.2.0/CrustyFin.exe",
            "https://example.com/CrustyFin.exe",
            "https://github.com.evil.example/CrustyFin.exe",
            "https://evilgithub.com/CrustyFin.exe",
            "https://github.com:8443/x.exe",
            "https://user@github.com/x.exe",
            "file:///C:/CrustyFin.exe",
        ];
        for u in bad {
            assert!(validate_release_asset_url(u).is_err(), "{u}");
        }
    }

    #[test]
    fn the_appimage_has_its_own_checksum_beside_its_zsync_file() {
        let (image, zsync) = ("a".repeat(64), "b".repeat(64));
        let manifest =
            format!("{zsync}  CrustyFin-x86_64.AppImage.zsync\n{image}  CrustyFin-x86_64.AppImage\n");
        assert_eq!(parse_expected_sha256(&manifest, "CrustyFin-x86_64.AppImage"), Some(image));
    }

    #[test]
    fn validate_external_http_url_rejects_dangerous_schemes_and_injections() {
        assert!(validate_external_http_url("https://github.com/denindavis01/CrustyFin/releases").is_ok());
        assert!(validate_external_http_url("http://192.168.1.20:8096").is_ok());
        assert!(validate_external_http_url("file:///C:/Windows/System32/cmd.exe").is_err());
        assert!(validate_external_http_url("javascript:alert(1)").is_err());
        assert!(validate_external_http_url("ms-msdt:/id PCWDiagnostic").is_err());
        assert!(validate_external_http_url("https://github.com/a & calc.exe").is_err());
        assert!(validate_external_http_url("https://user:pass@github.com/x").is_err());
        assert!(validate_external_http_url("").is_err());
    }

    #[test]
    fn the_headlines_are_what_the_changelog_has_in_bold() {
        let body = "Native client.\n\n### What's New in v0.9.9\n\n#### Added\n\
            - **Your phone as a remote**: **Play on** lists the computers.\n  - **What it needs**: an open app.\n\
            - **Tray icon** (desktop): next to the clock.\n- **`J` and `L`**, to seek.\n\n\
            #### Changed\n- **Only here** (desktop).\n\n\
            #### Fixed\n- Pauses `again`. It didn't before.\n\n### Downloads\n- **Windows**: `CrustyFin.exe`\n";
        let group = |name: &str, lines: &[&str]| (name.to_string(), lines.iter().map(|l| l.to_string()).collect());
        assert_eq!(
            headlines(body, true),
            [group("Added", &["Your phone as a remote", "J and L"]), group("Fixed", &["Pauses again"])]
        );
        assert_eq!(headlines(&body.replace('\n', "\r\n"), true), headlines(body, true));
        assert_eq!(headlines(body, false)[1], group("Changed", &["Only here"]));
        assert_eq!(headlines("Nothing to tell", true), []);
    }
}

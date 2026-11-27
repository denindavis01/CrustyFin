use anyhow::{Context, Result, bail};
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderMap, HeaderValue, USER_AGENT};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const GITHUB_RELEASES_URL: &str = "https://github.com/denindavis01/CrustyFin/releases";
const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/denindavis01/CrustyFin/releases/latest";

pub fn app_user_agent() -> &'static str {
    concat!("CrustyFin/", env!("CARGO_PKG_VERSION"))
}

pub fn configure_hidden_command(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = cmd;
}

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
    match (parse_semver(candidate), parse_semver(current)) {
        (Some(a), Some(b)) => a > b,
        _ => {
            let ca = candidate.trim().trim_start_matches(['v', 'V']);
            let cb = current.trim().trim_start_matches(['v', 'V']);
            !ca.is_empty() && !cb.is_empty() && !ca.eq_ignore_ascii_case(cb)
        }
    }
}

pub fn open_external_url(url: &str) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "start", "", url]);
        configure_hidden_command(&mut cmd);
        cmd.spawn().context("Failed to open URL in browser")?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(url)
            .spawn()
            .context("Failed to open URL in browser")?;
        Ok(())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(url)
            .spawn()
            .context("Failed to open URL in browser")?;
        Ok(())
    }
}

pub fn open_directory(path: &Path) -> Result<()> {
    let _ = std::fs::create_dir_all(path);
    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("explorer");
        cmd.arg(path);
        cmd.spawn().context("Failed to open Explorer")?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(path)
            .spawn()
            .context("Failed to open Finder")?;
        Ok(())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(path)
            .spawn()
            .context("Failed to open file manager")?;
        Ok(())
    }
}

pub fn resolve_github_token(saved_token: Option<&str>) -> Option<(String, &'static str)> {
    if let Some(tok) = saved_token.map(str::trim).filter(|s| !s.is_empty()) {
        return Some((tok.to_string(), "Saved Token"));
    }
    for var in ["GITHUB_TOKEN", "GH_TOKEN"] {
        if let Ok(tok) = std::env::var(var) {
            let trimmed = tok.trim();
            if !trimmed.is_empty() {
                return Some((trimmed.to_string(), "Env Token"));
            }
        }
    }
    let mut cmd = Command::new("gh");
    cmd.args(["auth", "token"]);
    configure_hidden_command(&mut cmd);
    if let Ok(out) = cmd.output() {
        if out.status.success() {
            let tok = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !tok.is_empty() {
                return Some((tok, "GitHub CLI"));
            }
        }
    }
    None
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct GhReleaseAsset {
    pub name: String,
    pub url: String,
    pub browser_download_url: String,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct GhReleaseResponse {
    pub tag_name: String,
    pub html_url: String,
    pub published_at: Option<String>,
    #[serde(default)]
    pub assets: Vec<GhReleaseAsset>,
}

#[derive(Debug, Clone)]
pub struct AppUpdateInfo {
    pub current_version: String,
    pub latest_tag: Option<String>,
    pub update_available: bool,
    pub release_url: String,
    pub published_at: Option<String>,
    pub asset_name: Option<String>,
    pub asset_download_url: Option<String>,
    pub asset_api_url: Option<String>,
    pub asset_size_bytes: Option<u64>,
    pub auth_required: bool,
    pub auth_source: Option<&'static str>,
}

#[derive(Debug, Clone)]
pub enum AppUpdateApplyResult {
    Restarting,
    Revealed(PathBuf),
}

fn select_platform_app_asset(assets: &[GhReleaseAsset]) -> Option<&GhReleaseAsset> {
    #[cfg(target_os = "windows")]
    {
        assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("CrustyFin.exe"))
            .or_else(|| {
                assets
                    .iter()
                    .find(|a| a.name.eq_ignore_ascii_case("CrustyFin-windows-x86_64.zip"))
            })
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("CrustyFin-macos-arm64.app.zip"))
            .or_else(|| {
                assets
                    .iter()
                    .find(|a| a.name.eq_ignore_ascii_case("CrustyFin-macos-universal.app.zip"))
            })
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("CrustyFin-macos-x64.app.zip"))
            .or_else(|| {
                assets
                    .iter()
                    .find(|a| a.name.eq_ignore_ascii_case("CrustyFin-macos-universal.app.zip"))
            })
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = assets;
        None
    }
}

pub async fn check_for_app_update(saved_token: Option<&str>) -> Result<AppUpdateInfo> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let token_info = resolve_github_token(saved_token);

    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static(app_user_agent()));
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("application/vnd.github+json"),
    );
    if let Some((ref tok, _)) = token_info {
        if let Ok(val) = HeaderValue::from_str(&format!("Bearer {}", tok)) {
            headers.insert(AUTHORIZATION, val);
        }
    }

    let client = crate::http::build_reqwest_client(Some(std::time::Duration::from_secs(15)));
    let resp = client
        .get(GITHUB_LATEST_RELEASE_API)
        .headers(headers)
        .send()
        .await
        .context("Failed to reach GitHub Releases API")?;

    let status = resp.status();
    if status.as_u16() == 401 || status.as_u16() == 403 || status.as_u16() == 404 {
        return Ok(AppUpdateInfo {
            current_version: current,
            latest_tag: None,
            update_available: false,
            release_url: GITHUB_RELEASES_URL.to_string(),
            published_at: None,
            asset_name: None,
            asset_download_url: None,
            asset_api_url: None,
            asset_size_bytes: None,
            auth_required: token_info.is_none() || status.as_u16() == 401 || status.as_u16() == 403,
            auth_source: token_info.map(|(_, s)| s),
        });
    }

    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        bail!("GitHub API error ({}): {}", status, body);
    }

    let release: GhReleaseResponse = resp
        .json()
        .await
        .context("Invalid JSON from GitHub Releases API")?;
    let update_available = is_newer_semver(&release.tag_name, &current);
    let picked = select_platform_app_asset(&release.assets);

    Ok(AppUpdateInfo {
        current_version: current,
        latest_tag: Some(release.tag_name),
        update_available,
        release_url: release.html_url,
        published_at: release.published_at.map(|s| s.chars().take(10).collect()),
        asset_name: picked.map(|a| a.name.clone()),
        asset_download_url: picked.map(|a| a.browser_download_url.clone()),
        asset_api_url: picked.map(|a| a.url.clone()),
        asset_size_bytes: picked.and_then(|a| a.size),
        auth_required: false,
        auth_source: token_info.map(|(_, s)| s),
    })
}

pub async fn download_and_install_app_update(
    info: &AppUpdateInfo,
    saved_token: Option<&str>,
) -> Result<AppUpdateApplyResult> {
    let asset_name = info
        .asset_name
        .as_deref()
        .context("No downloadable release asset found for this OS/architecture")?;
    let token_info = resolve_github_token(saved_token);

    let (download_url, accept_header, auth_header) = match (
        token_info.as_ref(),
        info.asset_api_url.as_deref(),
        info.asset_download_url.as_deref(),
    ) {
        (Some((tok, _)), Some(api_url), _) => (api_url, "application/octet-stream", Some(tok.clone())),
        (_, _, Some(browser_url)) => (browser_url, "*/*", None),
        _ => bail!("No download URL found for asset {}", asset_name),
    };

    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static(app_user_agent()));
    headers.insert(ACCEPT, HeaderValue::from_static(accept_header));
    if let Some(tok) = auth_header {
        if let Ok(val) = HeaderValue::from_str(&format!("Bearer {}", tok)) {
            headers.insert(AUTHORIZATION, val);
        }
    }

    let client = crate::http::build_reqwest_client(Some(std::time::Duration::from_secs(300)));
    let resp = client
        .get(download_url)
        .headers(headers)
        .send()
        .await
        .context("Failed downloading app update")?;

    if !resp.status().is_success() {
        bail!("Download failed with HTTP {}", resp.status());
    }

    let bytes = resp.bytes().await.context("Failed reading update payload")?;
    let updates_dir = crate::backend::cache::default_cache_dir().join("updates");
    let _ = std::fs::remove_dir_all(&updates_dir);
    std::fs::create_dir_all(&updates_dir)?;

    let archive_path = updates_dir.join(asset_name);
    std::fs::write(&archive_path, &bytes)?;

    #[cfg(target_os = "windows")]
    {
        apply_windows_update(&updates_dir, &archive_path, asset_name)
    }
    #[cfg(target_os = "macos")]
    {
        apply_macos_update(&updates_dir, &archive_path)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = open_directory(&updates_dir);
        Ok(AppUpdateApplyResult::Revealed(archive_path))
    }
}

#[cfg(target_os = "windows")]
fn apply_windows_update(
    updates_dir: &Path,
    downloaded_path: &Path,
    asset_name: &str,
) -> Result<AppUpdateApplyResult> {
    let staged_exe = if asset_name.to_ascii_lowercase().ends_with(".zip") {
        let file = std::fs::File::open(downloaded_path)?;
        let mut archive = zip::ZipArchive::new(file).context("Invalid Windows update zip")?;
        let extract_dir = updates_dir.join("extracted");
        std::fs::create_dir_all(&extract_dir)?;
        let mut found_exe: Option<PathBuf> = None;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;
            let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                continue;
            };
            let out = extract_dir.join(&rel);
            if entry.is_dir() {
                std::fs::create_dir_all(&out)?;
            } else {
                if let Some(p) = out.parent() {
                    std::fs::create_dir_all(p)?;
                }
                let mut out_file = std::fs::File::create(&out)?;
                std::io::copy(&mut entry, &mut out_file)?;
                if out
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.eq_ignore_ascii_case("CrustyFin.exe"))
                    .unwrap_or(false)
                {
                    found_exe = Some(out);
                }
            }
        }
        found_exe.context("Zip archive did not contain CrustyFin.exe")?
    } else {
        downloaded_path.to_path_buf()
    };

    let head = std::fs::read(&staged_exe).context("Failed reading extracted binary")?;
    if head.len() < 512 * 1024 || !head.starts_with(b"MZ") {
        bail!("Downloaded file is not a valid Windows executable");
    }

    let current_exe = std::env::current_exe().context("Cannot locate current executable")?;
    let backup_exe = current_exe.with_extension("exe.old");
    let _ = std::fs::remove_file(&backup_exe);

    if std::fs::rename(&current_exe, &backup_exe).is_err() {
        let _ = open_directory(updates_dir);
        return Ok(AppUpdateApplyResult::Revealed(staged_exe));
    }

    if let Err(err) = std::fs::copy(&staged_exe, &current_exe) {
        let _ = std::fs::rename(&backup_exe, &current_exe);
        return Err(err).context("Failed writing updated executable");
    }

    let mut relaunch = Command::new(&current_exe);
    relaunch
        .spawn()
        .context("Updated binary installed, but auto-relaunch failed")?;
    Ok(AppUpdateApplyResult::Restarting)
}

#[cfg(target_os = "macos")]
fn apply_macos_update(updates_dir: &Path, archive_path: &Path) -> Result<AppUpdateApplyResult> {
    let extract_dir = updates_dir.join("extracted");
    std::fs::create_dir_all(&extract_dir)?;

    let status = Command::new("ditto")
        .args(["-x", "-k"])
        .arg(archive_path)
        .arg(&extract_dir)
        .status()
        .context("Failed to invoke ditto to extract macOS update")?;
    if !status.success() {
        bail!("ditto extraction failed with {}", status);
    }

    let new_app = extract_dir.join("CrustyFin.app");
    if !new_app.exists() {
        bail!("Update archive did not contain CrustyFin.app");
    }
    let _ = Command::new("xattr")
        .args(["-cr"])
        .arg(&new_app)
        .status();

    let current_exe = std::env::current_exe().context("Cannot locate current executable")?;
    let current_bundle = current_exe
        .ancestors()
        .find(|p| p.extension().and_then(|e| e.to_str()) == Some("app"))
        .map(|p| p.to_path_buf());

    let Some(target_app) = current_bundle else {
        let _ = Command::new("open").arg("-R").arg(&new_app).spawn();
        return Ok(AppUpdateApplyResult::Revealed(new_app));
    };

    let backup_app = target_app.with_extension("app.old");
    let _ = std::fs::remove_dir_all(&backup_app);
    if std::fs::rename(&target_app, &backup_app).is_err() {
        let _ = Command::new("open").arg("-R").arg(&new_app).spawn();
        return Ok(AppUpdateApplyResult::Revealed(new_app));
    }

    let copy_res = Command::new("ditto")
        .arg(&new_app)
        .arg(&target_app)
        .status();
    if !copy_res.map(|s| s.success()).unwrap_or(false) {
        let _ = std::fs::rename(&backup_app, &target_app);
        let _ = Command::new("open").arg("-R").arg(&new_app).spawn();
        return Ok(AppUpdateApplyResult::Revealed(new_app));
    }

    let _ = Command::new("open").args(["-n"]).arg(&target_app).spawn();
    Ok(AppUpdateApplyResult::Restarting)
}

pub fn cleanup_old_updater_files() {
    let Ok(cur) = std::env::current_exe() else {
        return;
    };
    #[cfg(target_os = "windows")]
    {
        let old = cur.with_extension("exe.old");
        if old.exists() {
            let _ = std::fs::remove_file(old);
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(bundle) = cur
            .ancestors()
            .find(|p| p.extension().and_then(|e| e.to_str()) == Some("app"))
        {
            let old = bundle.with_extension("app.old");
            if old.exists() {
                let _ = std::fs::remove_dir_all(old);
            }
        }
    }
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
    }

    #[test]
    fn selects_expected_platform_app_asset() {
        let assets = vec![
            GhReleaseAsset {
                name: "CrustyFin.exe".into(),
                url: "https://api.github.com/assets/1".into(),
                browser_download_url: "https://example.com/CrustyFin.exe".into(),
                size: Some(27_000_000),
            },
            GhReleaseAsset {
                name: "CrustyFin-macos-arm64.app.zip".into(),
                url: "https://api.github.com/assets/2".into(),
                browser_download_url: "https://example.com/arm64.zip".into(),
                size: Some(85_000_000),
            },
            GhReleaseAsset {
                name: "CrustyFin-macos-x64.app.zip".into(),
                url: "https://api.github.com/assets/3".into(),
                browser_download_url: "https://example.com/x64.zip".into(),
                size: Some(90_000_000),
            },
        ];
        let picked = select_platform_app_asset(&assets);
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        assert!(picked.is_some());
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        assert!(picked.is_none());
    }
}

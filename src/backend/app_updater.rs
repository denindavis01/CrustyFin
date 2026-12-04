use anyhow::{Context, Result, bail};
use reqwest::header::{ACCEPT, HeaderMap, HeaderValue, USER_AGENT};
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

pub fn open_external_url(url: &str) -> Result<()> {
    let safe_url = validate_external_http_url(url)?;
    #[cfg(not(target_os = "windows"))]
    let url = safe_url.as_str();

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let op_wide: Vec<u16> = std::ffi::OsStr::new("open")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let url_wide: Vec<u16> = std::ffi::OsStr::new(&safe_url)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let res = unsafe {
            ShellExecuteW(
                None,
                PCWSTR(op_wide.as_ptr()),
                PCWSTR(url_wide.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if (res.0 as isize) <= 32 {
            anyhow::bail!("Failed to open URL via ShellExecuteW (code {})", res.0 as isize);
        }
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

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct GhReleaseAsset {
    pub name: String,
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
    pub asset_size_bytes: Option<u64>,
    pub checksum_asset_url: Option<String>,
}

fn select_checksum_asset<'a>(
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

pub(crate) fn parse_expected_sha256(manifest: &str, asset_name: &str) -> Option<String> {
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

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{:02x}", b);
    }
    hex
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
    #[cfg(all(not(any(target_os = "windows", target_os = "macos")), target_arch = "x86_64"))]
    {
        assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("CrustyFin-linux-x86_64.tar.gz"))
    }
    #[cfg(all(not(any(target_os = "windows", target_os = "macos")), target_arch = "aarch64"))]
    {
        assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("CrustyFin-linux-arm64.tar.gz"))
            .or_else(|| {
                assets
                    .iter()
                    .find(|a| a.name.eq_ignore_ascii_case("CrustyFin-linux-x86_64.tar.gz"))
            })
    }
    #[cfg(all(
        not(any(target_os = "windows", target_os = "macos")),
        not(any(target_arch = "x86_64", target_arch = "aarch64"))
    ))]
    {
        let _ = assets;
        None
    }
}

pub async fn check_for_app_update() -> Result<AppUpdateInfo> {
    let current = env!("CARGO_PKG_VERSION").to_string();

    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static(app_user_agent()));
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("application/vnd.github+json"),
    );

    let client = crate::http::build_reqwest_client(Some(std::time::Duration::from_secs(15)));
    let resp = client
        .get(GITHUB_LATEST_RELEASE_API)
        .headers(headers)
        .send()
        .await
        .context("Failed to reach GitHub Releases API")?;

    let status = resp.status();
    if status.as_u16() == 404 {
        return Ok(AppUpdateInfo {
            current_version: current,
            latest_tag: None,
            update_available: false,
            release_url: GITHUB_RELEASES_URL.to_string(),
            published_at: None,
            asset_name: None,
            asset_download_url: None,
            asset_size_bytes: None,
            checksum_asset_url: None,
        });
    }

    if status.as_u16() == 429
        || (status.as_u16() == 403
            && resp
                .headers()
                .get("x-ratelimit-remaining")
                .and_then(|v| v.to_str().ok())
                == Some("0"))
    {
        bail!("GitHub API rate limit exceeded — please try again later or open GitHub Releases.");
    }

    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        bail!("GitHub API error ({}): {}", status, body);
    }

    let release: GhReleaseResponse = resp
        .json()
        .await
        .context("Invalid JSON from GitHub Releases API")?;
    Ok(app_update_from_release(release, &current))
}

pub(crate) fn app_update_from_release(release: GhReleaseResponse, current: &str) -> AppUpdateInfo {
    let update_available = is_newer_semver(&release.tag_name, current);
    let picked = select_platform_app_asset(&release.assets);
    let checksum_asset = select_checksum_asset(&release.assets, picked.map(|a| a.name.as_str()));
    let release_url = validate_external_http_url(&release.html_url)
        .map(|u| u.into())
        .unwrap_or_else(|_| GITHUB_RELEASES_URL.to_string());

    AppUpdateInfo {
        current_version: current.to_string(),
        latest_tag: Some(release.tag_name),
        update_available,
        release_url,
        published_at: release.published_at.map(|s| s.chars().take(10).collect()),
        asset_name: picked.map(|a| a.name.clone()),
        asset_download_url: picked
            .and_then(|a| validate_external_http_url(&a.browser_download_url).ok())
            .map(|u| u.into()),
        asset_size_bytes: picked.and_then(|a| a.size),
        checksum_asset_url: checksum_asset
            .and_then(|a| validate_external_http_url(&a.browser_download_url).ok())
            .map(|u| u.into()),
    }
}

pub async fn download_and_install_app_update(info: &AppUpdateInfo) -> Result<AppUpdateApplyResult> {
    let asset_name = info
        .asset_name
        .as_deref()
        .context("No downloadable release asset found for this OS/architecture")?;
    let raw_url = info
        .asset_download_url
        .as_deref()
        .with_context(|| format!("No download URL found for asset {}", asset_name))?;
    let download_url = validate_external_http_url(raw_url)?;

    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static(app_user_agent()));
    headers.insert(ACCEPT, HeaderValue::from_static("*/*"));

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
    if let Some(cs_url) = info.checksum_asset_url.as_deref() {
        let cs_url = validate_external_http_url(cs_url)?;
        let mut cs_headers = HeaderMap::new();
        cs_headers.insert(USER_AGENT, HeaderValue::from_static(app_user_agent()));
        let cs_resp = client
            .get(cs_url)
            .headers(cs_headers)
            .send()
            .await
            .context("Failed downloading release SHA-256 checksum manifest")?;
        if !cs_resp.status().is_success() {
            bail!("Checksum manifest download failed with HTTP {}", cs_resp.status());
        }
        let cs_text = cs_resp
            .text()
            .await
            .context("Failed reading release SHA-256 checksum manifest")?;
        let expected_hex = parse_expected_sha256(&cs_text, asset_name)
            .context("Release checksum manifest did not contain expected SHA-256 entry")?;
        let actual_hex = sha256_hex(&bytes);
        if actual_hex != expected_hex {
            bail!(
                "Update SHA-256 verification failed for {} (expected {}, got {})",
                asset_name,
                expected_hex,
                actual_hex
            );
        }
    }
    let safe_asset_name = Path::new(asset_name)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty() && *n != "." && *n != "..")
        .context("Invalid release asset filename")?;
    let updates_dir = crate::backend::cache::default_cache_dir().join("updates");
    let _ = std::fs::remove_dir_all(&updates_dir);
    std::fs::create_dir_all(&updates_dir)?;

    let archive_path = updates_dir.join(safe_asset_name);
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
fn copy_zip_entry_capped<R: std::io::Read, W: std::io::Write>(
    reader: R,
    writer: &mut W,
    remaining_budget: &mut u64,
) -> Result<()> {
    let cap = *remaining_budget;
    let mut limited = reader.take(cap.saturating_add(1));
    let copied = std::io::copy(&mut limited, writer)?;
    if copied > cap {
        bail!("Archive uncompressed size exceeds safety limit");
    }
    *remaining_budget = remaining_budget.saturating_sub(copied);
    Ok(())
}

#[cfg(target_os = "windows")]
fn apply_windows_update(
    updates_dir: &Path,
    downloaded_path: &Path,
    asset_name: &str,
) -> Result<AppUpdateApplyResult> {
    const MAX_ZIP_EXTRACT_BYTES: u64 = 512 * 1024 * 1024;
    let staged_exe = if asset_name.to_ascii_lowercase().ends_with(".zip") {
        let file = std::fs::File::open(downloaded_path)?;
        let mut archive = zip::ZipArchive::new(file).context("Invalid Windows update zip")?;
        let extract_dir = updates_dir.join("extracted");
        std::fs::create_dir_all(&extract_dir)?;
        let mut remaining_budget = MAX_ZIP_EXTRACT_BYTES;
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
                copy_zip_entry_capped(&mut entry, &mut out_file, &mut remaining_budget)?;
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
    let verify_status = Command::new("codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&new_app)
        .status()
        .context("Failed to verify macOS app bundle signature")?;
    if !verify_status.success() {
        bail!("Downloaded macOS update failed codesign verification");
    }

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
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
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
                browser_download_url: "https://example.com/CrustyFin.exe".into(),
                size: Some(27_000_000),
            },
            GhReleaseAsset {
                name: "CrustyFin-macos-arm64.app.zip".into(),
                browser_download_url: "https://example.com/arm64.zip".into(),
                size: Some(85_000_000),
            },
            GhReleaseAsset {
                name: "CrustyFin-macos-x64.app.zip".into(),
                browser_download_url: "https://example.com/x64.zip".into(),
                size: Some(90_000_000),
            },
            GhReleaseAsset {
                name: "CrustyFin-linux-x86_64.tar.gz".into(),
                browser_download_url: "https://example.com/linux.tar.gz".into(),
                size: Some(32_000_000),
            },
        ];
        let picked = select_platform_app_asset(&assets);
        #[cfg(any(
            target_os = "windows",
            target_os = "macos",
            all(not(any(target_os = "windows", target_os = "macos")), any(target_arch = "x86_64", target_arch = "aarch64"))
        ))]
        assert!(picked.is_some());
        #[cfg(all(
            not(any(target_os = "windows", target_os = "macos")),
            not(any(target_arch = "x86_64", target_arch = "aarch64"))
        ))]
        assert!(picked.is_none());
    }

    #[test]
    fn validate_external_http_url_rejects_dangerous_schemes_and_injections() {
        assert!(validate_external_http_url("https://github.com/denindavis01/CrustyFin/releases").is_ok());
        assert!(validate_external_http_url("http://192.168.2.104:8096").is_ok());
        assert!(validate_external_http_url("file:///C:/Windows/System32/cmd.exe").is_err());
        assert!(validate_external_http_url("javascript:alert(1)").is_err());
        assert!(validate_external_http_url("ms-msdt:/id PCWDiagnostic").is_err());
        assert!(validate_external_http_url("https://github.com/a & calc.exe").is_err());
        assert!(validate_external_http_url("https://user:pass@github.com/x").is_err());
        assert!(validate_external_http_url("").is_err());
    }

    #[test]
    fn sha256_manifest_parser_and_digest_verification_work() {
        let payload = b"crustyfin-release-artifact";
        let actual = sha256_hex(payload);
        let manifest = format!(
            "0000000000000000000000000000000000000000000000000000000000000000  other.zip\n{}  CrustyFin-windows-x86_64.zip\n",
            actual
        );
        assert_eq!(
            parse_expected_sha256(&manifest, "CrustyFin-windows-x86_64.zip").as_deref(),
            Some(actual.as_str())
        );
        assert_eq!(parse_expected_sha256(&manifest, "missing.exe"), None);
    }

    #[test]
    fn public_release_builds_update_info_without_auth_and_sanitizes_urls() {
        let release = GhReleaseResponse {
            tag_name: "v99.0.0".into(),
            html_url: "https://github.com/denindavis01/CrustyFin/releases/tag/v99.0.0".into(),
            published_at: Some("2026-12-04T00:00:00Z".into()),
            assets: vec![
                GhReleaseAsset {
                    name: "CrustyFin.exe".into(),
                    browser_download_url: "https://github.com/denindavis01/CrustyFin/releases/download/v99.0.0/CrustyFin.exe".into(),
                    size: Some(30_000_000),
                },
                GhReleaseAsset {
                    name: "CrustyFin-macos-arm64.app.zip".into(),
                    browser_download_url: "file:///tmp/evil.zip".into(),
                    size: Some(25_000_000),
                },
                GhReleaseAsset {
                    name: "SHA256SUMS.txt".into(),
                    browser_download_url: "https://github.com/denindavis01/CrustyFin/releases/download/v99.0.0/SHA256SUMS.txt".into(),
                    size: Some(256),
                },
            ],
        };
        let info = app_update_from_release(release, "1.0.0");
        assert!(info.update_available);
        assert_eq!(info.latest_tag.as_deref(), Some("v99.0.0"));
        assert_eq!(info.published_at.as_deref(), Some("2026-12-04"));
        assert_eq!(
            info.checksum_asset_url.as_deref(),
            Some("https://github.com/denindavis01/CrustyFin/releases/download/v99.0.0/SHA256SUMS.txt")
        );
        #[cfg(target_os = "windows")]
        assert_eq!(
            info.asset_download_url.as_deref(),
            Some("https://github.com/denindavis01/CrustyFin/releases/download/v99.0.0/CrustyFin.exe")
        );
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        assert_eq!(info.asset_download_url, None);
    }
}

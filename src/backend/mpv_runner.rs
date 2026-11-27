use anyhow::{Context, Result, bail};
use reqwest::header::{ACCEPT, HeaderMap, HeaderValue, USER_AGENT};
use std::path::{Path, PathBuf};
use std::process::Command;

use super::app_updater::{
    GhReleaseAsset, GhReleaseResponse, app_user_agent, configure_hidden_command, is_newer_semver,
};

const MPV_LATEST_RELEASE_API: &str = "https://api.github.com/repos/mpv-player/mpv/releases/latest";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MpvInstallSource {
    Managed,
    Bundled,
    System,
    NotFound,
}

impl MpvInstallSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Managed => "Managed",
            Self::Bundled => "Bundled",
            Self::System => "System",
            Self::NotFound => "Not Installed",
        }
    }
}

#[derive(Debug, Clone)]
pub struct MpvLocalStatus {
    pub path: Option<String>,
    pub source: MpvInstallSource,
    pub version: Option<String>,
    pub managed_dir: PathBuf,
}

#[derive(Debug, Clone)]
pub struct MpvReleaseInfo {
    pub tag_name: String,
    pub asset_name: String,
    pub download_url: String,
    pub size_bytes: Option<u64>,
}

pub fn managed_mpv_dir() -> PathBuf {
    crate::backend::cache::default_cache_dir().join("bin")
}

fn find_managed_mpv_binary() -> Option<String> {
    let dir = managed_mpv_dir();
    #[cfg(target_os = "windows")]
    let candidates = [dir.join("mpv.exe")];
    #[cfg(target_os = "macos")]
    let candidates = [
        dir.join("mpv.app").join("Contents").join("MacOS").join("mpv"),
        dir.join("mpv"),
    ];
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let candidates = [dir.join("mpv")];

    for c in candidates {
        if c.exists() {
            return Some(c.to_string_lossy().into_owned());
        }
    }
    None
}

fn find_bundled_mpv_binary() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;

    #[cfg(target_os = "windows")]
    {
        let sidecar = dir.join("mpv.exe");
        if sidecar.exists() {
            return Some(sidecar.to_string_lossy().into_owned());
        }
    }
    #[cfg(target_os = "macos")]
    {
        let sidecar = dir.join("mpv");
        if sidecar.exists() {
            return Some(sidecar.to_string_lossy().into_owned());
        }
        if let Some(contents_dir) = dir.parent() {
            let bundled_app = contents_dir
                .join("Resources")
                .join("mpv.app")
                .join("Contents")
                .join("MacOS")
                .join("mpv");
            if bundled_app.exists() {
                return Some(bundled_app.to_string_lossy().into_owned());
            }
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let sidecar = dir.join("mpv");
        if sidecar.exists() {
            return Some(sidecar.to_string_lossy().into_owned());
        }
    }

    None
}

fn find_system_mpv_binary() -> Option<String> {
    #[cfg(target_os = "windows")]
    let candidates = [
        r"C:\Program Files\MPV Player\mpv.exe",
        r"C:\Program Files (x86)\mpv-x86_64-pc-windows-msvc\mpv.exe",
        r"C:\Program Files\mpv\mpv.exe",
        r"C:\mpv\mpv.exe",
    ];
    #[cfg(target_os = "macos")]
    let candidates = [
        "/opt/homebrew/bin/mpv",
        "/usr/local/bin/mpv",
        "/Applications/mpv.app/Contents/MacOS/mpv",
        "/opt/local/bin/mpv",
    ];
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let candidates = ["/usr/bin/mpv", "/usr/local/bin/mpv"];

    for c in candidates {
        if Path::new(c).exists() {
            return Some(c.to_string());
        }
    }

    let mut cmd = Command::new("mpv");
    cmd.arg("--version");
    configure_hidden_command(&mut cmd);
    if let Ok(output) = cmd.output() {
        if output.status.success() {
            return Some("mpv".to_string());
        }
    }

    None
}

pub fn find_mpv_binary() -> Option<String> {
    find_managed_mpv_binary()
        .or_else(find_bundled_mpv_binary)
        .or_else(find_system_mpv_binary)
}

fn parse_mpv_version_line(stdout: &str) -> Option<String> {
    let first = stdout.lines().next()?.trim();
    if first.is_empty() {
        return None;
    }
    for tok in first.split_whitespace() {
        let cleaned = tok.trim_start_matches(['v', 'V']);
        if cleaned.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)
            && cleaned.contains('.')
        {
            return Some(format!("v{}", cleaned));
        }
    }
    Some(first.chars().take(40).collect())
}

pub fn probe_mpv_version(bin: &str) -> Option<String> {
    let mut cmd = Command::new(bin);
    cmd.arg("--version");
    configure_hidden_command(&mut cmd);
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    parse_mpv_version_line(&String::from_utf8_lossy(&output.stdout))
}

pub fn detect_mpv_status() -> MpvLocalStatus {
    let managed_dir = managed_mpv_dir();
    if let Some(path) = find_managed_mpv_binary() {
        let version = probe_mpv_version(&path);
        return MpvLocalStatus {
            path: Some(path),
            source: MpvInstallSource::Managed,
            version,
            managed_dir,
        };
    }
    if let Some(path) = find_bundled_mpv_binary() {
        let version = probe_mpv_version(&path);
        return MpvLocalStatus {
            path: Some(path),
            source: MpvInstallSource::Bundled,
            version,
            managed_dir,
        };
    }
    if let Some(path) = find_system_mpv_binary() {
        let version = probe_mpv_version(&path);
        return MpvLocalStatus {
            path: Some(path),
            source: MpvInstallSource::System,
            version,
            managed_dir,
        };
    }

    MpvLocalStatus {
        path: None,
        source: MpvInstallSource::NotFound,
        version: None,
        managed_dir,
    }
}

fn pick_mpv_release_asset(assets: &[GhReleaseAsset]) -> Option<&GhReleaseAsset> {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        assets.iter().find(|a| {
            let l = a.name.to_ascii_lowercase();
            l.starts_with("mpv-")
                && l.contains("x86_64-pc-windows-msvc")
                && !l.contains("pdb")
                && l.ends_with(".zip")
        })
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        assets.iter().find(|a| {
            let l = a.name.to_ascii_lowercase();
            l.starts_with("mpv-")
                && l.contains("aarch64-pc-windows-msvc")
                && !l.contains("pdb")
                && l.ends_with(".zip")
        })
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        assets
            .iter()
            .find(|a| {
                let l = a.name.to_ascii_lowercase();
                l.starts_with("mpv-") && l.contains("macos-15-arm") && l.ends_with(".zip")
            })
            .or_else(|| {
                assets.iter().find(|a| {
                    let l = a.name.to_ascii_lowercase();
                    l.starts_with("mpv-")
                        && l.contains("macos-")
                        && l.contains("-arm")
                        && l.ends_with(".zip")
                })
            })
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        assets
            .iter()
            .find(|a| {
                let l = a.name.to_ascii_lowercase();
                l.starts_with("mpv-") && l.contains("macos-15-intel") && l.ends_with(".zip")
            })
            .or_else(|| {
                assets.iter().find(|a| {
                    let l = a.name.to_ascii_lowercase();
                    l.starts_with("mpv-")
                        && l.contains("macos-")
                        && l.contains("-intel")
                        && l.ends_with(".zip")
                })
            })
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = assets;
        None
    }
}

pub fn mpv_update_available(status: &MpvLocalStatus, latest: &MpvReleaseInfo) -> bool {
    match status.version.as_deref() {
        Some(local) => is_newer_semver(&latest.tag_name, local),
        None => true,
    }
}

pub async fn check_latest_mpv_release() -> Result<MpvReleaseInfo> {
    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static(app_user_agent()));
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("application/vnd.github+json"),
    );

    let client = crate::http::build_reqwest_client(Some(std::time::Duration::from_secs(15)));
    let resp = client
        .get(MPV_LATEST_RELEASE_API)
        .headers(headers)
        .send()
        .await
        .context("Failed reaching mpv-player/mpv on GitHub")?;

    if !resp.status().is_success() {
        bail!("GitHub MPV release check failed (HTTP {})", resp.status());
    }

    let release: GhReleaseResponse = resp
        .json()
        .await
        .context("Invalid MPV release metadata JSON")?;
    let asset = pick_mpv_release_asset(&release.assets)
        .context("No compatible MPV archive found for this OS/architecture")?;

    Ok(MpvReleaseInfo {
        tag_name: release.tag_name,
        asset_name: asset.name.clone(),
        download_url: asset.browser_download_url.clone(),
        size_bytes: asset.size,
    })
}

pub async fn install_or_update_mpv(release: &MpvReleaseInfo) -> Result<MpvLocalStatus> {
    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static(app_user_agent()));

    let client = crate::http::build_reqwest_client(Some(std::time::Duration::from_secs(300)));
    let resp = client
        .get(&release.download_url)
        .headers(headers)
        .send()
        .await
        .context("Failed downloading MPV archive")?;

    if !resp.status().is_success() {
        bail!("MPV download failed (HTTP {})", resp.status());
    }

    let bytes = resp.bytes().await.context("Failed reading MPV download")?;
    let cache_root = crate::backend::cache::default_cache_dir();
    let tmp_dir = cache_root.join("mpv_tmp");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir)?;

    let archive_path = tmp_dir.join(&release.asset_name);
    std::fs::write(&archive_path, &bytes)?;

    let install_res = {
        #[cfg(target_os = "windows")]
        {
            install_windows_mpv_zip(&archive_path, &tmp_dir)
        }
        #[cfg(target_os = "macos")]
        {
            install_macos_mpv_zip(&archive_path, &tmp_dir)
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            bail!("Managed MPV installation is not configured for this OS; install `mpv` via your package manager.")
        }
    };

    let _ = std::fs::remove_dir_all(&tmp_dir);
    install_res?;
    Ok(detect_mpv_status())
}

#[cfg(target_os = "windows")]
fn install_windows_mpv_zip(zip_path: &Path, tmp_dir: &Path) -> Result<()> {
    let staging = tmp_dir.join("extracted");
    std::fs::create_dir_all(&staging)?;

    let file = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file).context("Invalid Windows MPV zip archive")?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let out = staging.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
        } else {
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut f = std::fs::File::create(&out)?;
            std::io::copy(&mut entry, &mut f)?;
        }
    }

    let staged_mpv = staging.join("mpv.exe");
    if !staged_mpv.exists() {
        bail!("Extracted archive is missing mpv.exe");
    }

    let target_dir = managed_mpv_dir();
    std::fs::create_dir_all(&target_dir)?;

    for entry in std::fs::read_dir(&staging)? {
        let entry = entry?;
        let src = entry.path();
        let dst = target_dir.join(entry.file_name());
        if src.is_file() {
            std::fs::copy(&src, &dst).with_context(|| {
                format!(
                    "Failed updating {} (close any running MPV player window and retry)",
                    dst.display()
                )
            })?;
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn install_macos_mpv_zip(zip_path: &Path, tmp_dir: &Path) -> Result<()> {
    let staging = tmp_dir.join("extracted");
    std::fs::create_dir_all(&staging)?;

    let file = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file).context("Invalid macOS MPV zip archive")?;
    let mut tar_gz_path: Option<PathBuf> = None;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        if rel
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.ends_with(".tar.gz"))
            .unwrap_or(false)
        {
            let out = tmp_dir.join(rel.file_name().unwrap());
            let mut f = std::fs::File::create(&out)?;
            std::io::copy(&mut entry, &mut f)?;
            tar_gz_path = Some(out);
            break;
        }
    }

    let tar_path = tar_gz_path.context("macOS MPV zip did not contain mpv.tar.gz")?;
    let tar_status = Command::new("tar")
        .args(["-xzf"])
        .arg(&tar_path)
        .arg("-C")
        .arg(&staging)
        .status()
        .context("Failed executing tar to unpack mpv.app")?;
    if !tar_status.success() {
        bail!("tar failed with {}", tar_status);
    }

    let staged_app = staging.join("mpv.app");
    if !staged_app.exists() {
        bail!("Unpacked MPV tarball did not contain mpv.app");
    }
    let _ = Command::new("xattr")
        .args(["-cr"])
        .arg(&staged_app)
        .status();

    let target_dir = managed_mpv_dir();
    std::fs::create_dir_all(&target_dir)?;
    let dest_app = target_dir.join("mpv.app");
    if dest_app.exists() {
        std::fs::remove_dir_all(&dest_app).context("Failed removing previous managed mpv.app")?;
    }

    let ditto_status = Command::new("ditto")
        .arg(&staged_app)
        .arg(&dest_app)
        .status()
        .context("Failed copying mpv.app into Application Support")?;
    if !ditto_status.success() {
        bail!("ditto copy failed with {}", ditto_status);
    }

    Ok(())
}

pub fn spawn_mpv(
    stream_url: &str,
    title: &str,
    start_seconds: Option<u64>,
    hwdec: Option<&str>,
    token: Option<&str>,
    audio_id: Option<&str>,
    subtitle_id: Option<&str>,
    audio_lang: Option<&str>,
    subtitle_lang: Option<&str>,
    cache_size: Option<&str>,
    passthrough: Option<bool>,
) -> std::result::Result<String, String> {
    let mpv_path = find_mpv_binary().ok_or_else(|| {
        #[cfg(target_os = "macos")]
        {
            "MPV executable not found. Install it from Settings -> MPV Engine & Hardware, or via `brew install mpv`.".to_string()
        }
        #[cfg(target_os = "windows")]
        {
            "MPV executable not found. Install it from Settings -> MPV Engine & Hardware.".to_string()
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            "MPV executable not found. Install `mpv` and ensure it is in your PATH.".to_string()
        }
    })?;

    let mut cmd = Command::new(&mpv_path);
    cmd.arg(stream_url);
    cmd.arg(format!("--title=CrustyFin - {}", title));
    cmd.arg("--force-window=immediate");
    cmd.arg(format!("--hwdec={}", hwdec.unwrap_or("auto-safe")));
    #[cfg(target_os = "windows")]
    cmd.arg(r"--input-ipc-server=\\.\pipe\crustyfin-mpv");
    #[cfg(not(target_os = "windows"))]
    cmd.arg(format!(
        "--input-ipc-server={}",
        std::env::temp_dir()
            .join("crustyfin-mpv.sock")
            .to_string_lossy()
    ));
    cmd.arg("--cache=yes");

    let cache_mb = cache_size.unwrap_or("512");
    cmd.arg(format!("--demuxer-max-bytes={}M", cache_mb));
    cmd.arg("--demuxer-readahead-secs=60");

    if passthrough.unwrap_or(false) {
        cmd.arg("--audio-spdif=ac3,dts,eac3,truehd,dtshd");
    }

    if let Some(sec) = start_seconds {
        if sec > 0 {
            cmd.arg(format!("--start={}", sec));
        }
    }

    if let Some(aid) = audio_id {
        if !aid.trim().is_empty() {
            cmd.arg(format!("--aid={}", aid.trim()));
        }
    }

    if let Some(sid) = subtitle_id {
        if !sid.trim().is_empty() {
            cmd.arg(format!("--sid={}", sid.trim()));
        }
    }

    if let Some(alang) = audio_lang {
        if !alang.trim().is_empty() {
            cmd.arg(format!("--alang={}", alang.trim()));
        }
    }

    if let Some(slang) = subtitle_lang {
        if !slang.trim().is_empty() {
            cmd.arg(format!("--slang={}", slang.trim()));
        }
    }

    if let Some(t) = token {
        let dev_id = crate::backend::normalizer::device_id_for_server(stream_url);
        let dev_name = crate::backend::normalizer::client_device_name();
        cmd.arg(format!(
            "--http-header-fields=X-Emby-Token: {0},Authorization: MediaBrowser Client=\"CrustyFin\", Device=\"{1}\", DeviceId=\"{2}\", Version=\"{3}\", Token=\"{0}\"",
            t, dev_name, dev_id, env!("CARGO_PKG_VERSION")
        ));
    }

    cmd.spawn()
        .map_err(|e| format!("Failed to spawn MPV: {:#}", e))?;

    Ok(format!("MPV spawned successfully using {}", mpv_path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mpv_version_output() {
        assert_eq!(
            parse_mpv_version_line("mpv v0.42.0 Copyright © 2000-2026\nbuilt on Nov 5 2026"),
            Some("v0.42.0".to_string())
        );
        assert_eq!(
            parse_mpv_version_line("mpv 0.39.0-dirty Copyright"),
            Some("v0.39.0-dirty".to_string())
        );
    }

    #[test]
    fn picks_official_mpv_asset_for_target() {
        let assets = vec![
            GhReleaseAsset {
                name: "mpv-v0.42.0-x86_64-pc-windows-msvc-pdb.zip".into(),
                url: String::new(),
                browser_download_url: "https://example.com/pdb.zip".into(),
                size: None,
            },
            GhReleaseAsset {
                name: "mpv-v0.42.0-x86_64-pc-windows-msvc.zip".into(),
                url: String::new(),
                browser_download_url: "https://example.com/win.zip".into(),
                size: Some(28_696_222),
            },
            GhReleaseAsset {
                name: "mpv-v0.42.0-macos-15-arm.zip".into(),
                url: String::new(),
                browser_download_url: "https://example.com/mac-arm.zip".into(),
                size: Some(48_835_385),
            },
            GhReleaseAsset {
                name: "mpv-v0.42.0-macos-15-intel.zip".into(),
                url: String::new(),
                browser_download_url: "https://example.com/mac-intel.zip".into(),
                size: Some(53_343_668),
            },
        ];
        let picked = pick_mpv_release_asset(&assets);
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        assert!(picked.is_some());
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        assert!(picked.is_none());
    }
}

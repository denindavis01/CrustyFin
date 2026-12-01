use anyhow::{Context, Result, bail};
use reqwest::header::{ACCEPT, HeaderMap, HeaderValue, USER_AGENT};
use std::path::{Path, PathBuf};
use std::process::Command;

use super::app_updater::{
    GhReleaseAsset, GhReleaseResponse, app_user_agent, configure_hidden_command, is_newer_semver,
};
use super::models::MpvEngineSettings;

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedSystemPlayer {
    pub id: String,
    pub name: String,
    pub path: String,
    pub version: Option<String>,
}

#[derive(Debug, Clone)]
pub struct InbuiltLibMpvStatus {
    pub available: bool,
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

pub fn detect_system_players() -> Vec<DetectedSystemPlayer> {
    let mut found = Vec::new();

    if let Some(mpv_path) = find_mpv_binary() {
        let ver = probe_mpv_version(&mpv_path);
        found.push(DetectedSystemPlayer {
            id: "mpv".to_string(),
            name: "MPV Player".to_string(),
            path: mpv_path,
            version: ver,
        });
    }

    #[cfg(target_os = "windows")]
    {
        let extra: [(&str, &str, &[&str]); 3] = [
            (
                "vlc",
                "VLC Media Player",
                &[
                    r"C:\Program Files\VideoLAN\VLC\vlc.exe",
                    r"C:\Program Files (x86)\VideoLAN\VLC\vlc.exe",
                ],
            ),
            (
                "mpc-hc",
                "MPC-HC",
                &[
                    r"C:\Program Files\MPC-HC\mpc-hc64.exe",
                    r"C:\Program Files (x86)\MPC-HC\mpc-hc.exe",
                    r"C:\Program Files\K-Lite Codec Pack\MPC-HC64\mpc-hc64.exe",
                ],
            ),
            (
                "potplayer",
                "PotPlayer",
                &[
                    r"C:\Program Files\DAUM\PotPlayer\PotPlayerMini64.exe",
                    r"C:\Program Files (x86)\DAUM\PotPlayer\PotPlayerMini.exe",
                ],
            ),
        ];
        for (id, name, paths) in extra {
            if let Some(p) = paths.iter().find(|p| Path::new(p).exists()) {
                found.push(DetectedSystemPlayer {
                    id: id.to_string(),
                    name: name.to_string(),
                    path: (*p).to_string(),
                    version: None,
                });
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        let extra: [(&str, &str, &[&str]); 3] = [
            (
                "iina",
                "IINA",
                &[
                    "/Applications/IINA.app/Contents/MacOS/iina-cli",
                    "/Applications/IINA.app",
                ],
            ),
            (
                "vlc",
                "VLC Media Player",
                &[
                    "/Applications/VLC.app/Contents/MacOS/VLC",
                    "/Applications/VLC.app",
                ],
            ),
            (
                "quicktime",
                "QuickTime Player",
                &["/System/Applications/QuickTime Player.app"],
            ),
        ];
        for (id, name, paths) in extra {
            if let Some(p) = paths.iter().find(|p| Path::new(p).exists()) {
                found.push(DetectedSystemPlayer {
                    id: id.to_string(),
                    name: name.to_string(),
                    path: (*p).to_string(),
                    version: None,
                });
            }
        }
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        for (id, name, bin) in [
            ("vlc", "VLC Media Player", "vlc"),
            ("celluloid", "Celluloid", "celluloid"),
            ("smplayer", "SMPlayer", "smplayer"),
        ] {
            let mut cmd = Command::new("which");
            cmd.arg(bin);
            configure_hidden_command(&mut cmd);
            if let Ok(out) = cmd.output() {
                if out.status.success() {
                    let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !p.is_empty() {
                        found.push(DetectedSystemPlayer {
                            id: id.to_string(),
                            name: name.to_string(),
                            path: p,
                            version: None,
                        });
                    }
                }
            }
        }
    }

    found
}

pub fn find_libmpv_library() -> Option<(PathBuf, MpvInstallSource)> {
    let dir = managed_mpv_dir();
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));

    #[cfg(target_os = "windows")]
    {
        let managed = dir.join("libmpv-2.dll");
        if managed.exists() {
            return Some((managed, MpvInstallSource::Managed));
        }
        if let Some(ed) = exe_dir.as_ref() {
            let bundled = ed.join("libmpv-2.dll");
            if bundled.exists() {
                return Some((bundled, MpvInstallSource::Bundled));
            }
        }
        for sys in [
            r"C:\Program Files\MPV Player\libmpv-2.dll",
            r"C:\Program Files\mpv\libmpv-2.dll",
            r"C:\mpv\libmpv-2.dll",
        ] {
            let p = PathBuf::from(sys);
            if p.exists() {
                return Some((p, MpvInstallSource::System));
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        for name in ["libmpv.2.dylib", "libmpv.dylib"] {
            let m = dir.join(name);
            if m.exists() {
                return Some((m, MpvInstallSource::Managed));
            }
        }
        if let Some(ed) = exe_dir.as_ref() {
            for name in ["libmpv.2.dylib", "libmpv.dylib"] {
                let b = ed.join(name);
                if b.exists() {
                    return Some((b, MpvInstallSource::Bundled));
                }
            }
            if let Some(contents) = ed.parent() {
                let fw = contents.join("Frameworks").join("libmpv.2.dylib");
                if fw.exists() {
                    return Some((fw, MpvInstallSource::Bundled));
                }
            }
        }
        for sys in [
            "/opt/homebrew/lib/libmpv.2.dylib",
            "/opt/homebrew/lib/libmpv.dylib",
            "/opt/homebrew/opt/mpv/lib/libmpv.2.dylib",
            "/usr/local/lib/libmpv.2.dylib",
            "/usr/local/lib/libmpv.dylib",
            "/usr/local/opt/mpv/lib/libmpv.2.dylib",
            "/Applications/IINA.app/Contents/Frameworks/libmpv.2.dylib",
        ] {
            let p = PathBuf::from(sys);
            if p.exists() {
                return Some((p, MpvInstallSource::System));
            }
        }
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        for name in ["libmpv.so.2", "libmpv.so"] {
            let m = dir.join(name);
            if m.exists() {
                return Some((m, MpvInstallSource::Managed));
            }
            if let Some(ed) = exe_dir.as_ref() {
                let b = ed.join(name);
                if b.exists() {
                    return Some((b, MpvInstallSource::Bundled));
                }
            }
        }
        for sys in [
            "/usr/lib/libmpv.so.2",
            "/usr/lib/x86_64-linux-gnu/libmpv.so.2",
            "/usr/lib/aarch64-linux-gnu/libmpv.so.2",
            "/usr/local/lib/libmpv.so.2",
        ] {
            let p = PathBuf::from(sys);
            if p.exists() {
                return Some((p, MpvInstallSource::System));
            }
        }
    }

    None
}

pub fn detect_libmpv_status() -> InbuiltLibMpvStatus {
    let managed_dir = managed_mpv_dir();
    let version_marker = std::fs::read_to_string(managed_dir.join(".libmpv-version"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if let Some((path, source)) = find_libmpv_library() {
        let ver = if source == MpvInstallSource::Managed {
            version_marker.or_else(|| find_mpv_binary().and_then(|b| probe_mpv_version(&b)))
        } else {
            find_mpv_binary().and_then(|b| probe_mpv_version(&b))
        };
        return InbuiltLibMpvStatus {
            available: true,
            path: Some(path.to_string_lossy().into_owned()),
            source,
            version: ver,
            managed_dir,
        };
    }

    InbuiltLibMpvStatus {
        available: false,
        path: None,
        source: MpvInstallSource::NotFound,
        version: None,
        managed_dir,
    }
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

pub async fn check_latest_libmpv_release() -> Result<MpvReleaseInfo> {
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
        bail!("GitHub libmpv release check failed (HTTP {})", resp.status());
    }

    let release: GhReleaseResponse = resp
        .json()
        .await
        .context("Invalid libmpv release metadata JSON")?;

    #[cfg(target_os = "windows")]
    let asset = pick_libmpv_windows_asset(&release.assets)
        .context("No compatible official libmpv package found for Windows")?;

    #[cfg(not(target_os = "windows"))]
    let asset = pick_mpv_release_asset(&release.assets)
        .context("No compatible official MPV archive found")?;

    Ok(MpvReleaseInfo {
        tag_name: release.tag_name,
        asset_name: asset.name.clone(),
        download_url: asset.browser_download_url.clone(),
        size_bytes: asset.size,
    })
}

#[cfg(target_os = "windows")]
fn pick_libmpv_windows_asset(assets: &[GhReleaseAsset]) -> Option<&GhReleaseAsset> {
    #[cfg(target_arch = "x86_64")]
    let arch = "x86_64-w64-mingw32";
    #[cfg(target_arch = "aarch64")]
    let arch = "aarch64-w64-mingw32";
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    let arch = "x86_64-w64-mingw32";

    assets
        .iter()
        .find(|a| {
            let l = a.name.to_ascii_lowercase();
            l.starts_with("libmpv-") && l.contains(arch) && l.contains("-lgpl") && l.ends_with(".zip")
        })
        .or_else(|| {
            assets.iter().find(|a| {
                let l = a.name.to_ascii_lowercase();
                l.starts_with("libmpv-") && l.contains(arch) && l.ends_with(".zip")
            })
        })
}

pub async fn install_or_update_libmpv(release: &MpvReleaseInfo) -> Result<InbuiltLibMpvStatus> {
    #[cfg(target_os = "windows")]
    {
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static(app_user_agent()));
        let client = crate::http::build_reqwest_client(Some(std::time::Duration::from_secs(300)));
        let resp = client
            .get(&release.download_url)
            .headers(headers)
            .send()
            .await
            .context("Failed downloading official libmpv package")?;
        if !resp.status().is_success() {
            bail!("libmpv download failed (HTTP {})", resp.status());
        }
        let bytes = resp.bytes().await.context("Failed reading libmpv download")?;
        let cursor = std::io::Cursor::new(bytes.as_ref());
        let mut archive = zip::ZipArchive::new(cursor).context("Invalid libmpv zip archive")?;

        let target_dir = managed_mpv_dir();
        std::fs::create_dir_all(&target_dir)?;
        let mut extracted_dll = false;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;
            let name = entry.name().to_string();
            if name.eq_ignore_ascii_case("libmpv-2.dll") || name.ends_with("/libmpv-2.dll") {
                let out_path = target_dir.join("libmpv-2.dll");
                let mut f = std::fs::File::create(&out_path).with_context(|| {
                    format!(
                        "Failed writing {} (stop inbuilt video playback first and retry)",
                        out_path.display()
                    )
                })?;
                std::io::copy(&mut entry, &mut f)?;
                extracted_dll = true;
                break;
            }
        }
        if !extracted_dll {
            bail!("Official archive did not contain libmpv-2.dll");
        }
        let _ = std::fs::write(target_dir.join(".libmpv-version"), &release.tag_name);
        return Ok(detect_libmpv_status());
    }

    #[cfg(target_os = "macos")]
    {
        let brew = ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
            .into_iter()
            .find(|p| Path::new(p).exists())
            .map(str::to_string)
            .unwrap_or_else(|| "brew".to_string());
        let out = Command::new(&brew)
            .args(["install", "mpv"])
            .output()
            .context("Failed invoking Homebrew (`brew install mpv`) for libmpv")?;
        if !out.status.success() {
            let _ = Command::new(&brew).args(["upgrade", "mpv"]).output();
        }
        let status = detect_libmpv_status();
        if !status.available {
            bail!(
                "Could not locate libmpv.2.dylib after Homebrew step. Install via `brew install mpv` in Terminal."
            );
        }
        let _ = std::fs::write(managed_mpv_dir().join(".libmpv-version"), &release.tag_name);
        return Ok(status);
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = release;
        bail!("Install `libmpv` via your system package manager (e.g. `sudo apt install libmpv2`).")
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

#[allow(clippy::too_many_arguments)]
pub fn spawn_external_player(
    settings: &MpvEngineSettings,
    stream_url: &str,
    title: &str,
    start_seconds: Option<u64>,
    token: Option<&str>,
    audio_id: Option<&str>,
    subtitle_id: Option<&str>,
    audio_lang: Option<&str>,
    subtitle_lang: Option<&str>,
) -> std::result::Result<String, String> {
    let pref = settings.external_player_id.trim();
    if pref.eq_ignore_ascii_case("custom") {
        let custom = settings.custom_player_path.trim();
        if custom.is_empty() {
            return Err("Custom external player path is empty. Set it in Settings -> MPV Engine.".to_string());
        }
        let lower = custom.to_ascii_lowercase();
        if lower.ends_with("mpv.exe") || lower.ends_with("/mpv") || lower == "mpv" {
            return spawn_mpv_at(
                custom,
                stream_url,
                title,
                start_seconds,
                Some(&settings.hwdec),
                token,
                audio_id,
                subtitle_id,
                audio_lang,
                subtitle_lang,
                Some(&settings.cache_size),
                Some(settings.audio_passthrough),
            );
        }
        let mut cmd = Command::new(custom);
        cmd.arg(stream_url);
        cmd.spawn()
            .map_err(|e| format!("Failed launching custom player ({}): {:#}", custom, e))?;
        return Ok(format!("Launched custom player {}", custom));
    }

    let detected = detect_system_players();
    let chosen = if pref.is_empty() || pref.eq_ignore_ascii_case("auto") {
        detected.first().cloned()
    } else {
        detected
            .iter()
            .find(|p| p.id.eq_ignore_ascii_case(pref))
            .cloned()
            .or_else(|| detected.first().cloned())
    };

    let Some(player) = chosen else {
        return Err(
            "No system media player found (checked MPV, VLC, MPC-HC, PotPlayer, IINA). Install MPV/VLC or switch to Inbuilt Player in Settings.".to_string()
        );
    };

    match player.id.as_str() {
        "mpv" => spawn_mpv_at(
            &player.path,
            stream_url,
            title,
            start_seconds,
            Some(&settings.hwdec),
            token,
            audio_id,
            subtitle_id,
            audio_lang,
            subtitle_lang,
            Some(&settings.cache_size),
            Some(settings.audio_passthrough),
        ),
        "vlc" => {
            let mut cmd = Command::new(&player.path);
            cmd.arg(stream_url);
            cmd.arg(format!("--meta-title=CrustyFin - {}", title));
            if let Some(sec) = start_seconds {
                if sec > 0 {
                    cmd.arg(format!("--start-time={}", sec));
                }
            }
            cmd.spawn()
                .map_err(|e| format!("Failed launching VLC: {:#}", e))?;
            Ok(format!("VLC launched via {}", player.path))
        }
        "mpc-hc" => {
            let mut cmd = Command::new(&player.path);
            cmd.arg(stream_url);
            if let Some(sec) = start_seconds {
                if sec > 0 {
                    cmd.arg("/start");
                    cmd.arg((sec * 1000).to_string());
                }
            }
            cmd.spawn()
                .map_err(|e| format!("Failed launching MPC-HC: {:#}", e))?;
            Ok(format!("MPC-HC launched via {}", player.path))
        }
        "potplayer" => {
            let mut cmd = Command::new(&player.path);
            cmd.arg(stream_url);
            cmd.spawn()
                .map_err(|e| format!("Failed launching PotPlayer: {:#}", e))?;
            Ok(format!("PotPlayer launched via {}", player.path))
        }
        "iina" => {
            if player.path.ends_with(".app") {
                Command::new("open")
                    .args(["-a", &player.path, stream_url])
                    .spawn()
                    .map_err(|e| format!("Failed launching IINA: {:#}", e))?;
            } else {
                let mut cmd = Command::new(&player.path);
                cmd.arg("--no-stdin");
                cmd.arg(stream_url);
                if let Some(sec) = start_seconds {
                    if sec > 0 {
                        cmd.arg(format!("--mpv-start={}", sec));
                    }
                }
                cmd.spawn()
                    .map_err(|e| format!("Failed launching IINA CLI: {:#}", e))?;
            }
            Ok(format!("IINA launched via {}", player.path))
        }
        "quicktime" => {
            Command::new("open")
                .args(["-a", "QuickTime Player", stream_url])
                .spawn()
                .map_err(|e| format!("Failed launching QuickTime Player: {:#}", e))?;
            Ok("QuickTime Player launched".to_string())
        }
        _ => {
            Command::new(&player.path)
                .arg(stream_url)
                .spawn()
                .map_err(|e| format!("Failed launching {}: {:#}", player.name, e))?;
            Ok(format!("{} launched", player.name))
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_mpv_at(
    mpv_path: &str,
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
    let mut cmd = Command::new(mpv_path);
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
        cmd.arg(format!("--http-header-fields=X-Emby-Token: {}", t));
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

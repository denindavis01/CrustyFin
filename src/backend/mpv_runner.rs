use anyhow::{Context, Result, bail};
use crate::i18n::tr;
use reqwest::header::{ACCEPT, HeaderMap, HeaderValue, USER_AGENT};
#[cfg(any(target_os = "windows", target_os = "macos"))]
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::app_updater::{
    GhReleaseAsset, GhReleaseResponse, app_user_agent, configure_hidden_command, is_newer_semver,
    read_body_capped, release_download_client, validate_release_asset_url,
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
            Self::Managed => tr("Managed"),
            Self::Bundled => tr("Bundled"),
            Self::System => tr("System"),
            Self::NotFound => tr("Not Installed"),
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
    // Settings installs mpv's own macOS builds, which can't run before macOS 15.
    #[cfg(target_os = "macos")]
    if !macos_runs_mpv_builds() {
        return None;
    }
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
        if let Some(contents_dir) = dir.parent()
            && macos_runs_mpv_builds()
        {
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

/// mpv's own macOS builds, both the mpv.app bundled for the external player (the `macos-15-*`
/// assets pinned in release.yml, whose minimum CI checks against this) and the ones Settings
/// downloads, need macOS 15 or later; older systems can't load them. There CrustyFin uses an mpv
/// the user installed another way. The in-app player's libmpv runs on macOS 11 and later.
#[cfg(target_os = "macos")]
const MPV_BUILDS_MIN_MACOS: u64 = 15;

/// Shown when Settings is asked to install mpv on a Mac too old for mpv's builds.
#[cfg(target_os = "macos")]
const MPV_BUILDS_NEED_NEWER_MACOS: &str = "mpv's macOS builds need macOS 15 or later. Install mpv \
     another way (for example MacPorts: sudo port install mpv) or use the in-app player.";

#[cfg(target_os = "macos")]
fn macos_runs_mpv_builds() -> bool {
    use cocoa::base::nil;
    use cocoa::foundation::{NSOperatingSystemVersion, NSProcessInfo};

    static RUNS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *RUNS.get_or_init(|| unsafe {
        let info = NSProcessInfo::processInfo(nil);
        info == nil
            || info.isOperatingSystemAtLeastVersion(NSOperatingSystemVersion::new(
                MPV_BUILDS_MIN_MACOS,
                0,
                0,
            ))
    })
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
    if let Ok(output) = cmd.output()
        && output.status.success() {
            return Some("mpv".to_string());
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
        let extra: [(&str, &str, &[&str]); 4] = [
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
            // After PotPlayer, which Auto picked before MPC-BE was found.
            (
                "mpc-be",
                "MPC-BE",
                &[
                    r"C:\Program Files\MPC-BE\mpc-be64.exe",
                    r"C:\Program Files\MPC-BE x64\mpc-be64.exe",
                    r"C:\Program Files (x86)\MPC-BE\mpc-be.exe",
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

const LINUX_LIBMPV_HINT: &str = "Install libmpv with your package manager: `sudo apt install libmpv2` (Debian/Ubuntu), `sudo dnf install mpv-libs` (Fedora) or `sudo pacman -S mpv` (Arch).";

/// How to get libmpv where CrustyFin can't install it itself: on Linux it comes from the
/// distribution's packages, so there is no release to check or download. `None` elsewhere.
pub fn libmpv_package_hint() -> Option<&'static str> {
    (!cfg!(any(target_os = "windows", target_os = "macos"))).then(|| crate::i18n::tr(LINUX_LIBMPV_HINT))
}

pub fn find_libmpv_library() -> Option<(PathBuf, MpvInstallSource)> {
    libmpv_candidates().into_iter().next()
}

/// Every libmpv on this machine, most preferred first. The player loads the first one that
/// works, so a broken copy doesn't hide a good one further down the list.
pub fn libmpv_candidates() -> Vec<(PathBuf, MpvInstallSource)> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    libmpv_search_paths(std::env::consts::OS, &managed_mpv_dir(), exe_dir.as_deref())
        .into_iter()
        .filter(|(path, _)| path.exists())
        .collect()
}

/// Where libmpv may be on `os`, most preferred first: the copy CrustyFin installed, then one
/// shipped with the app, then the system's.
fn libmpv_search_paths(
    os: &str,
    managed: &Path,
    exe_dir: Option<&Path>,
) -> Vec<(PathBuf, MpvInstallSource)> {
    let mut paths = Vec::new();
    match os {
        "windows" => {
            paths.push((managed.join("libmpv-2.dll"), MpvInstallSource::Managed));
            if let Some(ed) = exe_dir {
                paths.push((ed.join("libmpv-2.dll"), MpvInstallSource::Bundled));
            }
            for sys in [
                r"C:\Program Files\MPV Player\libmpv-2.dll",
                r"C:\Program Files\mpv\libmpv-2.dll",
                r"C:\mpv\libmpv-2.dll",
            ] {
                paths.push((PathBuf::from(sys), MpvInstallSource::System));
            }
        }
        "macos" => {
            for name in ["libmpv.2.dylib", "libmpv.dylib"] {
                paths.push((managed.join(name), MpvInstallSource::Managed));
            }
            // Homebrew's copy comes before the one in the app: it's a newer mpv, Settings installs
            // and updates it, and Macs that already play with it keep doing so.
            // Not IINA's copy (IINA.app/Contents/Frameworks/libmpv.2.dylib): it finds FFmpeg and
            // its other libraries through IINA's own executable (@executable_path/../Frameworks),
            // so it can't load inside any other app.
            for sys in [
                "/opt/homebrew/lib/libmpv.2.dylib",
                "/opt/homebrew/lib/libmpv.dylib",
                "/opt/homebrew/opt/mpv/lib/libmpv.2.dylib",
                "/usr/local/lib/libmpv.2.dylib",
                "/usr/local/lib/libmpv.dylib",
                "/usr/local/opt/mpv/lib/libmpv.2.dylib",
            ] {
                paths.push((PathBuf::from(sys), MpvInstallSource::System));
            }
            // The release build ships libmpv.dylib and its libraries in Contents/Frameworks.
            if let Some(ed) = exe_dir {
                for name in ["libmpv.2.dylib", "libmpv.dylib"] {
                    paths.push((ed.join(name), MpvInstallSource::Bundled));
                }
                if let Some(contents) = ed.parent() {
                    for name in ["libmpv.dylib", "libmpv.2.dylib"] {
                        let fw = contents.join("Frameworks").join(name);
                        paths.push((fw, MpvInstallSource::Bundled));
                    }
                }
            }
        }
        _ => {
            for name in ["libmpv.so.2", "libmpv.so"] {
                paths.push((managed.join(name), MpvInstallSource::Managed));
                if let Some(ed) = exe_dir {
                    paths.push((ed.join(name), MpvInstallSource::Bundled));
                }
            }
            // Arch and Debian/Ubuntu (multiarch) put it under /usr/lib, Fedora and openSUSE under
            // /usr/lib64.
            for sys in [
                "/usr/lib/libmpv.so.2",
                "/usr/lib64/libmpv.so.2",
                "/usr/lib/x86_64-linux-gnu/libmpv.so.2",
                "/usr/lib/aarch64-linux-gnu/libmpv.so.2",
                "/usr/local/lib/libmpv.so.2",
            ] {
                paths.push((PathBuf::from(sys), MpvInstallSource::System));
            }
        }
    }
    paths
}

pub fn detect_libmpv_status() -> InbuiltLibMpvStatus {
    let managed_dir = managed_mpv_dir();
    let version_marker = std::fs::read_to_string(managed_dir.join(".libmpv-version"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if let Some((path, source)) = find_libmpv_library() {
        let probed = || find_mpv_binary().and_then(|b| probe_mpv_version(&b));
        let ver = match source {
            MpvInstallSource::Managed => version_marker.or_else(probed),
            MpvInstallSource::Bundled => bundled_libmpv_version(&path).or_else(probed),
            _ => probed(),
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

/// The mpv version a release build recorded for the libmpv it ships: `.libmpv-version` beside the
/// library (Windows), or `Contents/Resources/libmpv-version` in a Mac app, whose Frameworks folder
/// may only hold code. The external mpv a release ships can be another version (the Mac's mpv.app
/// is newer, and Settings can update mpv on its own), so probing that would misreport the library.
fn bundled_libmpv_version(lib: &Path) -> Option<String> {
    let dir = lib.parent()?;
    let marker = if dir.ends_with("Frameworks") {
        dir.parent()?.join("Resources").join("libmpv-version")
    } else {
        dir.join(".libmpv-version")
    };
    let version = std::fs::read_to_string(marker).ok()?;
    Some(version.trim().to_string()).filter(|v| !v.is_empty())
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

/// Hard ceiling for an mpv / libmpv release archive (current assets are ~30-70 MB).
const MAX_MPV_ARCHIVE_BYTES: u64 = 512 * 1024 * 1024;

/// Download a GitHub release asset: https GitHub hosts only (every redirect hop included) and the
/// body is never buffered past the size GitHub advertised or [`MAX_MPV_ARCHIVE_BYTES`].
async fn download_release_archive(release: &MpvReleaseInfo, what: &str) -> Result<Vec<u8>> {
    let url = validate_release_asset_url(&release.download_url)?;
    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static(app_user_agent()));
    let resp = release_download_client(std::time::Duration::from_secs(300))
        .get(&url)
        .headers(headers)
        .send()
        .await
        .with_context(|| format!("Failed downloading {}", what))?;
    if !resp.status().is_success() {
        bail!("{} download failed (HTTP {})", what, resp.status());
    }
    let cap = release
        .size_bytes
        .filter(|n| *n > 0)
        .map_or(MAX_MPV_ARCHIVE_BYTES, |n| n.min(MAX_MPV_ARCHIVE_BYTES));
    read_body_capped(resp, cap, what).await
}

/// True when `head` (the first bytes of a file) is a PE image flagged as a DLL.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn is_pe_dll_image(head: &[u8]) -> bool {
    const IMAGE_FILE_DLL: u16 = 0x2000;
    if head.len() < 0x40 || &head[..2] != b"MZ" {
        return false;
    }
    let pe = u32::from_le_bytes([head[0x3C], head[0x3D], head[0x3E], head[0x3F]]) as usize;
    let Some(coff_end) = pe.checked_add(24) else {
        return false;
    };
    if head.len() < coff_end || &head[pe..pe + 4] != b"PE\0\0" {
        return false;
    }
    let characteristics = u16::from_le_bytes([head[pe + 22], head[pe + 23]]);
    characteristics & IMAGE_FILE_DLL != 0
}

/// Move a fully written and verified `staged` file over `dest` without ever leaving `dest`
/// truncated. If `dest` is in use (a loaded DLL or running exe can be renamed but not replaced on
/// Windows) it is moved aside to `<dest>.old` first; the new file takes effect on next load.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn replace_file_atomically(staged: &Path, dest: &Path) -> Result<()> {
    if std::fs::rename(staged, dest).is_ok() {
        return Ok(());
    }
    let mut old = dest.as_os_str().to_owned();
    old.push(".old");
    let old = PathBuf::from(old);
    let _ = std::fs::remove_file(&old);
    if dest.exists() {
        std::fs::rename(dest, &old).with_context(|| {
            format!("Failed replacing {} (close any player using it and retry)", dest.display())
        })?;
    }
    if let Err(e) = std::fs::rename(staged, dest) {
        // Put the previous file back so the player keeps working.
        let _ = std::fs::rename(&old, dest);
        return Err(e).with_context(|| format!("Failed installing {}", dest.display()));
    }
    Ok(())
}

pub async fn install_or_update_libmpv(release: &MpvReleaseInfo) -> Result<InbuiltLibMpvStatus> {
    #[cfg(target_os = "windows")]
    {
        let bytes = download_release_archive(release, "official libmpv package").await?;
        let cursor = std::io::Cursor::new(bytes.as_slice());
        let mut archive = zip::ZipArchive::new(cursor).context("Invalid libmpv zip archive")?;

        let target_dir = managed_mpv_dir();
        std::fs::create_dir_all(&target_dir)?;
        let out_path = target_dir.join("libmpv-2.dll");
        let part_path = target_dir.join("libmpv-2.dll.part");
        let mut extracted_dll = false;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;
            let name = entry.name().to_string();
            if name.eq_ignore_ascii_case("libmpv-2.dll") || name.ends_with("/libmpv-2.dll") {
                const MAX_LIBMPV_BYTES: u64 = 256 * 1024 * 1024;
                let staged = (|| -> Result<()> {
                    let mut f = std::fs::File::create(&part_path)
                        .with_context(|| format!("Failed writing {}", part_path.display()))?;
                    let mut limited = (&mut entry).take(MAX_LIBMPV_BYTES + 1);
                    let copied = std::io::copy(&mut limited, &mut f)?;
                    if copied > MAX_LIBMPV_BYTES {
                        bail!("libmpv archive entry exceeds size safety limit");
                    }
                    f.sync_all()?;
                    drop(f);
                    let mut head = vec![0u8; 4096];
                    let n = std::fs::File::open(&part_path)?.read(&mut head)?;
                    if !is_pe_dll_image(&head[..n]) {
                        bail!("Downloaded libmpv-2.dll is not a valid Windows DLL");
                    }
                    Ok(())
                })();
                if let Err(e) = staged {
                    let _ = std::fs::remove_file(&part_path);
                    return Err(e);
                }
                if let Err(e) = replace_file_atomically(&part_path, &out_path) {
                    let _ = std::fs::remove_file(&part_path);
                    return Err(e);
                }
                extracted_dll = true;
                break;
            }
        }
        if !extracted_dll {
            bail!("Official archive did not contain libmpv-2.dll");
        }
        let _ = std::fs::write(target_dir.join(".libmpv-version"), &release.tag_name);
        Ok(detect_libmpv_status())
    }

    #[cfg(target_os = "macos")]
    {
        let brew = ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
            .into_iter()
            .find(|p| Path::new(p).exists())
            .map(str::to_string)
            .unwrap_or_else(|| "brew".to_string());
        let brew_clone = brew.clone();
        let out = tokio::task::spawn_blocking(move || {
            let res = Command::new(&brew_clone).args(["install", "mpv"]).output()?;
            if !res.status.success() {
                let _ = Command::new(&brew_clone).args(["upgrade", "mpv"]).output();
            }
            Ok::<_, std::io::Error>(res)
        })
        .await
        .context("Failed waiting for Homebrew libmpv task")?;
        if let Err(e) = &out
            && e.kind() == std::io::ErrorKind::NotFound
        {
            bail!(
                "Homebrew isn't installed, and CrustyFin uses it to install libmpv on a Mac. Install Homebrew from https://brew.sh, then run `brew install mpv` in Terminal."
            );
        }
        out.context("Failed invoking Homebrew (`brew install mpv`) for libmpv")?;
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
        bail!(crate::i18n::tr(LINUX_LIBMPV_HINT))
    }
}

pub fn mpv_update_available(status: &MpvLocalStatus, latest: &MpvReleaseInfo) -> bool {
    match status.version.as_deref() {
        Some(local) => is_newer_semver(&latest.tag_name, local),
        None => true,
    }
}

pub async fn check_latest_mpv_release() -> Result<MpvReleaseInfo> {
    #[cfg(target_os = "macos")]
    if !macos_runs_mpv_builds() {
        bail!(MPV_BUILDS_NEED_NEWER_MACOS);
    }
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
    #[cfg(target_os = "macos")]
    if !macos_runs_mpv_builds() {
        bail!(MPV_BUILDS_NEED_NEWER_MACOS);
    }
    let bytes = download_release_archive(release, "MPV archive").await?;
    let cache_root = crate::backend::cache::default_cache_dir();
    let tmp_dir = cache_root.join("mpv_tmp");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir)?;

    let safe_name = Path::new(&release.asset_name)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty() && *n != "." && *n != "..")
        .context("Invalid MPV release asset filename")?;
    let archive_path = tmp_dir.join(safe_name);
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
            Err(anyhow::anyhow!(
                "Managed MPV installation is not configured for this OS; install `mpv` via your package manager."
            ))
        }
    };

    let _ = std::fs::remove_dir_all(&tmp_dir);
    install_res?;
    Ok(detect_mpv_status())
}

#[cfg(target_os = "windows")]
fn install_windows_mpv_zip(zip_path: &Path, tmp_dir: &Path) -> Result<()> {
    const MAX_ZIP_EXTRACT_BYTES: u64 = 512 * 1024 * 1024;
    let staging = tmp_dir.join("extracted");
    std::fs::create_dir_all(&staging)?;

    let file = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file).context("Invalid Windows MPV zip archive")?;
    let mut remaining_budget = MAX_ZIP_EXTRACT_BYTES;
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
            let cap = remaining_budget;
            let mut limited = (&mut entry).take(cap.saturating_add(1));
            let copied = std::io::copy(&mut limited, &mut f)?;
            if copied > cap {
                bail!("MPV zip archive uncompressed size exceeds safety limit");
            }
            remaining_budget = remaining_budget.saturating_sub(copied);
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
            // Copy next to the destination first so a failed or interrupted update never leaves a
            // truncated mpv.exe / DLL behind; then swap it in.
            let mut part = dst.as_os_str().to_owned();
            part.push(".part");
            let part = PathBuf::from(part);
            let res = std::fs::copy(&src, &part)
                .with_context(|| format!("Failed writing {}", part.display()))
                .and_then(|_| replace_file_atomically(&part, &dst));
            if let Err(e) = res {
                let _ = std::fs::remove_file(&part);
                return Err(e).with_context(|| {
                    format!(
                        "Failed updating {} (close any running MPV player window and retry)",
                        dst.display()
                    )
                });
            }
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
            const MAX_MAC_MPV_BYTES: u64 = 512 * 1024 * 1024;
            let out = tmp_dir.join(rel.file_name().unwrap());
            let mut f = std::fs::File::create(&out)?;
            let mut limited = (&mut entry).take(MAX_MAC_MPV_BYTES + 1);
            let copied = std::io::copy(&mut limited, &mut f)?;
            if copied > MAX_MAC_MPV_BYTES {
                bail!("macOS MPV tarball exceeds size safety limit");
            }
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
    let verify_status = Command::new("codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&staged_app)
        .status();
    if !verify_status.map(|s| s.success()).unwrap_or(false) {
        log::warn!("Downloaded macOS mpv.app is unsigned or failed strict codesign check; leaving quarantine intact");
    }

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExternalPlayerMonitor {
    /// MPV JSON IPC over Windows named pipe or Unix domain socket (`mpv`, `iina-cli`, `celluloid`,
    /// and custom executables CrustyFin doesn't recognise).
    MpvIpc {
        ipc_path: String,
        #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
        mpris_fallback_hint: Option<String>,
        /// Subtitles started loaded but hidden: watch with [`HiddenSubtitleWatch`].
        subtitle_hidden: bool,
    },
    /// VLC Lua HTTP interface (`GET /requests/status.json` on 127.0.0.1 with HTTP Basic auth).
    VlcHttp { port: u16, password: String },
    /// Windows MPC-HC or MPC-BE built-in Web Interface (`GET /variables.html`).
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    MpcHcHttp { port: u16 },
    /// Windows PotPlayer `WM_USER` `SendMessageTimeoutW` polling against child window.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    PotPlayerWm,
    /// Linux MPRIS2 D-Bus interface (`org.mpris.MediaPlayer2.Player`), matched by child PID or hint.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Mpris { player_hint: String },
}

#[derive(Debug)]
pub struct ExternalPlayerLaunch {
    pub player_id: String,
    pub message: String,
    pub child: Option<std::process::Child>,
    pub monitor: Option<ExternalPlayerMonitor>,
    pub start_seconds: u64,
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ExternalMpvIpcState {
    pub position_secs: Option<f64>,
    pub duration_secs: Option<f64>,
    pub paused: Option<bool>,
    pub eof_reached: bool,
    pub stopped: bool,
}

const MPV_IPC_BATCH: &[u8] = b"{\"command\":[\"get_property\",\"time-pos\"],\"request_id\":1}\n\
{\"command\":[\"get_property\",\"pause\"],\"request_id\":2}\n\
{\"command\":[\"get_property\",\"duration\"],\"request_id\":3}\n\
{\"command\":[\"get_property\",\"eof-reached\"],\"request_id\":4}\n";

pub fn parse_mpv_ipc_response_line(line: &str, out: &mut ExternalMpvIpcState) -> Option<u8> {
    let v: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    let req_id = v.get("request_id")?.as_u64()?;
    if !(1..=4).contains(&req_id) {
        return None;
    }
    let ok = v
        .get("error")
        .and_then(|e| e.as_str())
        .map(|s| s == "success")
        .unwrap_or(false);
    if ok {
        match req_id {
            1 => {
                if let Some(pos) = v.get("data").and_then(|d| d.as_f64()).filter(|p| p.is_finite()) {
                    out.position_secs = Some(pos.max(0.0));
                }
            }
            2 => {
                if let Some(paused) = v.get("data").and_then(|d| d.as_bool()) {
                    out.paused = Some(paused);
                }
            }
            3 => {
                if let Some(dur) = v.get("data").and_then(|d| d.as_f64()).filter(|d| d.is_finite()) {
                    out.duration_secs = Some(dur.max(0.0));
                }
            }
            4 => {
                if let Some(eof) = v.get("data").and_then(|d| d.as_bool()) {
                    out.eof_reached = eof;
                }
            }
            _ => {}
        }
    }
    Some(req_id as u8)
}

fn query_mpv_ipc_over_rw<R, W>(mut writer: W, reader: R) -> std::io::Result<ExternalMpvIpcState>
where
    W: std::io::Write,
    R: std::io::Read,
{
    use std::io::BufRead;

    writer.write_all(MPV_IPC_BATCH)?;
    writer.flush()?;

    let mut state = ExternalMpvIpcState::default();
    let mut seen_mask: u8 = 0;
    let mut buf_reader = std::io::BufReader::new(reader);
    let mut line = String::new();

    for _ in 0..64 {
        line.clear();
        let n = buf_reader.read_line(&mut line)?;
        if n == 0 {
            break;
        }
        if let Some(id) = parse_mpv_ipc_response_line(&line, &mut state) {
            seen_mask |= 1 << (id - 1);
            if seen_mask == 0b1111 {
                break;
            }
        }
    }
    Ok(state)
}

#[cfg(target_os = "windows")]
type MpvIpcConnection = std::fs::File;
#[cfg(not(target_os = "windows"))]
type MpvIpcConnection = std::os::unix::net::UnixStream;

fn connect_mpv_ipc(ipc_path: &str) -> std::io::Result<MpvIpcConnection> {
    #[cfg(target_os = "windows")]
    {
        const ERROR_PIPE_BUSY: i32 = 231;
        let mut last_err = None;
        for _ in 0..3 {
            match std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(ipc_path)
            {
                Ok(pipe) => return Ok(pipe),
                Err(err) if err.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                    last_err = Some(err);
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
                Err(err) => return Err(err),
            }
        }
        Err(last_err.unwrap_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::TimedOut, "MPV IPC pipe busy")
        }))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let stream = std::os::unix::net::UnixStream::connect(ipc_path)?;
        let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(250)));
        let _ = stream.set_write_timeout(Some(std::time::Duration::from_millis(250)));
        Ok(stream)
    }
}

pub fn query_mpv_ipc_state(ipc_path: &str) -> std::io::Result<ExternalMpvIpcState> {
    let conn = connect_mpv_ipc(ipc_path)?;
    query_mpv_ipc_over_rw(&conn, &conn)
}

/// Sends mpv one JSON IPC request per command, numbered from `first_id`, and returns what each
/// one answered: `None` for an error such as "property unavailable", or no answer at all.
fn mpv_ipc_exchange<W, R>(
    writer: &mut W,
    reader: &mut R,
    first_id: u64,
    commands: &[serde_json::Value],
) -> std::io::Result<Vec<Option<serde_json::Value>>>
where
    W: std::io::Write,
    R: std::io::BufRead,
{
    let mut batch = String::new();
    for (id, command) in (first_id..).zip(commands) {
        batch.push_str(&serde_json::json!({ "command": command, "request_id": id }).to_string());
        batch.push('\n');
    }
    writer.write_all(batch.as_bytes())?;
    writer.flush()?;

    let mut answers = vec![None; commands.len()];
    let mut unanswered = commands.len();
    let mut line = String::new();
    // mpv sends events on the same connection, so skip what isn't a reply.
    for _ in 0..64 {
        if unanswered == 0 {
            break;
        }
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let Ok(reply) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
            continue;
        };
        let Some(slot) = reply
            .get("request_id")
            .and_then(|id| id.as_u64())
            .and_then(|id| id.checked_sub(first_id))
            .and_then(|i| answers.get_mut(usize::try_from(i).ok()?))
        else {
            continue;
        };
        unanswered -= 1;
        if reply.get("error").and_then(|e| e.as_str()) == Some("success") {
            *slot = Some(reply.get("data").cloned().unwrap_or(serde_json::Value::Null));
        }
    }
    Ok(answers)
}

/// What [`HiddenSubtitleWatch`] does after looking at mpv.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SubtitleWatchStep {
    Wait,
    /// Subtitles show, so there is nothing more to do.
    Stop,
    /// The user picked a track: show it.
    ShowPicked,
    /// The user switched the hidden track off (mpv's track menu lists it as on, so picking it
    /// there does that): select it again and show it.
    ShowAgain(i64),
}

/// Watches an external mpv that started with subtitles loaded but hidden
/// (`--sub-visibility=no`), so that `v` shows them at once. mpv's other ways to turn subtitles on
/// (`j`, the on-screen controls and the track menu) only change the track and would leave it
/// hidden, so once the user does that, this shows the subtitles. It leaves mpv alone after that,
/// or once subtitles show by any other way, such as `v`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HiddenSubtitleWatch {
    ipc_path: String,
    /// The track mpv had once the file loaded (`None` inside: subtitles off). A track the app
    /// asked for that the file doesn't have makes mpv choose another one itself as it loads.
    loaded_with: Option<Option<i64>>,
}

impl HiddenSubtitleWatch {
    pub fn for_monitor(monitor: &ExternalPlayerMonitor) -> Option<Self> {
        match monitor {
            ExternalPlayerMonitor::MpvIpc {
                ipc_path,
                subtitle_hidden: true,
                ..
            } => Some(Self {
                ipc_path: ipc_path.clone(),
                loaded_with: None,
            }),
            _ => None,
        }
    }

    /// Looks at mpv once. `false` when there is nothing more to watch.
    pub fn check(&mut self) -> bool {
        match connect_mpv_ipc(&self.ipc_path) {
            Ok(conn) => self
                .check_over_rw(&conn, std::io::BufReader::new(&conn))
                .unwrap_or(true),
            // mpv may not have opened its pipe yet.
            Err(_) => true,
        }
    }

    fn check_over_rw<W, R>(&mut self, mut writer: W, mut reader: R) -> std::io::Result<bool>
    where
        W: std::io::Write,
        R: std::io::BufRead,
    {
        use serde_json::json;
        let answers = mpv_ipc_exchange(
            &mut writer,
            &mut reader,
            1,
            &[
                json!(["get_property", "time-pos"]),
                json!(["get_property", "sid"]),
                json!(["get_property", "sub-visibility"]),
            ],
        )?;
        let loaded = answers[0].is_some();
        // A track's id, or `false` when subtitles are off.
        let sid = answers[1].as_ref().and_then(|v| match v {
            serde_json::Value::Bool(false) => Some(None),
            v => v.as_i64().map(Some),
        });
        let visible = answers[2].as_ref().and_then(|v| v.as_bool());
        let mut commands = Vec::new();
        match self.next_step(loaded, sid, visible) {
            SubtitleWatchStep::Wait => return Ok(true),
            SubtitleWatchStep::Stop => return Ok(false),
            SubtitleWatchStep::ShowPicked => {}
            SubtitleWatchStep::ShowAgain(track) => {
                commands.push(json!(["set_property", "sid", track]));
            }
        }
        commands.push(json!(["set_property", "sub-visibility", true]));
        // Waits for mpv's replies, so the connection stays open until mpv has read the commands.
        // Anything mpv didn't do is tried again on the next look.
        let replies = mpv_ipc_exchange(&mut writer, &mut reader, 4, &commands)?;
        Ok(replies.iter().any(Option::is_none))
    }

    fn next_step(
        &mut self,
        loaded: bool,
        sid: Option<Option<i64>>,
        visible: Option<bool>,
    ) -> SubtitleWatchStep {
        if visible == Some(true) {
            return SubtitleWatchStep::Stop;
        }
        let Some(sid) = sid else {
            return SubtitleWatchStep::Wait;
        };
        let Some(loaded_with) = self.loaded_with else {
            // mpv settles on its tracks as the file loads, and reports a position only after.
            if loaded {
                self.loaded_with = Some(sid);
            }
            return SubtitleWatchStep::Wait;
        };
        match (sid, loaded_with) {
            _ if sid == loaded_with => SubtitleWatchStep::Wait,
            (Some(_), _) => SubtitleWatchStep::ShowPicked,
            (None, Some(track)) => SubtitleWatchStep::ShowAgain(track),
            (None, None) => SubtitleWatchStep::Wait,
        }
    }
}

fn next_mpv_ipc_path(prefix: &str) -> String {
    static NEXT_IPC_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let pid = std::process::id();
    let seq = NEXT_IPC_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    #[cfg(target_os = "windows")]
    {
        format!(r"\\.\pipe\crustyfin-{}-{}-{}", prefix, pid, seq)
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::temp_dir()
            .join(format!("crustyfin-{}-{}-{}.sock", prefix, pid, seq))
            .to_string_lossy()
            .into_owned()
    }
}

fn reserve_loopback_ephemeral_port() -> std::io::Result<u16> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    Ok(listener.local_addr()?.port())
}

/// 128-bit random hex secret from the OS RNG, used as VLC's per-launch HTTP password.
fn generate_ephemeral_secret() -> std::io::Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Client for media players' local HTTP interfaces: no proxy, short timeouts, no pooled
/// connections (each player instance gets its own port and may restart at any time).
fn loopback_http_client() -> &'static reqwest::Client {
    static CLIENT: std::sync::LazyLock<reqwest::Client> = std::sync::LazyLock::new(|| {
        reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(std::time::Duration::from_millis(250))
            .timeout(std::time::Duration::from_millis(600))
            .pool_max_idle_per_host(0)
            .build()
            .unwrap_or_default()
    });
    &CLIENT
}

/// GETs `path` from a player's HTTP interface on 127.0.0.1 and returns the body (capped at
/// 512 KiB). Blocks on the shared Tokio runtime, so call it from a plain thread such as the
/// external-player monitor, never from async code.
fn http_get_loopback(
    port: u16,
    path: &str,
    basic_auth_password: Option<&str>,
) -> std::io::Result<String> {
    const MAX_RESP_BYTES: usize = 512 * 1024;
    let mut req = loopback_http_client().get(format!("http://127.0.0.1:{port}{path}"));
    if let Some(pw) = basic_auth_password {
        req = req.basic_auth("", Some(pw));
    }
    crate::tokio_rt::runtime().block_on(async move {
        let mut resp = req.send().await.map_err(std::io::Error::other)?;
        if resp.status() != reqwest::StatusCode::OK {
            return Err(std::io::Error::other(format!(
                "Loopback player HTTP status {}",
                resp.status()
            )));
        }
        let mut body = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(std::io::Error::other)? {
            let take = chunk.len().min(MAX_RESP_BYTES - body.len());
            body.extend_from_slice(&chunk[..take]);
            if body.len() >= MAX_RESP_BYTES {
                break;
            }
        }
        Ok(String::from_utf8_lossy(&body).into_owned())
    })
}

pub fn parse_vlc_status_json(body: &str) -> Option<ExternalMpvIpcState> {
    let v: serde_json::Value = serde_json::from_str(body.trim()).ok()?;
    let state = v.get("state").and_then(|s| s.as_str())?;
    if state.eq_ignore_ascii_case("stopped") {
        return Some(ExternalMpvIpcState {
            stopped: true,
            ..Default::default()
        });
    }
    let paused = if state.eq_ignore_ascii_case("paused") {
        Some(true)
    } else if state.eq_ignore_ascii_case("playing") {
        Some(false)
    } else {
        return None;
    };
    let duration_secs = v
        .get("length")
        .and_then(|n| n.as_f64())
        .filter(|d| d.is_finite() && *d > 0.0);
    let time_secs = v
        .get("time")
        .and_then(|n| n.as_f64())
        .filter(|t| t.is_finite() && *t >= 0.0);
    let pos_frac = v
        .get("position")
        .and_then(|n| n.as_f64())
        .filter(|p| p.is_finite() && (0.0..=1.0).contains(p));
    let position_secs = time_secs.or_else(|| duration_secs.zip(pos_frac).map(|(d, f)| d * f));
    Some(ExternalMpvIpcState {
        position_secs,
        duration_secs,
        paused,
        eof_reached: false,
        stopped: false,
    })
}

pub fn query_vlc_http_state(port: u16, password: &str) -> std::io::Result<ExternalMpvIpcState> {
    let body = http_get_loopback(port, "/requests/status.json", Some(password))?;
    parse_vlc_status_json(&body).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Invalid VLC status.json payload",
        )
    })
}

fn extract_html_p_id_value(html: &str, target_id: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let needle = format!("id=\"{}\"", target_id.to_ascii_lowercase());
    let alt_needle = format!("id='{}'", target_id.to_ascii_lowercase());
    let idx = lower.find(&needle).or_else(|| lower.find(&alt_needle))?;
    let after_id = &html[idx..];
    let gt = after_id.find('>')?;
    let content_start = gt + 1;
    let rest = &after_id[content_start..];
    let end = rest.to_ascii_lowercase().find("</p>")?;
    Some(rest[..end].trim().to_string())
}

pub fn parse_mpc_hc_variables_html(html: &str) -> Option<ExternalMpvIpcState> {
    let state_raw = extract_html_p_id_value(html, "state")?;
    let state_code = state_raw.parse::<i32>().ok()?;
    match state_code {
        0 => Some(ExternalMpvIpcState {
            stopped: true,
            ..Default::default()
        }),
        1 | 2 => {
            let pos_ms = extract_html_p_id_value(html, "position")
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v >= 0.0);
            let dur_ms = extract_html_p_id_value(html, "duration")
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v > 0.0);
            Some(ExternalMpvIpcState {
                position_secs: pos_ms.map(|v| v / 1000.0),
                duration_secs: dur_ms.map(|v| v / 1000.0),
                paused: Some(state_code == 1),
                eof_reached: false,
                stopped: false,
            })
        }
        _ => None,
    }
}

pub fn query_mpc_hc_http_state(port: u16) -> std::io::Result<ExternalMpvIpcState> {
    let body = http_get_loopback(port, "/variables.html", None)?;
    parse_mpc_hc_variables_html(&body).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "MPC-HC variables.html not reporting active playback",
        )
    })
}

pub fn parse_potplayer_wm_values(
    play_status: Option<isize>,
    pos_ms: Option<isize>,
    total_ms: Option<isize>,
) -> Option<ExternalMpvIpcState> {
    let status = play_status?;
    match status {
        0 | -1 => Some(ExternalMpvIpcState {
            stopped: true,
            ..Default::default()
        }),
        1 | 2 => Some(ExternalMpvIpcState {
            position_secs: pos_ms.filter(|&v| v >= 0).map(|v| v as f64 / 1000.0),
            duration_secs: total_ms.filter(|&v| v > 0).map(|v| v as f64 / 1000.0),
            paused: Some(status == 1),
            eof_reached: false,
            stopped: false,
        }),
        _ => None,
    }
}

#[cfg(target_os = "windows")]
fn query_potplayer_wm_state(child_pid: u32) -> std::io::Result<ExternalMpvIpcState> {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowThreadProcessId, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
        WM_USER,
    };
    use windows::core::BOOL;

    struct Search {
        pid: u32,
        found: Option<HWND>,
    }
    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let search = unsafe { &mut *(lparam.0 as *mut Search) };
        let mut win_pid: u32 = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut win_pid)) };
        if win_pid == search.pid {
            let mut cls = [0u16; 64];
            let len = unsafe { GetClassNameW(hwnd, &mut cls) } as usize;
            if len > 0 {
                let name = String::from_utf16_lossy(&cls[..len]);
                if name.to_ascii_lowercase().starts_with("potplayer") {
                    search.found = Some(hwnd);
                    return BOOL(0);
                }
            }
        }
        BOOL(1)
    }

    let mut search = Search {
        pid: child_pid,
        found: None,
    };
    let _ = unsafe { EnumWindows(Some(enum_proc), LPARAM((&mut search as *mut Search) as isize)) };
    let hwnd = search.found.ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "PotPlayer window not found for child PID",
        )
    })?;

    let send_query = |cmd: usize| -> Option<isize> {
        let mut out: usize = 0;
        let ok = unsafe {
            SendMessageTimeoutW(
                hwnd,
                WM_USER,
                WPARAM(cmd),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                150,
                Some(&mut out),
            )
        };
        if ok.0 != 0 { Some(out as isize) } else { None }
    };

    let status = send_query(0x5006);
    let pos_ms = send_query(0x5004);
    let total_ms = send_query(0x5002);
    parse_potplayer_wm_values(status, pos_ms, total_ms).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "PotPlayer WM_USER query returned unavailable status",
        )
    })
}

#[cfg(not(target_os = "windows"))]
fn query_potplayer_wm_state(_child_pid: u32) -> std::io::Result<ExternalMpvIpcState> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "PotPlayer WM_USER polling is Windows-only",
    ))
}

#[cfg(target_os = "linux")]
pub fn map_mpris_properties(
    playback_status: &str,
    position_us: Option<i64>,
    length_us: Option<i64>,
) -> Option<ExternalMpvIpcState> {
    if playback_status.eq_ignore_ascii_case("stopped") {
        return Some(ExternalMpvIpcState {
            stopped: true,
            ..Default::default()
        });
    }
    let paused = if playback_status.eq_ignore_ascii_case("paused") {
        Some(true)
    } else if playback_status.eq_ignore_ascii_case("playing") {
        Some(false)
    } else {
        return None;
    };
    Some(ExternalMpvIpcState {
        position_secs: position_us
            .filter(|&v| v >= 0)
            .map(|v| v as f64 / 1_000_000.0),
        duration_secs: length_us
            .filter(|&v| v > 0)
            .map(|v| v as f64 / 1_000_000.0),
        paused,
        eof_reached: false,
        stopped: false,
    })
}

#[cfg(target_os = "linux")]
fn query_mpris_state(child_pid: u32, player_hint: &str) -> std::io::Result<ExternalMpvIpcState> {
    use std::cell::RefCell;
    use zbus::blocking::Connection;

    /// Session bus connection plus the bus name matched for a player PID.
    struct MprisCache {
        conn: Connection,
        service: Option<(u32, String)>,
    }
    // Each external player gets its own monitor thread, so a thread-local keeps the connection
    // and bus name for the whole playback instead of reconnecting and re-scanning every bus name
    // on each poll.
    thread_local! {
        static CACHE: RefCell<Option<MprisCache>> = const { RefCell::new(None) };
    }

    let result = CACHE.with_borrow_mut(|slot| {
        if slot.is_none() {
            let conn = Connection::session().map_err(|e| std::io::Error::other(e.to_string()))?;
            *slot = Some(MprisCache {
                conn,
                service: None,
            });
        }
        let cache = slot.as_mut().expect("MPRIS cache was just filled");
        let service = match &cache.service {
            Some((pid, name)) if *pid == child_pid => name.clone(),
            _ => {
                let name = find_mpris_service(&cache.conn, child_pid, player_hint)?;
                cache.service = Some((child_pid, name.clone()));
                name
            }
        };
        read_mpris_player_state(&cache.conn, &service)
    });
    if result.is_err() {
        // The player may have exited or re-registered its name; start over on the next poll.
        CACHE.with_borrow_mut(|slot| *slot = None);
    }
    result
}

/// Finds the MPRIS2 bus name owned by `child_pid`, falling back to a name containing `player_hint`
/// (an empty hint matches by `child_pid` only).
#[cfg(target_os = "linux")]
fn find_mpris_service(
    conn: &zbus::blocking::Connection,
    child_pid: u32,
    player_hint: &str,
) -> std::io::Result<String> {
    use zbus::blocking::Proxy;

    let dbus_proxy = Proxy::new(
        conn,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
    )
    .map_err(|e| std::io::Error::other(e.to_string()))?;
    let names: Vec<String> = dbus_proxy
        .call("ListNames", &())
        .map_err(|e| std::io::Error::other(e.to_string()))?;

    let mpris_names: Vec<String> = names
        .into_iter()
        .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
        .collect();

    let mut chosen: Option<String> = None;
    for name in &mpris_names {
        if let Ok(pid) = dbus_proxy.call::<_, _, u32>("GetConnectionUnixProcessID", &(name.as_str(),))
            && pid == child_pid
        {
            chosen = Some(name.clone());
            break;
        }
    }
    if chosen.is_none() && !player_hint.is_empty() {
        let hint_l = player_hint.to_ascii_lowercase();
        chosen = mpris_names
            .into_iter()
            .find(|n| n.to_ascii_lowercase().contains(&hint_l));
    }

    chosen.ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "No matching MPRIS2 media player bus name",
        )
    })
}

/// Reads playback status, position and length from an MPRIS2 player. The proxy is built fresh
/// each time because MPRIS players don't signal `Position` changes, so a cached value goes stale.
#[cfg(target_os = "linux")]
fn read_mpris_player_state(
    conn: &zbus::blocking::Connection,
    service: &str,
) -> std::io::Result<ExternalMpvIpcState> {
    use std::collections::HashMap;
    use zbus::blocking::Proxy;
    use zbus::zvariant::OwnedValue;

    let player_proxy = Proxy::new(
        conn,
        service,
        "/org/mpris/MediaPlayer2",
        "org.mpris.MediaPlayer2.Player",
    )
    .map_err(|e| std::io::Error::other(e.to_string()))?;

    let status: String = player_proxy
        .get_property("PlaybackStatus")
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    let position_us = player_proxy.get_property::<i64>("Position").ok();
    let length_us = player_proxy
        .get_property::<HashMap<String, OwnedValue>>("Metadata")
        .ok()
        .and_then(|meta| {
            meta.get("mpris:length").and_then(|val| {
                val.downcast_ref::<i64>()
                    .ok()
                    .or_else(|| val.downcast_ref::<u64>().ok().and_then(|u| i64::try_from(u).ok()))
            })
        });

    map_mpris_properties(&status, position_us, length_us).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Unsupported MPRIS PlaybackStatus",
        )
    })
}

#[cfg(not(target_os = "linux"))]
fn query_mpris_state(_child_pid: u32, _player_hint: &str) -> std::io::Result<ExternalMpvIpcState> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "MPRIS2 D-Bus polling is Linux-only",
    ))
}

pub fn poll_external_player_state(
    monitor: &ExternalPlayerMonitor,
    child_pid: u32,
    elapsed_secs: u64,
) -> std::io::Result<ExternalMpvIpcState> {
    match monitor {
        ExternalPlayerMonitor::MpvIpc {
            ipc_path,
            mpris_fallback_hint,
            ..
        } => {
            let res = query_mpv_ipc_state(ipc_path);
            #[cfg(target_os = "linux")]
            if res.is_err()
                && elapsed_secs >= 2
                && let Some(hint) = mpris_fallback_hint.as_deref()
            {
                return query_mpris_state(child_pid, hint);
            }
            let _ = (elapsed_secs, mpris_fallback_hint);
            res
        }
        ExternalPlayerMonitor::VlcHttp { port, password } => {
            query_vlc_http_state(*port, password)
        }
        ExternalPlayerMonitor::MpcHcHttp { port } => query_mpc_hc_http_state(*port),
        ExternalPlayerMonitor::PotPlayerWm => query_potplayer_wm_state(child_pid),
        ExternalPlayerMonitor::Mpris { player_hint } => query_mpris_state(child_pid, player_hint),
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct MpcHcWebConfig {
    enabled: Option<bool>,
    port: u16,
}

/// MPC-HC and MPC-BE take the same `/start` switch and serve the same `variables.html`, but keep
/// their Web Interface settings in different places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MpcFlavor {
    Hc,
    Be,
}

impl MpcFlavor {
    fn player_id(self) -> &'static str {
        match self {
            Self::Hc => "mpc-hc",
            Self::Be => "mpc-be",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Hc => "MPC-HC",
            Self::Be => "MPC-BE",
        }
    }

    /// The ini section and the keys that turn the Web Interface on and set its port.
    fn ini_keys(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Hc => ("Settings", "EnableWebServer", "WebServerPort"),
            Self::Be => ("WebServer", "EnableWebServer", "Port"),
        }
    }
}

fn parse_mpc_ini_str(flavor: MpcFlavor, contents: &str) -> MpcHcWebConfig {
    let (section, enabled_key, port_key) = flavor.ini_keys();
    let mut in_section = false;
    let mut enabled = None;
    let mut port = 13579u16;
    for raw_line in contents.lines() {
        let line = raw_line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_section = line[1..line.len() - 1].trim().eq_ignore_ascii_case(section);
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case(enabled_key)
                && let Ok(n) = val.parse::<u32>()
            {
                enabled = Some(n != 0);
            } else if key.eq_ignore_ascii_case(port_key)
                && let Ok(p) = val.parse::<u16>()
                && p > 0
            {
                port = p;
            }
        }
    }
    MpcHcWebConfig { enabled, port }
}

#[cfg(target_os = "windows")]
fn read_mpc_hc_registry_dword(subkey: &str, name: &str) -> Option<u32> {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
        RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    let subkey_w: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let name_w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let mut hkey = HKEY::default();
    let open_rc = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            Some(0),
            KEY_READ,
            &mut hkey,
        )
    };
    if open_rc.0 != 0 {
        return None;
    }
    let mut val_type = REG_VALUE_TYPE::default();
    let mut data: u32 = 0;
    let mut data_len = std::mem::size_of::<u32>() as u32;
    let q_rc = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&mut val_type),
            Some((&mut data as *mut u32) as *mut u8),
            Some(&mut data_len),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if q_rc.0 == 0 && val_type == REG_DWORD {
        Some(data)
    } else {
        None
    }
}

/// Where an MPC player keeps its settings when it uses an ini file: next to the executable,
/// and for MPC-BE also in its folder under the roaming AppData.
fn mpc_ini_candidates(flavor: MpcFlavor, exe_path: &str) -> Vec<PathBuf> {
    let exe = Path::new(exe_path);
    let Some(dir) = exe.parent() else {
        return Vec::new();
    };
    match flavor {
        MpcFlavor::Hc => ["mpc-hc64.ini", "mpc-hc.ini", "mplayerc64.ini", "mplayerc.ini"]
            .into_iter()
            .map(|name| dir.join(name))
            .collect(),
        MpcFlavor::Be => {
            // MPC-BE names its ini after the executable: mpc-be64.exe reads mpc-be64.ini.
            let Some(ini_name) = exe.file_stem().map(|s| {
                let mut n = s.to_os_string();
                n.push(".ini");
                n
            }) else {
                return Vec::new();
            };
            let mut out = vec![dir.join(&ini_name)];
            if let Some(appdata) = std::env::var_os("APPDATA") {
                out.push(PathBuf::from(appdata).join("MPC-BE").join(&ini_name));
            }
            out
        }
    }
}

/// An ini file as text: UTF-16 when it starts with that byte-order mark, otherwise UTF-8 (with
/// or without one), keeping what can be read of a file in another code page.
fn read_ini_text(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_le_bytes(pair))
            .collect();
        return Some(String::from_utf16_lossy(&units));
    }
    let rest = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    Some(String::from_utf8_lossy(rest).into_owned())
}

fn read_mpc_hc_web_config(flavor: MpcFlavor, exe_path: &str) -> MpcHcWebConfig {
    for candidate in mpc_ini_candidates(flavor, exe_path) {
        if let Some(text) = read_ini_text(&candidate) {
            let parsed = parse_mpc_ini_str(flavor, &text);
            if parsed.enabled.is_some() {
                return parsed;
            }
            // MPC-BE uses the first ini it finds and then ignores the registry, so a missing
            // key there means the Web Interface is off, as it is by default.
            if matches!(flavor, MpcFlavor::Be) {
                return MpcHcWebConfig {
                    enabled: Some(false),
                    ..parsed
                };
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        let (subkey, enabled_name, port_name) = match flavor {
            MpcFlavor::Hc => (r"Software\MPC-HC\MPC-HC\Settings", "EnableWebServer", "WebServerPort"),
            MpcFlavor::Be => (r"Software\MPC-BE\WebServer", "EnableWebServer", "Port"),
        };
        let enabled = read_mpc_hc_registry_dword(subkey, enabled_name);
        let port = read_mpc_hc_registry_dword(subkey, port_name)
            .and_then(|p| u16::try_from(p).ok())
            .filter(|&p| p > 0);
        if enabled.is_some() || port.is_some() {
            return MpcHcWebConfig {
                enabled: enabled.map(|v| v != 0),
                port: port.unwrap_or(13579),
            };
        }
    }
    MpcHcWebConfig {
        enabled: None,
        port: 13579,
    }
}

fn legacy_url_for_player(parsed_stream_url: &url::Url, token: Option<&str>) -> String {
    match token.map(str::trim).filter(|t| !t.is_empty()) {
        Some(t)
            if !parsed_stream_url
                .query_pairs()
                .any(|(k, _)| crate::backend::normalizer::is_token_query_key(&k)) =>
        {
            let mut u = parsed_stream_url.clone();
            u.query_pairs_mut().append_pair("ApiKey", t);
            u.to_string()
        }
        _ => parsed_stream_url.as_str().to_string(),
    }
}

/// The player a custom executable is recognised as by its name, if any. Those are started with
/// their own options, whatever the "takes mpv options" setting says.
pub fn recognised_player_name(bin_path: &str) -> Option<&'static str> {
    let clean = bin_path.trim().trim_matches('"').trim_matches('\'');
    Some(match infer_player_id_from_path(clean)? {
        "mpv" => "MPV",
        "vlc" => "VLC",
        "iina" => "IINA",
        "celluloid" => "Celluloid",
        "mpc-hc" => "MPC-HC",
        "mpc-be" => "MPC-BE",
        "potplayer" => "PotPlayer",
        "smplayer" => "SMPlayer",
        other => other,
    })
}

/// Picks the launch/monitoring strategy for a custom player from its executable path.
/// Settings only accepts existing files, so bare names and `.app` bundles never reach here.
/// Only the file's own name counts, so a script kept in a folder named after a player is still a
/// script. Either separator works, since a path typed on Windows may use `/`.
fn infer_player_id_from_path(bin_path: &str) -> Option<&'static str> {
    let lower = bin_path.trim().to_ascii_lowercase();
    let file_name = lower.rsplit(['/', '\\']).next().unwrap_or(&lower);
    let name = file_name.strip_suffix(".exe").unwrap_or(file_name);
    Some(match name {
        "mpv" => "mpv",
        "vlc" => "vlc",
        "iina" | "iina-cli" => "iina",
        "celluloid" => "celluloid",
        "mpc-hc" | "mpc-hc64" => "mpc-hc",
        "mpc-be" | "mpc-be64" => "mpc-be",
        "smplayer" => "smplayer",
        _ if matches!(
            file_name,
            "potplayer.exe" | "potplayer64.exe" | "potplayermini.exe" | "potplayermini64.exe"
        ) =>
        {
            "potplayer"
        }
        _ => return None,
    })
}

fn spawn_vlc_at(
    bin_path: &str,
    title: &str,
    start_seconds: Option<u64>,
    legacy_url: &str,
) -> std::result::Result<ExternalPlayerLaunch, String> {
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut resolved = bin_path.to_string();
    #[cfg(target_os = "macos")]
    if bin_path.ends_with(".app") {
        let candidate = Path::new(bin_path).join("Contents/MacOS/VLC");
        if candidate.is_file() {
            resolved = candidate.to_string_lossy().into_owned();
        }
    }
    let port = reserve_loopback_ephemeral_port()
        .map_err(|e| format!("Failed allocating loopback port for VLC HTTP interface: {e}"))?;
    let password = generate_ephemeral_secret()
        .map_err(|e| format!("Failed generating VLC HTTP interface password: {e}"))?;

    let mut cmd = Command::new(&resolved);
    #[cfg(not(target_os = "macos"))]
    cmd.arg("--no-one-instance");
    cmd.arg("--extraintf=http");
    cmd.arg("--http-host=127.0.0.1");
    cmd.arg(format!("--http-port={}", port));
    cmd.arg(format!("--http-password={}", password));
    cmd.arg(format!("--meta-title=CrustyFin - {}", title));
    if let Some(sec) = start_seconds
        && sec > 0
    {
        cmd.arg(format!("--start-time={}", sec));
    }
    cmd.arg("--");
    cmd.arg(legacy_url);
    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed launching VLC: {:#}", e))?;
    Ok(ExternalPlayerLaunch {
        player_id: "vlc".to_string(),
        message: format!("VLC launched via {}", resolved),
        child: Some(child),
        monitor: Some(ExternalPlayerMonitor::VlcHttp { port, password }),
        start_seconds: start_seconds.unwrap_or(0),
        notice: None,
    })
}

fn spawn_iina_at(
    bin_path: &str,
    start_seconds: Option<u64>,
    legacy_url: &str,
) -> std::result::Result<ExternalPlayerLaunch, String> {
    let cli_path = if bin_path.ends_with(".app") {
        let inner = Path::new(bin_path).join("Contents/MacOS/iina-cli");
        inner
            .is_file()
            .then(|| inner.to_string_lossy().into_owned())
    } else {
        Some(bin_path.to_string())
    };
    if let Some(cli) = cli_path {
        let ipc_path = next_mpv_ipc_path("iina");
        let mut cmd = Command::new(&cli);
        cmd.arg("--keep-running");
        cmd.arg("--no-stdin");
        cmd.arg(format!("--mpv-input-ipc-server={}", ipc_path));
        if let Some(sec) = start_seconds
            && sec > 0
        {
            cmd.arg(format!("--mpv-start={}", sec));
        }
        cmd.arg("--");
        cmd.arg(legacy_url);
        let child = cmd
            .spawn()
            .map_err(|e| format!("Failed launching IINA CLI: {:#}", e))?;
        return Ok(ExternalPlayerLaunch {
            player_id: "iina".to_string(),
            message: format!("IINA launched via {}", cli),
            child: Some(child),
            monitor: Some(ExternalPlayerMonitor::MpvIpc {
                ipc_path,
                mpris_fallback_hint: None,
                subtitle_hidden: false,
            }),
            start_seconds: start_seconds.unwrap_or(0),
            notice: None,
        });
    }
    Command::new("open")
        .args(["-a", bin_path, legacy_url])
        .spawn()
        .map_err(|e| format!("Failed launching IINA: {:#}", e))?;
    Ok(ExternalPlayerLaunch {
        player_id: "iina".to_string(),
        message: format!("IINA launched via {}", bin_path),
        child: None,
        monitor: None,
        start_seconds: start_seconds.unwrap_or(0),
        notice: None,
    })
}

fn spawn_celluloid_at(
    bin_path: &str,
    start_seconds: Option<u64>,
    legacy_url: &str,
) -> std::result::Result<ExternalPlayerLaunch, String> {
    let ipc_path = next_mpv_ipc_path("celluloid");
    let mut cmd = Command::new(bin_path);
    cmd.arg(format!("--mpv-input-ipc-server={}", ipc_path));
    if let Some(sec) = start_seconds
        && sec > 0
    {
        cmd.arg(format!("--mpv-start={}", sec));
    }
    cmd.arg(legacy_url);
    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed launching Celluloid: {:#}", e))?;
    Ok(ExternalPlayerLaunch {
        player_id: "celluloid".to_string(),
        message: format!("Celluloid launched via {}", bin_path),
        child: Some(child),
        monitor: Some(ExternalPlayerMonitor::MpvIpc {
            ipc_path,
            mpris_fallback_hint: Some("celluloid".to_string()),
            subtitle_hidden: false,
        }),
        start_seconds: start_seconds.unwrap_or(0),
        notice: None,
    })
}

/// The resume point, when there is one to pass on.
fn resume_from(start_seconds: Option<u64>) -> Option<u64> {
    start_seconds.filter(|&s| s > 0)
}

/// MPC-HC and MPC-BE both take `/start <milliseconds>`.
fn mpc_command(bin_path: &str, start_seconds: Option<u64>, legacy_url: &str) -> Command {
    let mut cmd = Command::new(bin_path);
    cmd.arg(legacy_url);
    if let Some(sec) = resume_from(start_seconds) {
        cmd.arg("/start");
        cmd.arg((sec * 1000).to_string());
    }
    cmd
}

fn spawn_mpc_at(
    flavor: MpcFlavor,
    bin_path: &str,
    start_seconds: Option<u64>,
    legacy_url: &str,
) -> std::result::Result<ExternalPlayerLaunch, String> {
    let web_cfg = read_mpc_hc_web_config(flavor, bin_path);
    let child = mpc_command(bin_path, start_seconds, legacy_url)
        .spawn()
        .map_err(|e| format!("Failed launching {}: {:#}", flavor.name(), e))?;
    let notice = (web_cfg.enabled != Some(true)).then(|| {
        format!(
            "{} Web Interface is disabled; enable View -> Options -> Web Interface, then play again to sync progress.",
            flavor.name()
        )
    });
    // With the Web Interface known to be off, whatever answers on the port is another player.
    let monitor = (web_cfg.enabled != Some(false))
        .then_some(ExternalPlayerMonitor::MpcHcHttp { port: web_cfg.port });
    Ok(ExternalPlayerLaunch {
        player_id: flavor.player_id().to_string(),
        message: format!("{} launched via {}", flavor.name(), bin_path),
        child: Some(child),
        monitor,
        start_seconds: start_seconds.unwrap_or(0),
        notice,
    })
}

/// PotPlayer takes `/seek=` after the file, as hh:mm:ss.
fn potplayer_command(bin_path: &str, start_seconds: Option<u64>, legacy_url: &str) -> Command {
    let mut cmd = Command::new(bin_path);
    cmd.arg(legacy_url);
    if let Some(sec) = resume_from(start_seconds) {
        cmd.arg(format!(
            "/seek={:02}:{:02}:{:02}",
            sec / 3600,
            sec / 60 % 60,
            sec % 60
        ));
    }
    cmd
}

fn spawn_potplayer_at(
    bin_path: &str,
    start_seconds: Option<u64>,
    legacy_url: &str,
) -> std::result::Result<ExternalPlayerLaunch, String> {
    let child = potplayer_command(bin_path, start_seconds, legacy_url)
        .spawn()
        .map_err(|e| format!("Failed launching PotPlayer: {:#}", e))?;
    Ok(ExternalPlayerLaunch {
        player_id: "potplayer".to_string(),
        message: format!("PotPlayer launched via {}", bin_path),
        child: Some(child),
        monitor: Some(ExternalPlayerMonitor::PotPlayerWm),
        start_seconds: start_seconds.unwrap_or(0),
        notice: None,
    })
}

/// SMPlayer takes `-start <seconds>` (since 19.5) before the file.
fn smplayer_command(bin_path: &str, start_seconds: Option<u64>, legacy_url: &str) -> Command {
    let mut cmd = Command::new(bin_path);
    if let Some(sec) = resume_from(start_seconds) {
        cmd.arg("-start");
        cmd.arg(sec.to_string());
    }
    cmd.arg(legacy_url);
    cmd
}

fn spawn_smplayer_at(
    bin_path: &str,
    start_seconds: Option<u64>,
    legacy_url: &str,
) -> std::result::Result<ExternalPlayerLaunch, String> {
    let child = smplayer_command(bin_path, start_seconds, legacy_url)
        .spawn()
        .map_err(|e| format!("Failed launching SMPlayer: {:#}", e))?;
    // SMPlayer offers MPRIS2 on Linux; elsewhere there is nothing to follow.
    let monitor = cfg!(target_os = "linux").then(|| ExternalPlayerMonitor::Mpris {
        player_hint: "smplayer".to_string(),
    });
    Ok(ExternalPlayerLaunch {
        player_id: "smplayer".to_string(),
        message: format!("SMPlayer launched via {}", bin_path),
        child: Some(child),
        monitor,
        start_seconds: start_seconds.unwrap_or(0),
        notice: None,
    })
}

/// Environment variables every custom executable CrustyFin doesn't recognise gets, so a script
/// around any player can resume it and let CrustyFin follow it: the resume point in whole
/// seconds (0 to start at the beginning), and the mpv IPC socket (a named pipe on Windows) that
/// CrustyFin watches for the position.
pub const CUSTOM_PLAYER_START_ENV: &str = "CRUSTYFIN_START_SECONDS";
pub const CUSTOM_PLAYER_IPC_ENV: &str = "CRUSTYFIN_IPC_SERVER";

/// Windows runs `.bat` and `.cmd` files through cmd.exe, and a script hands its arguments on as
/// they were written (`%*`). A quote mark inside an argument is written `""` for cmd.exe, which
/// mpv reads as the end of the argument, so the rest spills into the next options (a title with
/// quote marks took the IPC path with it). Batch files therefore get no quote marks at all.
fn is_batch_file(bin_path: &str) -> bool {
    cfg!(target_os = "windows")
        && Path::new(bin_path)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("bat") || e.eq_ignore_ascii_case("cmd"))
}

/// The command for a custom executable CrustyFin doesn't recognise by name. If it takes mpv's
/// options it gets the same ones as the MPV preset; otherwise only the stream's URL. Either way
/// it is told the resume point and the IPC path in its environment, and the returned monitor
/// watches that path.
fn unrecognised_custom_command(
    bin_path: &str,
    takes_mpv_options: bool,
    ipc_path: &str,
    mpv: &MpvOptions<'_>,
    legacy_url: &str,
) -> std::result::Result<(Command, ExternalPlayerMonitor), String> {
    // With mpv's options its subtitles can start loaded but hidden, as for the MPV preset; the
    // URL alone loads none.
    let (mut cmd, subtitle_hidden) = if takes_mpv_options && is_batch_file(bin_path) {
        // Rust also refuses to start a batch file with a line break in an argument.
        let title: String = mpv
            .title
            .chars()
            .map(|c| match c {
                '"' => '\'',
                c if c.is_control() => ' ',
                c => c,
            })
            .collect();
        // Without the header, subtitle files from the same server need the sign-in too.
        let subtitles: Vec<_> = mpv
            .external_subtitles
            .iter()
            .map(|s| crate::backend::inbuilt_player::ExternalSubtitle {
                url: signed_url_on_same_server(&s.url, mpv.stream_url, mpv.token),
                ..s.clone()
            })
            .collect();
        let quoteless = MpvOptions {
            stream_url: legacy_url,
            title: &title,
            token: None,
            external_subtitles: &subtitles,
            ..*mpv
        };
        mpv_command(bin_path, ipc_path, &quoteless)?
    } else if takes_mpv_options {
        mpv_command(bin_path, ipc_path, mpv)?
    } else {
        let mut cmd = Command::new(bin_path);
        cmd.arg(legacy_url);
        (cmd, false)
    };
    cmd.env(
        CUSTOM_PLAYER_START_ENV,
        resume_from(mpv.start_seconds).unwrap_or(0).to_string(),
    );
    cmd.env(CUSTOM_PLAYER_IPC_ENV, ipc_path);
    let monitor = ExternalPlayerMonitor::MpvIpc {
        ipc_path: ipc_path.to_string(),
        // On Linux a player that offers MPRIS2 itself can still be followed, found by the id of
        // the process CrustyFin started. An empty hint matches no other player by name.
        mpris_fallback_hint: Some(String::new()),
        subtitle_hidden,
    };
    Ok((cmd, monitor))
}

/// `url` with the sign-in added when it goes to the same server as the stream.
fn signed_url_on_same_server(url: &str, stream_url: &str, token: Option<&str>) -> String {
    match (url::Url::parse(url), url::Url::parse(stream_url)) {
        (Ok(u), Ok(stream)) if u.origin() == stream.origin() => legacy_url_for_player(&u, token),
        _ => url.to_string(),
    }
}

fn spawn_unrecognised_custom_at(
    bin_path: &str,
    takes_mpv_options: bool,
    mpv: &MpvOptions<'_>,
    legacy_url: &str,
) -> std::result::Result<ExternalPlayerLaunch, String> {
    let ipc_path = next_mpv_ipc_path("custom");
    let (mut cmd, monitor) =
        unrecognised_custom_command(bin_path, takes_mpv_options, &ipc_path, mpv, legacy_url)?;
    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed launching {}: {:#}", bin_path, e))?;
    Ok(ExternalPlayerLaunch {
        player_id: "custom".to_string(),
        message: format!(
            "{} launched ({})",
            bin_path,
            if takes_mpv_options { "mpv options" } else { "URL only" }
        ),
        child: Some(child),
        monitor: Some(monitor),
        start_seconds: mpv.start_seconds.unwrap_or(0),
        notice: None,
    })
}

#[allow(clippy::too_many_arguments)]
fn spawn_player_by_id(
    player_id: &str,
    player_name: &str,
    player_path: &str,
    settings: &MpvEngineSettings,
    safe_url: &str,
    legacy_url: &str,
    title: &str,
    start_seconds: Option<u64>,
    token: Option<&str>,
    audio_id: Option<&str>,
    subtitle_id: Option<&str>,
    subtitle_hidden: bool,
    audio_lang: Option<&str>,
    subtitle_lang: Option<&str>,
    external_subtitles: &[crate::backend::inbuilt_player::ExternalSubtitle],
    audio_files: &[String],
) -> std::result::Result<ExternalPlayerLaunch, String> {
    let base_start = start_seconds.unwrap_or(0);
    match player_id {
        "mpv" => spawn_mpv_at(
            player_path,
            &MpvOptions::new(
                settings,
                safe_url,
                title,
                start_seconds,
                token,
                audio_id,
                subtitle_id,
                subtitle_hidden,
                audio_lang,
                subtitle_lang,
                external_subtitles,
                audio_files,
            ),
        ),
        "vlc" => spawn_vlc_at(player_path, title, start_seconds, legacy_url),
        "mpc-hc" => spawn_mpc_at(MpcFlavor::Hc, player_path, start_seconds, legacy_url),
        "mpc-be" => spawn_mpc_at(MpcFlavor::Be, player_path, start_seconds, legacy_url),
        "potplayer" => spawn_potplayer_at(player_path, start_seconds, legacy_url),
        "smplayer" => spawn_smplayer_at(player_path, start_seconds, legacy_url),
        "iina" => spawn_iina_at(player_path, start_seconds, legacy_url),
        "celluloid" => spawn_celluloid_at(player_path, start_seconds, legacy_url),
        "quicktime" => {
            Command::new("open")
                .args(["-a", "QuickTime Player", legacy_url])
                .spawn()
                .map_err(|e| format!("Failed launching QuickTime Player: {:#}", e))?;
            Ok(ExternalPlayerLaunch {
                player_id: "quicktime".to_string(),
                message: "QuickTime Player launched".to_string(),
                child: None,
                monitor: None,
                start_seconds: base_start,
                notice: None,
            })
        }
        // Detection and name recognition only give the ids above.
        _ => Err(format!("{} isn't a player CrustyFin can start", player_name)),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_external_player(
    settings: &MpvEngineSettings,
    stream_url: &str,
    title: &str,
    start_seconds: Option<u64>,
    token: Option<&str>,
    is_file: bool,
    audio_id: Option<&str>,
    subtitle_id: Option<&str>,
    subtitle_hidden: bool,
    audio_lang: Option<&str>,
    subtitle_lang: Option<&str>,
    external_subtitles: &[crate::backend::inbuilt_player::ExternalSubtitle],
    audio_files: &[String],
) -> std::result::Result<ExternalPlayerLaunch, String> {
    let (safe_url, legacy_url) = if is_file {
        if !Path::new(stream_url).is_file() {
            return Err("The downloaded file isn't there".to_string());
        }
        (stream_url.to_owned(), stream_url.to_owned())
    } else {
        let parsed = url::Url::parse(stream_url.trim())
            .map_err(|_| "Invalid playback stream URL".to_string())?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            return Err("Unsupported stream URL scheme for external player".to_string());
        }
        let legacy_url = legacy_url_for_player(&parsed, token);
        (parsed.to_string(), legacy_url)
    };
    let safe_url = safe_url.as_str();
    // A file has nobody to sign in to.
    let token = token.filter(|_| !is_file);

    let pref = settings.external_player_id.trim();
    if pref.eq_ignore_ascii_case("custom") {
        let custom = settings.custom_player_path.trim();
        if custom.is_empty() {
            return Err("Custom external player path is empty. Set it in Settings -> MPV Engine.".to_string());
        }
        let clean = custom.trim().trim_matches('"').trim_matches('\'');
        if !std::path::Path::new(clean).is_file() {
            return Err(format!(
                "Configured custom player executable does not exist: {}",
                clean
            ));
        }
        let Some(inferred_id) = infer_player_id_from_path(clean) else {
            return spawn_unrecognised_custom_at(
                clean,
                settings.custom_player_takes_mpv_options,
                &MpvOptions::new(
                    settings,
                    safe_url,
                    title,
                    start_seconds,
                    token,
                    audio_id,
                    subtitle_id,
                    subtitle_hidden,
                    audio_lang,
                    subtitle_lang,
                    external_subtitles,
                    audio_files,
                ),
                &legacy_url,
            );
        };
        return spawn_player_by_id(
            inferred_id,
            inferred_id,
            clean,
            settings,
            safe_url,
            &legacy_url,
            title,
            start_seconds,
            token,
            audio_id,
            subtitle_id,
            subtitle_hidden,
            audio_lang,
            subtitle_lang,
            external_subtitles,
            audio_files,
        );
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
            "No system media player found (checked MPV, VLC, MPC-HC, MPC-BE, PotPlayer, SMPlayer, Celluloid, IINA). Install MPV/VLC or switch to Inbuilt Player in Settings.".to_string()
        );
    };

    spawn_player_by_id(
        player.id.as_str(),
        &player.name,
        &player.path,
        settings,
        safe_url,
        &legacy_url,
        title,
        start_seconds,
        token,
        audio_id,
        subtitle_id,
        subtitle_hidden,
        audio_lang,
        subtitle_lang,
        external_subtitles,
        audio_files,
    )
}

/// What the MPV preset passes to mpv besides the executable and its IPC path. A custom
/// executable that takes mpv's options gets the same.
#[derive(Clone, Copy)]
struct MpvOptions<'a> {
    stream_url: &'a str,
    title: &'a str,
    start_seconds: Option<u64>,
    hwdec: Option<&'a str>,
    token: Option<&'a str>,
    audio_id: Option<&'a str>,
    subtitle_id: Option<&'a str>,
    /// Load the subtitle track without showing it, as [`mpv_track_args`] says.
    subtitle_hidden: bool,
    audio_lang: Option<&'a str>,
    subtitle_lang: Option<&'a str>,
    cache_size: Option<&'a str>,
    passthrough: Option<bool>,
    external_subtitles: &'a [crate::backend::inbuilt_player::ExternalSubtitle],
    /// Sound files the server streams apart from the video, as [`mpv_track_args`] says.
    audio_files: &'a [String],
}

impl<'a> MpvOptions<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        settings: &'a MpvEngineSettings,
        stream_url: &'a str,
        title: &'a str,
        start_seconds: Option<u64>,
        token: Option<&'a str>,
        audio_id: Option<&'a str>,
        subtitle_id: Option<&'a str>,
        subtitle_hidden: bool,
        audio_lang: Option<&'a str>,
        subtitle_lang: Option<&'a str>,
        external_subtitles: &'a [crate::backend::inbuilt_player::ExternalSubtitle],
        audio_files: &'a [String],
    ) -> Self {
        Self {
            stream_url,
            title,
            start_seconds,
            hwdec: Some(&settings.hwdec),
            token,
            audio_id,
            subtitle_id,
            subtitle_hidden,
            audio_lang,
            subtitle_lang,
            cache_size: Some(&settings.cache_size),
            passthrough: Some(settings.audio_passthrough),
            external_subtitles,
            audio_files,
        }
    }
}

fn spawn_mpv_at(
    mpv_path: &str,
    opts: &MpvOptions<'_>,
) -> std::result::Result<ExternalPlayerLaunch, String> {
    let ipc_path = next_mpv_ipc_path("mpv");
    let (mut cmd, subtitle_hidden) = mpv_command(mpv_path, &ipc_path, opts)?;
    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn MPV: {:#}", e))?;

    Ok(ExternalPlayerLaunch {
        player_id: "mpv".to_string(),
        message: format!("MPV spawned successfully using {}", mpv_path),
        child: Some(child),
        monitor: Some(ExternalPlayerMonitor::MpvIpc {
            ipc_path,
            mpris_fallback_hint: None,
            subtitle_hidden,
        }),
        start_seconds: opts.start_seconds.unwrap_or(0),
        notice: None,
    })
}

/// mpv's command line for a stream, with its JSON IPC server at `ipc_path`, and whether its
/// subtitles start loaded but hidden (for [`HiddenSubtitleWatch`]).
fn mpv_command(
    mpv_path: &str,
    ipc_path: &str,
    opts: &MpvOptions<'_>,
) -> std::result::Result<(Command, bool), String> {
    let MpvOptions {
        stream_url,
        title,
        start_seconds,
        hwdec,
        token,
        audio_id,
        subtitle_id,
        subtitle_hidden,
        audio_lang,
        subtitle_lang,
        cache_size,
        passthrough,
        external_subtitles,
        audio_files,
    } = *opts;
    let is_file = Path::new(stream_url).is_absolute();
    let address = if is_file {
        stream_url.to_owned()
    } else {
        let parsed_url = url::Url::parse(stream_url.trim())
            .map_err(|_| "Invalid playback stream URL".to_string())?;
        if !matches!(parsed_url.scheme(), "http" | "https") || parsed_url.host_str().is_none() {
            return Err("Unsupported stream URL scheme for mpv".to_string());
        }
        parsed_url.to_string()
    };
    let header_field = token.and_then(crate::backend::inbuilt_player::build_mpv_http_header_fields);
    let safe_stream_url = if header_field.is_some() {
        crate::backend::normalizer::strip_url_api_key(&address)
    } else {
        address
    };

    let mut cmd = Command::new(mpv_path);
    cmd.arg(format!("--title=CrustyFin - {}", title));
    cmd.arg("--force-window=immediate");
    let hwdec_caps = crate::platform::hwdec::detect();
    let resolved_hwdec = match hwdec {
        Some(raw) => hwdec_caps.resolve_hwdec(raw),
        None => hwdec_caps.default_hwdec(),
    };
    cmd.arg(format!("--hwdec={}", resolved_hwdec));
    cmd.arg(format!("--input-ipc-server={}", ipc_path));
    // Only Jellyfin streams are ever passed in; never let the ytdl hook spawn yt-dlp from PATH.
    cmd.arg("--ytdl=no");
    cmd.arg("--cache=yes");

    let cache_mb = cache_size.unwrap_or("512");
    cmd.arg(format!("--demuxer-max-bytes={}M", cache_mb));
    cmd.arg("--demuxer-readahead-secs=60");

    if passthrough.unwrap_or(false) {
        cmd.arg("--audio-spdif=ac3,dts,eac3,truehd,dtshd");
    }

    if let Some(sec) = start_seconds
        && sec > 0 {
            cmd.arg(format!("--start={}", sec));
        }

    let (track_args, subtitle_hidden) = mpv_track_args(
        audio_id,
        subtitle_id,
        subtitle_hidden,
        audio_lang,
        subtitle_lang,
        external_subtitles,
        audio_files,
    );
    cmd.args(track_args);

    if let Some(hdr) = header_field {
        cmd.arg(format!("--http-header-fields={}", hdr));
    }

    cmd.arg("--");
    cmd.arg(&safe_stream_url);
    Ok((cmd, subtitle_hidden))
}

/// mpv's options for which audio and subtitle tracks play, and the sound files the server streams
/// apart from the video (`audio_files`). With `subtitle_hidden`, the subtitle
/// track loads but doesn't show (`--sub-visibility=no`), so turning subtitles on is instant: the
/// second value says whether that applies, since it needs a track to load.
fn mpv_track_args(
    audio_id: Option<&str>,
    subtitle_id: Option<&str>,
    subtitle_hidden: bool,
    audio_lang: Option<&str>,
    subtitle_lang: Option<&str>,
    external_subtitles: &[crate::backend::inbuilt_player::ExternalSubtitle],
    audio_files: &[String],
) -> (Vec<String>, bool) {
    let mut args = Vec::new();
    if let Some(aid) = audio_id
        && !aid.trim().is_empty() {
            args.push(format!("--aid={}", aid.trim()));
        }

    // A sound file the server streams apart from the video, such as a dub stored next to it. mpv
    // numbers it after the stream's own sound tracks, which is the id the request computed.
    for file in audio_files {
        let Ok(u) = url::Url::parse(file) else { continue };
        if matches!(u.scheme(), "http" | "https") {
            args.push(format!("--audio-files-append={}", u));
        }
    }

    // Subtitle files stored next to the video come from the server separately; mpv numbers them
    // after the stream's own subtitle tracks, which is the id the request computed.
    let mut subtitle_id = subtitle_id.map(str::to_string);
    for sub in external_subtitles {
        let address = if Path::new(&sub.url).is_absolute() {
            sub.url.clone()
        } else {
            match url::Url::parse(&sub.url) {
                Ok(u) if matches!(u.scheme(), "http" | "https") => u.to_string(),
                _ => continue,
            }
        };
        args.push(format!("--sub-files-append={address}"));
        if sub.select {
            subtitle_id = Some(sub.mpv_track_id.to_string());
        }
    }

    let sid = subtitle_id.as_deref().map(str::trim).filter(|sid| !sid.is_empty());
    if let Some(sid) = sid {
        args.push(format!("--sid={}", sid));
    }
    let subtitle_hidden = subtitle_hidden && sid.is_some_and(|sid| sid != "no");
    if subtitle_hidden {
        args.push("--sub-visibility=no".to_string());
    }

    if let Some(alang) = audio_lang
        && !alang.trim().is_empty() {
            args.push(format!("--alang={}", alang.trim()));
        }

    if let Some(slang) = subtitle_lang
        && !slang.trim().is_empty() {
            args.push(format!("--slang={}", slang.trim()));
        }
    (args, subtitle_hidden)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_is_played_from_its_file_and_nothing_else() {
        let dir = std::env::temp_dir();
        let (film, subs) = (dir.join("Film & 1.mkv"), dir.join("3.srt"));
        let subtitles = [crate::backend::inbuilt_player::ExternalSubtitle {
            url: subs.to_string_lossy().into_owned(),
            title: "German".into(),
            lang: Some("ger".into()),
            mpv_track_id: 2,
            select: true,
        }];
        let (settings, film) = (MpvEngineSettings::default(), film.to_string_lossy().into_owned());
        let opts = MpvOptions::new(
            &settings, &film, "Film", None, None, None, None, false, None, None, &subtitles, &[],
        );
        let (cmd, _) = mpv_command("mpv", "ipc", &opts).unwrap();
        let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args.last(), Some(&film));
        assert!(args.contains(&format!("--sub-files-append={}", subtitles[0].url)));
        assert!(args.contains(&"--sid=2".to_owned()));
        assert!(!args.iter().any(|a| a.contains("http")), "{args:?}");

        let gone = spawn_external_player(
            &settings, &film, "Film", None, Some("tok"), true, None, None, false, None, None, &[], &[],
        );
        assert!(gone.err().unwrap().contains("isn't there"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_mpv_builds_gate_matches_the_running_macos_version() {
        let out = Command::new("sw_vers")
            .arg("-productVersion")
            .output()
            .expect("sw_vers runs");
        let version = String::from_utf8_lossy(&out.stdout);
        let major: u64 = version.trim().split('.').next().unwrap().parse().unwrap();
        assert_eq!(macos_runs_mpv_builds(), major >= MPV_BUILDS_MIN_MACOS);
        assert!(
            MPV_BUILDS_NEED_NEWER_MACOS.chars().count() <= 200,
            "user_facing_error cuts at 200"
        );
    }

    #[test]
    fn macs_prefer_homebrews_libmpv_to_the_bundled_one_and_never_borrow_iinas() {
        let managed = Path::new("/Users/someone/Library/Application Support/CrustyFin/mpv");
        let exe_dir = Path::new("/Applications/CrustyFin.app/Contents/MacOS");
        let paths = libmpv_search_paths("macos", managed, Some(exe_dir));
        assert_eq!(
            paths[0],
            (managed.join("libmpv.2.dylib"), MpvInstallSource::Managed)
        );
        let at = |wanted: &str| paths.iter().position(|(p, _)| p == Path::new(wanted));
        let homebrew = at("/opt/homebrew/lib/libmpv.2.dylib").expect("Homebrew is searched");
        let bundled = at("/Applications/CrustyFin.app/Contents/Frameworks/libmpv.dylib")
            .expect("the libmpv the release ships in Frameworks is searched");
        assert!(homebrew < bundled);
        assert_eq!(paths[bundled].1, MpvInstallSource::Bundled);
        assert!(
            paths
                .iter()
                .all(|(p, _)| !p.to_string_lossy().contains("IINA")),
            "{paths:?}"
        );
    }

    #[test]
    fn the_bundled_libmpv_reports_the_version_the_release_recorded() {
        let root =
            std::env::temp_dir().join(format!("crustyfin-bundled-libmpv-{}", std::process::id()));
        let contents = root.join("CrustyFin.app").join("Contents");
        std::fs::create_dir_all(contents.join("Frameworks")).unwrap();
        std::fs::create_dir_all(contents.join("Resources")).unwrap();
        std::fs::write(
            contents.join("Resources").join("libmpv-version"),
            "v0.36.0\n",
        )
        .unwrap();
        let mac = bundled_libmpv_version(&contents.join("Frameworks").join("libmpv.dylib"));
        let unmarked = bundled_libmpv_version(&contents.join("MacOS").join("libmpv.dylib"));
        let windows_dir = root.join("CrustyFin-windows");
        std::fs::create_dir_all(&windows_dir).unwrap();
        std::fs::write(windows_dir.join(".libmpv-version"), "v0.42.0").unwrap();
        let windows = bundled_libmpv_version(&windows_dir.join("libmpv-2.dll"));
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(mac.as_deref(), Some("v0.36.0"));
        assert_eq!(windows.as_deref(), Some("v0.42.0"));
        assert_eq!(unmarked, None);
    }

    #[test]
    fn windows_and_linux_keep_their_libmpv_search_order() {
        let managed = Path::new("managed");
        let exe_dir = Path::new("app");
        let names = |os| {
            libmpv_search_paths(os, managed, Some(exe_dir))
                .into_iter()
                .map(|(p, source)| (p.to_string_lossy().replace('\\', "/"), source))
                .collect::<Vec<_>>()
        };
        let windows = names("windows");
        assert_eq!(
            windows[..2],
            [
                (
                    "managed/libmpv-2.dll".to_string(),
                    MpvInstallSource::Managed
                ),
                ("app/libmpv-2.dll".to_string(), MpvInstallSource::Bundled),
            ]
        );
        assert!(
            windows[2..]
                .iter()
                .all(|(_, s)| *s == MpvInstallSource::System)
        );
        let linux = names("linux");
        assert_eq!(
            linux[0],
            ("managed/libmpv.so.2".to_string(), MpvInstallSource::Managed)
        );
        assert_eq!(
            linux[1],
            ("app/libmpv.so.2".to_string(), MpvInstallSource::Bundled)
        );
        // Debian/Ubuntu and Fedora/openSUSE keep it in different places.
        for path in [
            "/usr/lib/x86_64-linux-gnu/libmpv.so.2",
            "/usr/lib64/libmpv.so.2",
        ] {
            assert!(linux.iter().any(|(p, _)| p == path), "{path}");
        }
    }

    fn fake_pe(characteristics: u16) -> Vec<u8> {
        let mut img = vec![0u8; 512];
        img[..2].copy_from_slice(b"MZ");
        img[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        img[0x80..0x84].copy_from_slice(b"PE\0\0");
        img[0x80 + 22..0x80 + 24].copy_from_slice(&characteristics.to_le_bytes());
        img
    }

    #[test]
    fn pe_dll_check_accepts_only_dll_images() {
        assert!(is_pe_dll_image(&fake_pe(0x2022)));
        assert!(!is_pe_dll_image(&fake_pe(0x0022)), "an exe is not a DLL");
        assert!(!is_pe_dll_image(b"<html>404</html>"));
        assert!(!is_pe_dll_image(&[]));
        let mut bad_offset = fake_pe(0x2022);
        bad_offset[0x3C..0x40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(!is_pe_dll_image(&bad_offset), "e_lfanew past the buffer must not panic");
        let mut truncated = fake_pe(0x2022);
        truncated.truncate(0x90);
        assert!(!is_pe_dll_image(&truncated));
    }

    #[test]
    fn replace_file_atomically_swaps_in_staged_file() {
        let dir = std::env::temp_dir().join(format!("crustyfin-replace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("libmpv-2.dll");
        let staged = dir.join("libmpv-2.dll.part");
        std::fs::write(&dest, b"old").unwrap();
        std::fs::write(&staged, b"new").unwrap();
        replace_file_atomically(&staged, &dest).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"new");
        assert!(!staged.exists());
        // Fresh install (no previous file) works too.
        std::fs::remove_file(&dest).unwrap();
        std::fs::write(&staged, b"first").unwrap();
        replace_file_atomically(&staged, &dest).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"first");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mpv_downloads_refuse_untrusted_hosts() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        for url in [
            "http://github.com/mpv-player/mpv/releases/download/v1/mpv.zip",
            "https://evil.example/mpv.zip",
            "https://user:pw@github.com/mpv.zip",
        ] {
            let release = MpvReleaseInfo {
                tag_name: "v1".into(),
                asset_name: "mpv.zip".into(),
                download_url: url.into(),
                size_bytes: Some(10),
            };
            let err = rt
                .block_on(download_release_archive(&release, "MPV archive"))
                .expect_err(url);
            assert!(!format!("{err:#}").contains("HTTP"), "{url} must be refused before any request: {err:#}");
        }
    }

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
                browser_download_url: "https://example.com/pdb.zip".into(),
                size: None,
            },
            GhReleaseAsset {
                name: "mpv-v0.42.0-x86_64-pc-windows-msvc.zip".into(),
                browser_download_url: "https://example.com/win.zip".into(),
                size: Some(28_696_222),
            },
            GhReleaseAsset {
                name: "mpv-v0.42.0-macos-15-arm.zip".into(),
                browser_download_url: "https://example.com/mac-arm.zip".into(),
                size: Some(48_835_385),
            },
            GhReleaseAsset {
                name: "mpv-v0.42.0-macos-15-intel.zip".into(),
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

    #[test]
    fn parses_mpv_ipc_json_replies_skipping_events() {
        let stream = concat!(
            r#"{"event":"file-loaded"}"#,
            "\n",
            r#"{"data":1842.75,"request_id":1,"error":"success"}"#,
            "\n",
            r#"{"data":true,"request_id":2,"error":"success"}"#,
            "\n",
            r#"{"data":5400.0,"request_id":3,"error":"success"}"#,
            "\n",
            r#"{"data":false,"request_id":4,"error":"success"}"#,
            "\n",
        );
        let mut out_written = Vec::new();
        let state = query_mpv_ipc_over_rw(&mut out_written, stream.as_bytes()).unwrap();
        assert_eq!(out_written, MPV_IPC_BATCH);
        assert_eq!(state.position_secs, Some(1842.75));
        assert_eq!(state.paused, Some(true));
        assert_eq!(state.duration_secs, Some(5400.0));
        assert!(!state.eof_reached);
    }

    #[test]
    fn handles_unavailable_mpv_ipc_properties_cleanly() {
        let stream = concat!(
            r#"{"request_id":1,"error":"property unavailable"}"#,
            "\n",
            r#"{"data":false,"request_id":2,"error":"success"}"#,
            "\n",
            r#"{"request_id":3,"error":"property unavailable"}"#,
            "\n",
            r#"{"data":true,"request_id":4,"error":"success"}"#,
            "\n",
        );
        let mut out_written = Vec::new();
        let state = query_mpv_ipc_over_rw(&mut out_written, stream.as_bytes()).unwrap();
        assert_eq!(state.position_secs, None);
        assert_eq!(state.paused, Some(false));
        assert_eq!(state.duration_secs, None);
        assert!(state.eof_reached);
    }

    #[test]
    fn queries_live_mpv_ipc_pipe_if_installed() {
        let Some(mpv_path) = find_mpv_binary() else {
            return;
        };
        #[cfg(target_os = "windows")]
        let ipc_path = format!(r"\\.\pipe\crustyfin-test-ipc-{}", std::process::id());
        #[cfg(not(target_os = "windows"))]
        let ipc_path = std::env::temp_dir()
            .join(format!("crustyfin-test-ipc-{}.sock", std::process::id()))
            .to_string_lossy()
            .into_owned();

        let mut cmd = Command::new(&mpv_path);
        cmd.args([
            "--no-config",
            "--idle=yes",
            "--vo=null",
            "--ao=null",
            "--really-quiet",
            &format!("--input-ipc-server={}", ipc_path),
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }

        let child = cmd.spawn().expect("spawn live mpv for IPC test");
        struct KillOnDrop(
            std::process::Child,
            #[cfg_attr(target_os = "windows", allow(dead_code))] String,
        );
        impl Drop for KillOnDrop {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
                #[cfg(not(target_os = "windows"))]
                let _ = std::fs::remove_file(&self.1);
            }
        }
        let _guard = KillOnDrop(child, ipc_path.clone());

        let mut first = None;
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if let Ok(state) = query_mpv_ipc_state(&ipc_path) {
                first = Some(state);
                break;
            }
        }
        let s1 = first.expect("first query_mpv_ipc_state call should succeed against live mpv");
        assert_eq!(s1.paused, Some(false));
        let s2 = query_mpv_ipc_state(&ipc_path)
            .expect("second sequential query_mpv_ipc_state call should reuse pipe cleanly");
        assert_eq!(s2.paused, Some(false));
    }

    #[test]
    fn parses_vlc_status_json_states_cleanly() {
        let playing = parse_vlc_status_json(
            r#"{"state":"playing","time":1432,"length":5400,"position":0.265}"#,
        )
        .unwrap();
        assert_eq!(playing.position_secs, Some(1432.0));
        assert_eq!(playing.duration_secs, Some(5400.0));
        assert_eq!(playing.paused, Some(false));
        assert!(!playing.stopped);

        let paused = parse_vlc_status_json(r#"{"state":"paused","time":45.5,"length":0}"#).unwrap();
        assert_eq!(paused.position_secs, Some(45.5));
        assert_eq!(paused.duration_secs, None);
        assert_eq!(paused.paused, Some(true));
        assert!(!paused.stopped);

        let stopped =
            parse_vlc_status_json(r#"{"state":"stopped","time":0,"length":0,"position":0}"#)
                .unwrap();
        assert!(stopped.stopped);
        assert_eq!(stopped.position_secs, None);

        assert!(parse_vlc_status_json("{not json").is_none());
    }

    #[test]
    fn queries_vlc_http_loopback_with_basic_auth_and_chunked_encoding() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let password = "secret-pw".to_string();
        let expected_auth = {
            use base64::Engine as _;
            let token = base64::engine::general_purpose::STANDARD.encode(format!(":{password}"));
            format!("authorization: basic {}", token.to_ascii_lowercase())
        };

        let jh = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut req = Vec::new();
            let mut buf = [0u8; 1024];
            while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = conn.read(&mut buf).unwrap();
                assert!(n > 0, "client closed before sending headers");
                req.extend_from_slice(&buf[..n]);
            }
            let req = String::from_utf8_lossy(&req).to_ascii_lowercase();
            assert!(req.contains("get /requests/status.json http/1.1"));
            assert!(req.contains(&expected_auth));
            let payload = r#"{"state":"playing","time":321,"length":1800}"#;
            let chunk = format!("{:x}\r\n{}\r\n0\r\n\r\n", payload.len(), payload);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{}",
                chunk
            );
            conn.write_all(resp.as_bytes()).unwrap();
        });

        let state = query_vlc_http_state(port, &password).unwrap();
        jh.join().unwrap();
        assert_eq!(state.position_secs, Some(321.0));
        assert_eq!(state.duration_secs, Some(1800.0));
        assert_eq!(state.paused, Some(false));
    }

    #[test]
    fn parses_mpc_hc_variables_html_and_ini_and_potplayer_values() {
        let html = r#"<html><body>
            <p id="state">1</p>
            <p id="position">1432500</p>
            <p id="duration">5400000</p>
        </body></html>"#;
        let st = parse_mpc_hc_variables_html(html).unwrap();
        assert_eq!(st.paused, Some(true));
        assert_eq!(st.position_secs, Some(1432.5));
        assert_eq!(st.duration_secs, Some(5400.0));
        assert!(!st.stopped);

        let stopped_html = r#"<p id="state">0</p><p id="position">0</p>"#;
        assert!(parse_mpc_hc_variables_html(stopped_html).unwrap().stopped);

        let ini = "[Settings]\nEnableWebServer=1\nWebServerPort=14580\n";
        let cfg = parse_mpc_ini_str(MpcFlavor::Hc, ini);
        assert_eq!(cfg.enabled, Some(true));
        assert_eq!(cfg.port, 14580);

        let pot = parse_potplayer_wm_values(Some(2), Some(95_000), Some(3_600_000)).unwrap();
        assert_eq!(pot.paused, Some(false));
        assert_eq!(pot.position_secs, Some(95.0));
        assert_eq!(pot.duration_secs, Some(3600.0));
        assert!(parse_potplayer_wm_values(Some(0), Some(0), Some(0)).unwrap().stopped);
    }

    #[test]
    fn infers_external_player_ids_for_custom_paths() {
        assert_eq!(infer_player_id_from_path(r"C:\Program Files\VideoLAN\VLC\vlc.exe"), Some("vlc"));
        assert_eq!(
            infer_player_id_from_path("/Applications/IINA.app/Contents/MacOS/iina-cli"),
            Some("iina")
        );
        assert_eq!(infer_player_id_from_path("/usr/bin/celluloid"), Some("celluloid"));
        assert_eq!(infer_player_id_from_path(r"C:\Program Files\MPC-HC\mpc-hc64.exe"), Some("mpc-hc"));
        assert_eq!(infer_player_id_from_path(r"C:\Program Files\DAUM\PotPlayer\PotPlayerMini64.exe"), Some("potplayer"));
        assert_eq!(infer_player_id_from_path(r"C:\Program Files\MPC-BE\mpc-be64.exe"), Some("mpc-be"));
        assert_eq!(infer_player_id_from_path(r"C:\Program Files (x86)\MPC-BE\mpc-be.exe"), Some("mpc-be"));
        assert_eq!(infer_player_id_from_path("/usr/bin/smplayer"), Some("smplayer"));
        assert_eq!(infer_player_id_from_path("C:/Program Files/MPC-BE/mpc-be64.exe"), Some("mpc-be"));
        assert_eq!(infer_player_id_from_path("/usr/bin/custom-player"), None);
        assert_eq!(infer_player_id_from_path("/home/me/bin/play-with-mpv.sh"), None);
        // Only the file's own name counts.
        assert_eq!(infer_player_id_from_path(r"C:\Tools\PotPlayer\play-mpv.cmd"), None);
        assert_eq!(infer_player_id_from_path("/home/me/bin/test-mpc-be"), None);
        assert_eq!(infer_player_id_from_path(r"C:\Tools\my-mpv.exe"), None);
        assert_eq!(infer_player_id_from_path(r"C:\Tools\PotPlayerResume.bat"), None);
        assert_eq!(infer_player_id_from_path(r"C:\Program Files\DAUM\PotPlayer\PotPlayer64.exe"), Some("potplayer"));

        assert_eq!(recognised_player_name(r#""C:\Program Files\VideoLAN\VLC\vlc.exe""#), Some("VLC"));
        assert_eq!(recognised_player_name(r"C:\Program Files\MPC-BE\mpc-be64.exe"), Some("MPC-BE"));
        assert_eq!(recognised_player_name("/usr/bin/mpv"), Some("MPV"));
        assert_eq!(recognised_player_name("/home/me/bin/play-with-mpv.sh"), None);
        assert_eq!(recognised_player_name(""), None);
    }

    fn args_of(cmd: &Command) -> Vec<String> {
        cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    fn env_of(cmd: &Command, name: &str) -> Option<String> {
        cmd.get_envs()
            .find(|(k, _)| *k == std::ffi::OsStr::new(name))
            .and_then(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()))
    }

    fn engine_settings() -> MpvEngineSettings {
        MpvEngineSettings {
            hwdec: "auto-safe".to_string(),
            cache_size: "512".to_string(),
            playback_mode: crate::backend::models::PlaybackEngineMode::External,
            external_player_id: "custom".to_string(),
            custom_player_path: "/home/me/bin/play-with-mpv.sh".to_string(),
            custom_player_takes_mpv_options: true,
            ..MpvEngineSettings::default()
        }
    }

    const STREAM: &str = "http://192.168.10.50:8096/Videos/abc/stream?Static=true&MediaSourceId=abc";

    #[test]
    fn a_custom_executable_that_takes_mpv_options_resumes_and_is_followed_like_mpv() {
        let settings = engine_settings();
        // A dub stored next to the video, which the server streams apart.
        let dub = ["http://192.168.10.50:8096/Audio/abc/master.m3u8?AudioStreamIndex=0".to_string()];
        let opts = MpvOptions::new(
            &settings,
            STREAM,
            "Film",
            Some(1432),
            Some("tok123"),
            Some("2"),
            Some("3"),
            // Subtitles set to Off: loaded but hidden, as for the MPV preset.
            true,
            Some("eng"),
            Some("fre"),
            &[],
            &dub,
        );
        let (cmd, monitor) = unrecognised_custom_command(
            "/home/me/bin/play-with-mpv.sh",
            true,
            "/tmp/crustyfin-custom-1-1.sock",
            &opts,
            "http://legacy",
        )
        .unwrap();
        assert_eq!(cmd.get_program(), "/home/me/bin/play-with-mpv.sh");
        let args = args_of(&cmd);
        for expected in [
            "--title=CrustyFin - Film",
            "--input-ipc-server=/tmp/crustyfin-custom-1-1.sock",
            "--start=1432",
            "--aid=2",
            "--audio-files-append=http://192.168.10.50:8096/Audio/abc/master.m3u8?AudioStreamIndex=0",
            "--sid=3",
            "--sub-visibility=no",
            "--alang=eng",
            "--slang=fre",
            "--ytdl=no",
            "--demuxer-max-bytes=512M",
            r#"--http-header-fields=Authorization: MediaBrowser Token="tok123""#,
        ] {
            assert!(args.iter().any(|a| a == expected), "missing {expected} in {args:?}");
        }
        // The stream comes last, after `--`, with the token in the header instead of the URL.
        assert_eq!(args[args.len() - 2], "--");
        assert_eq!(args[args.len() - 1], STREAM);
        assert_eq!(env_of(&cmd, CUSTOM_PLAYER_START_ENV).as_deref(), Some("1432"));
        assert_eq!(
            env_of(&cmd, CUSTOM_PLAYER_IPC_ENV).as_deref(),
            Some("/tmp/crustyfin-custom-1-1.sock")
        );
        assert_eq!(
            monitor,
            ExternalPlayerMonitor::MpvIpc {
                ipc_path: "/tmp/crustyfin-custom-1-1.sock".to_string(),
                mpris_fallback_hint: Some(String::new()),
                subtitle_hidden: true,
            }
        );
    }

    #[test]
    fn a_batch_file_that_takes_mpv_options_gets_no_quote_marks() {
        let settings = engine_settings();
        let legacy = format!("{STREAM}&ApiKey=tok123");
        let sub = |url: &str| crate::backend::inbuilt_player::ExternalSubtitle {
            url: url.to_string(),
            title: "English".to_string(),
            lang: None,
            mpv_track_id: 2,
            select: false,
        };
        let subs = [
            sub("http://192.168.10.50:8096/Videos/abc/abc/Subtitles/3/Stream.srt"),
            sub("https://subs.example.org/film.srt"),
        ];
        let opts = MpvOptions::new(
            &settings, STREAM, "Film & \"Friends\" 100%\r\nPart 2", Some(42), Some("tok123"), None,
            None, false, None, None, &subs, &[],
        );
        for script in [r"C:\Tools\play.bat", r"C:\Tools\PLAY.CMD"] {
            let (cmd, _) =
                unrecognised_custom_command(script, true, r"\\.\pipe\x", &opts, &legacy).unwrap();
            let args = args_of(&cmd);
            assert!(args.iter().any(|a| a == "--start=42"));
            if cfg!(target_os = "windows") {
                assert!(args.iter().all(|a| !a.contains('"')), "quote mark in {args:?}");
                // A line break would stop the batch file from starting at all.
                assert!(args.iter().any(|a| a == "--title=CrustyFin - Film & 'Friends' 100%  Part 2"));
                assert_eq!(args.last(), Some(&legacy), "the sign-in goes in the URL");
                // So do subtitle files from the same server, and only those.
                assert!(args.iter().any(|a| a
                    == "--sub-files-append=http://192.168.10.50:8096/Videos/abc/abc/Subtitles/3/Stream.srt?ApiKey=tok123"));
                assert!(args.iter().any(|a| a == "--sub-files-append=https://subs.example.org/film.srt"));
            } else {
                // Elsewhere a script gets its arguments as they are.
                assert!(args.iter().any(|a| a.starts_with(r#"--title=CrustyFin - Film & "Friends""#)));
                assert!(args.iter().any(|a| a.starts_with("--http-header-fields=")));
            }
        }
        // An executable is quoted the usual way and keeps the header.
        let (cmd, _) =
            unrecognised_custom_command(r"C:\Tools\mpvnet.exe", true, r"\\.\pipe\x", &opts, &legacy).unwrap();
        assert!(args_of(&cmd).iter().any(|a| a.starts_with("--http-header-fields=")));
        assert_eq!(args_of(&cmd).last().map(String::as_str), Some(STREAM));
    }

    #[test]
    fn any_other_custom_executable_gets_only_the_url_and_the_resume_point_in_its_environment() {
        let settings = MpvEngineSettings {
            custom_player_takes_mpv_options: false,
            ..engine_settings()
        };
        let legacy = format!("{STREAM}&ApiKey=tok123");
        for (start, env_start) in [(Some(5025), "5025"), (Some(0), "0"), (None, "0")] {
            let opts = MpvOptions::new(
                &settings, STREAM, "Film", start, Some("tok123"), None, Some("3"), true, None, None,
                &[], &[],
            );
            let (cmd, monitor) = unrecognised_custom_command(
                r"C:\Tools\player.cmd",
                false,
                r"\\.\pipe\crustyfin-custom-1-2",
                &opts,
                &legacy,
            )
            .unwrap();
            assert_eq!(args_of(&cmd), vec![legacy.clone()]);
            assert_eq!(env_of(&cmd, CUSTOM_PLAYER_START_ENV).as_deref(), Some(env_start));
            assert_eq!(
                env_of(&cmd, CUSTOM_PLAYER_IPC_ENV).as_deref(),
                Some(r"\\.\pipe\crustyfin-custom-1-2")
            );
            // A script that hands the path to mpv is followed; anything else isn't, harmlessly.
            // The URL alone loads no subtitles, so none are waiting hidden.
            assert!(matches!(
                monitor,
                ExternalPlayerMonitor::MpvIpc { ref ipc_path, subtitle_hidden: false, .. }
                    if ipc_path == r"\\.\pipe\crustyfin-custom-1-2"
            ));
        }
    }

    #[test]
    fn potplayer_smplayer_and_mpc_players_are_told_where_to_resume() {
        let url = "http://h/stream?ApiKey=t";
        assert_eq!(
            args_of(&potplayer_command("PotPlayerMini64.exe", Some(5025), url)),
            vec![url.to_string(), "/seek=01:23:45".to_string()]
        );
        assert_eq!(
            args_of(&potplayer_command("PotPlayerMini64.exe", Some(59), url)),
            vec![url.to_string(), "/seek=00:00:59".to_string()]
        );
        assert_eq!(
            args_of(&smplayer_command("smplayer", Some(95), url)),
            vec!["-start".to_string(), "95".to_string(), url.to_string()]
        );
        assert_eq!(
            args_of(&mpc_command("mpc-be64.exe", Some(95), url)),
            vec![url.to_string(), "/start".to_string(), "95000".to_string()]
        );
        for start in [None, Some(0)] {
            assert_eq!(args_of(&potplayer_command("p", start, url)), vec![url.to_string()]);
            assert_eq!(args_of(&smplayer_command("s", start, url)), vec![url.to_string()]);
            assert_eq!(args_of(&mpc_command("m", start, url)), vec![url.to_string()]);
        }
    }

    /// Runs a real wrapper script around mpv through `spawn_external_player`, both ways the
    /// custom setting can be. Only with `CRUSTYFIN_TEST_MPV` set to an mpv binary, since it starts
    /// mpv (without a window). On Windows the wrapper is a `.bat`, whose arguments go through
    /// cmd.exe, so it gets no quote marks: the sign-in goes in the URL and the title's quote
    /// marks become apostrophes. Elsewhere the sign-in header must reach the server whole.
    #[test]
    fn live_custom_wrapper_script_resumes_and_is_followed() {
        let Some(mpv) = std::env::var_os("CRUSTYFIN_TEST_MPV") else {
            eprintln!("skipped: set CRUSTYFIN_TEST_MPV to an mpv binary to run this test");
            return;
        };
        let mpv = mpv.to_string_lossy().into_owned();
        let dir = std::env::temp_dir().join(format!("crustyfin-wrapper-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        /// Ends the wrapper and the mpv it started, even when an assertion fails first.
        struct EndPlayer(std::process::Child, String);
        impl Drop for EndPlayer {
            fn drop(&mut self) {
                let _ = mpv_ipc_get(&self.1, "quit");
                std::thread::sleep(std::time::Duration::from_millis(300));
                #[cfg(target_os = "windows")]
                {
                    // The child is cmd.exe; mpv is its child.
                    let _ = Command::new("taskkill")
                        .args(["/T", "/F", "/PID", &self.0.id().to_string()])
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .status();
                }
                let _ = self.0.kill();
                let _ = self.0.wait();
                #[cfg(not(target_os = "windows"))]
                let _ = std::fs::remove_file(&self.1);
            }
        }

        for takes_mpv_options in [true, false] {
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let port = listener.local_addr().unwrap().port();
            listener.set_nonblocking(true).unwrap();
            let server = std::thread::spawn(move || {
                use std::io::{Read, Write};
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
                let mut conn = loop {
                    match listener.accept() {
                        Ok((conn, _)) => break conn,
                        Err(_) if std::time::Instant::now() < deadline => {
                            std::thread::sleep(std::time::Duration::from_millis(50));
                        }
                        Err(_) => return String::new(),
                    }
                };
                conn.set_nonblocking(false).unwrap();
                conn.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
                let mut req = Vec::new();
                let mut buf = [0u8; 2048];
                while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                    match conn.read(&mut buf) {
                        Ok(n) if n > 0 => req.extend_from_slice(&buf[..n]),
                        _ => break,
                    }
                }
                let _ = conn.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                String::from_utf8_lossy(&req).into_owned()
            });

            // Without mpv options, the script hands mpv the IPC path and the start itself.
            let common = "--no-config --idle=yes --vo=null --ao=null --really-quiet";
            #[cfg(target_os = "windows")]
            let wrapper = {
                let extra = if takes_mpv_options {
                    ""
                } else {
                    " --input-ipc-server=%CRUSTYFIN_IPC_SERVER% --start=%CRUSTYFIN_START_SECONDS%"
                };
                let path = dir.join(format!("play {takes_mpv_options}.bat"));
                std::fs::write(&path, format!("@echo off\r\n\"{mpv}\" {common}{extra} %*\r\n")).unwrap();
                path
            };
            #[cfg(not(target_os = "windows"))]
            let wrapper = {
                use std::os::unix::fs::PermissionsExt;
                let extra = if takes_mpv_options {
                    ""
                } else {
                    r#" --input-ipc-server="$CRUSTYFIN_IPC_SERVER" --start="$CRUSTYFIN_START_SECONDS""#
                };
                let path = dir.join(format!("play {takes_mpv_options}.sh"));
                std::fs::write(&path, format!("#!/bin/sh\nexec \"{mpv}\" {common}{extra} \"$@\"\n")).unwrap();
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
                path
            };

            let settings = MpvEngineSettings {
                custom_player_path: wrapper.to_string_lossy().into_owned(),
                custom_player_takes_mpv_options: takes_mpv_options,
                ..engine_settings()
            };
            let stream = format!("http://127.0.0.1:{port}/Videos/abc/stream?Static=true&MediaSourceId=abc");
            // Quote marks broke a batch file's options, and a line break stopped it starting.
            let title = "Film & \"Friends\" 100%\nPart 2";
            let mut launch = spawn_external_player(
                &settings, &stream, title, Some(42), Some("tok123"), false, None, None, false, None, None,
                &[], &[],
            )
            .unwrap();
            assert_eq!(launch.player_id, "custom");
            assert_eq!(launch.start_seconds, 42);
            let Some(ExternalPlayerMonitor::MpvIpc { ipc_path, .. }) = launch.monitor.clone() else {
                panic!("custom executables are watched over mpv IPC");
            };
            let _end = EndPlayer(launch.child.take().unwrap(), ipc_path.clone());

            // The IPC path reached mpv: through mpv's options, or through the environment.
            let mut state = None;
            for _ in 0..80 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if let Ok(s) = query_mpv_ipc_state(&ipc_path) {
                    state = Some(s);
                    break;
                }
            }
            assert!(state.is_some(), "mpv never answered on {ipc_path}");
            assert_eq!(mpv_ipc_get(&ipc_path, "options/start").as_deref(), Some("\"42\""));

            let request = server.join().unwrap();
            let lower = request.to_ascii_lowercase();
            if !takes_mpv_options || cfg!(target_os = "windows") {
                // The URL alone, or a batch file, which gets no quote marks: the token is in the URL.
                assert!(lower.contains("apikey=tok123"), "no token in the URL: {request}");
            } else {
                assert!(
                    lower.contains("authorization: mediabrowser token=\"tok123\""),
                    "header missing or mangled: {request}"
                );
                assert!(!lower.contains("apikey="), "token left in the URL: {request}");
            }
            if takes_mpv_options {
                let expected = if cfg!(target_os = "windows") {
                    "CrustyFin - Film & 'Friends' 100% Part 2"
                } else {
                    "CrustyFin - Film & \"Friends\" 100%\nPart 2"
                };
                let got = mpv_ipc_get(&ipc_path, "options/title")
                    .and_then(|json| serde_json::from_str::<String>(&json).ok());
                assert_eq!(got.as_deref(), Some(expected));
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Sends one mpv IPC command (`quit`) or reads one property, returning its JSON value.
    fn mpv_ipc_get(ipc_path: &str, what: &str) -> Option<String> {
        use std::io::{BufRead, Write};
        let command = if what == "quit" {
            r#"{"command":["quit"],"request_id":9}"#.to_string()
        } else {
            format!(r#"{{"command":["get_property","{what}"],"request_id":9}}"#)
        };
        #[cfg(target_os = "windows")]
        let (mut writer, reader) = {
            let pipe = std::fs::OpenOptions::new().read(true).write(true).open(ipc_path).ok()?;
            (pipe.try_clone().ok()?, pipe)
        };
        #[cfg(not(target_os = "windows"))]
        let (mut writer, reader) = {
            let s = std::os::unix::net::UnixStream::connect(ipc_path).ok()?;
            let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(500)));
            (s.try_clone().ok()?, s)
        };
        writer.write_all(format!("{command}\n").as_bytes()).ok()?;
        let mut lines = std::io::BufReader::new(reader).lines();
        for _ in 0..32 {
            let line = lines.next()?.ok()?;
            let v: serde_json::Value = serde_json::from_str(&line).ok()?;
            if v.get("request_id").and_then(|r| r.as_u64()) == Some(9) {
                return v.get("data").map(|d| d.to_string());
            }
        }
        None
    }

    #[test]
    fn reads_mpc_be_web_interface_settings_from_its_own_section() {
        let ini = "[Settings]\nWebServerPort=1\n[WebServer]\nEnableWebServer=1\nPort=14000\n";
        let cfg = parse_mpc_ini_str(MpcFlavor::Be, ini);
        assert_eq!(cfg.enabled, Some(true));
        assert_eq!(cfg.port, 14000);
        // MPC-HC's keys mean nothing to MPC-BE, and the other way round.
        let hc_ini = "[Settings]\nEnableWebServer=1\nWebServerPort=14580\n";
        assert_eq!(parse_mpc_ini_str(MpcFlavor::Be, hc_ini).enabled, None);
        assert_eq!(parse_mpc_ini_str(MpcFlavor::Hc, ini).enabled, None);

        let exe = PathBuf::from("players").join("mpc-be64.exe");
        let candidates = mpc_ini_candidates(MpcFlavor::Be, &exe.to_string_lossy());
        assert_eq!(candidates[0], PathBuf::from("players").join("mpc-be64.ini"));
        if let Some(appdata) = std::env::var_os("APPDATA") {
            assert_eq!(
                candidates[1],
                PathBuf::from(appdata).join("MPC-BE").join("mpc-be64.ini")
            );
        }

        // Windows programs write ini files as UTF-16 or with a UTF-8 byte-order mark.
        let dir = std::env::temp_dir().join(format!("crustyfin-ini-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let utf16 = dir.join("utf16.ini");
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(ini.encode_utf16().flat_map(u16::to_le_bytes));
        std::fs::write(&utf16, bytes).unwrap();
        let utf8_bom = dir.join("utf8.ini");
        std::fs::write(&utf8_bom, [&[0xEF, 0xBB, 0xBF][..], b"[WebServer]\nEnableWebServer=1\n"].concat())
            .unwrap();
        for path in [&utf16, &utf8_bom] {
            let text = read_ini_text(path).unwrap();
            assert_eq!(parse_mpc_ini_str(MpcFlavor::Be, &text).enabled, Some(true), "{path:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn external_mpv_with_subtitles_off_loads_the_track_hidden() {
        let file = crate::backend::inbuilt_player::ExternalSubtitle {
            url: "https://jf.example/Videos/1/1/Subtitles/3/0/Stream.srt".to_string(),
            title: "English".to_string(),
            lang: Some("eng".to_string()),
            mpv_track_id: 3,
            select: false,
        };
        // Subtitles off: the request loads track 2 to show later, and mpv must not show it now.
        let (args, hidden) =
            mpv_track_args(Some("1"), Some("2"), true, None, Some("eng"), std::slice::from_ref(&file), &[]);
        assert_eq!(
            args,
            [
                "--aid=1",
                "--sub-files-append=https://jf.example/Videos/1/1/Subtitles/3/0/Stream.srt",
                "--sid=2",
                "--sub-visibility=no",
                "--slang=eng",
            ]
        );
        assert!(hidden);

        // Subtitles off with no track to load: nothing to hide.
        let (args, hidden) = mpv_track_args(None, Some("no"), true, None, None, &[], &[]);
        assert_eq!(args, ["--sid=no"]);
        assert!(!hidden);

        // Subtitles on, from the stream or from a file next to the video: they show.
        let (args, hidden) = mpv_track_args(None, Some("1"), false, None, None, &[], &[]);
        assert_eq!(args, ["--sid=1"]);
        assert!(!hidden);
        let picked = crate::backend::inbuilt_player::ExternalSubtitle { select: true, ..file };
        let (args, hidden) = mpv_track_args(None, Some("no"), false, None, None, &[picked], &[]);
        assert_eq!(args.last().map(String::as_str), Some("--sid=3"));
        assert!(!args.iter().any(|a| a.starts_with("--sub-visibility")));
        assert!(!hidden);
    }

    #[test]
    fn external_mpv_plays_a_dub_the_server_streams_apart() {
        let dub = "https://jf.example/Audio/1/master.m3u8?AudioStreamIndex=0&PlaySessionId=p".to_string();
        // The stream has one sound track, so the dub is mpv's second.
        let (args, hidden) = mpv_track_args(
            Some("2"),
            Some("2"),
            true,
            None,
            Some("eng"),
            &[],
            &[dub.clone(), "file:///C:/elsewhere.mka".to_string()],
        );
        assert_eq!(
            args,
            [
                "--aid=2",
                &format!("--audio-files-append={dub}"),
                "--sid=2",
                "--sub-visibility=no",
                "--slang=eng",
            ]
        );
        assert!(hidden);
    }

    fn hidden_subtitle_watch() -> HiddenSubtitleWatch {
        HiddenSubtitleWatch::for_monitor(&ExternalPlayerMonitor::MpvIpc {
            ipc_path: "unused".to_string(),
            mpris_fallback_hint: None,
            subtitle_hidden: true,
        })
        .expect("a watch for subtitles that start hidden")
    }

    #[test]
    fn hidden_subtitles_show_when_the_user_picks_a_track_in_mpv() {
        use SubtitleWatchStep::*;
        let not_hidden = ExternalPlayerMonitor::MpvIpc {
            ipc_path: "unused".to_string(),
            mpris_fallback_hint: None,
            subtitle_hidden: false,
        };
        assert!(HiddenSubtitleWatch::for_monitor(&not_hidden).is_none());

        // `j` or the on-screen button picks the next track.
        let mut w = hidden_subtitle_watch();
        assert_eq!(w.next_step(false, Some(Some(2)), Some(false)), Wait);
        assert_eq!(w.next_step(true, Some(Some(2)), Some(false)), Wait);
        assert_eq!(w.next_step(true, None, None), Wait);
        assert_eq!(w.next_step(true, Some(Some(3)), Some(false)), ShowPicked);

        // The track menu lists the hidden track as on, so picking it there switches it off.
        let mut w = hidden_subtitle_watch();
        w.next_step(true, Some(Some(2)), Some(false));
        assert_eq!(w.next_step(true, Some(None), Some(false)), ShowAgain(2));

        // `v` shows them by itself: from then on, mpv's controls are the user's own.
        let mut w = hidden_subtitle_watch();
        w.next_step(true, Some(Some(2)), Some(false));
        assert_eq!(w.next_step(true, Some(Some(2)), Some(true)), Stop);

        // The file lacks the asked-for track, so mpv chose another as it loaded: not the user.
        let mut w = hidden_subtitle_watch();
        assert_eq!(w.next_step(false, Some(Some(5)), Some(false)), Wait);
        assert_eq!(w.next_step(true, Some(Some(1)), Some(false)), Wait);
        assert_eq!(w.next_step(true, Some(Some(1)), Some(false)), Wait);
        assert_eq!(w.next_step(true, Some(None), Some(false)), ShowAgain(1));
    }

    #[test]
    fn hidden_subtitle_watch_talks_to_mpv_over_ipc() {
        let reply = |id: u64, data: serde_json::Value| {
            format!("{}\n", serde_json::json!({ "data": data, "request_id": id, "error": "success" }))
        };
        let mut w = hidden_subtitle_watch();

        // First look, once the file has loaded: only reads.
        let stream = format!(
            "{}{}{}{}",
            r#"{"event":"file-loaded"}"#.to_string() + "\n",
            reply(1, 12.5.into()),
            reply(2, 2.into()),
            reply(3, false.into()),
        );
        let mut written = Vec::new();
        assert!(w.check_over_rw(&mut written, stream.as_bytes()).unwrap());
        let written = String::from_utf8(written).unwrap();
        assert!(written.contains(r#"["get_property","sid"]"#), "{written}");
        assert!(!written.contains("set_property"), "{written}");

        // The user switched the hidden track off from mpv's menu: select it again and show it.
        let stream = [
            reply(1, 14.0.into()),
            reply(2, false.into()),
            reply(3, false.into()),
            reply(4, serde_json::Value::Null),
            reply(5, serde_json::Value::Null),
        ]
        .concat();
        let mut written = Vec::new();
        assert!(!w.check_over_rw(&mut written, stream.as_bytes()).unwrap());
        let written = String::from_utf8(written).unwrap();
        assert!(written.contains(r#"{"command":["set_property","sid",2],"request_id":4}"#), "{written}");
        assert!(
            written.contains(r#"{"command":["set_property","sub-visibility",true],"request_id":5}"#),
            "{written}"
        );
    }
}


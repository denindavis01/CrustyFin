use std::path::Path;
use std::process::Command;

pub fn find_mpv_binary() -> Option<String> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            #[cfg(target_os = "windows")]
            let sidecar = dir.join("mpv.exe");
            #[cfg(not(target_os = "windows"))]
            let sidecar = dir.join("mpv");
            if sidecar.exists() {
                return Some(sidecar.to_string_lossy().into_owned());
            }
        }
    }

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

    // Check if in PATH
    if let Ok(output) = Command::new("mpv").arg("--version").output() {
        if output.status.success() {
            return Some("mpv".to_string());
        }
    }

    None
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
) -> Result<String, String> {
    let mpv_path = find_mpv_binary().ok_or_else(|| {
        #[cfg(target_os = "macos")]
        {
            "MPV executable not found. Install via Homebrew (`brew install mpv`) or place mpv.app in /Applications.".to_string()
        }
        #[cfg(target_os = "windows")]
        {
            "MPV executable not found. Checked 'C:\\Program Files\\MPV Player\\mpv.exe' and PATH.".to_string()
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

    // Dynamic cache size configuration from user settings
    let cache_mb = cache_size.unwrap_or("512");
    cmd.arg(format!("--demuxer-max-bytes={}M", cache_mb));
    cmd.arg("--demuxer-readahead-secs=60");

    // Dynamic audio bitstreaming / passthrough (TrueHD, DTS:X, Atmos, AC3, EAC3)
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

    cmd.spawn().map_err(|e| format!("Failed to spawn MPV: {:#}", e))?;

    Ok(format!("MPV spawned successfully using {}", mpv_path))
}

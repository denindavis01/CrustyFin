//! What this computer's hardware can decode.

use crate::backend::models::HwdecCapabilities;

/// Probes and caches the current host system's hardware decoding support.
pub fn detect() -> &'static HwdecCapabilities {
    static CAPS: std::sync::OnceLock<HwdecCapabilities> = std::sync::OnceLock::new();
    CAPS.get_or_init(probe_system_hwdec_capabilities)
}

#[cfg(target_os = "windows")]
fn probe_system_hwdec_capabilities() -> HwdecCapabilities {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ERROR_NOT_FOUND, IDXGIFactory1,
    };

    const NVIDIA_VENDOR_ID: u32 = 0x10DE;
    const MICROSOFT_VENDOR_ID: u32 = 0x1414;

    let mut has_nvidia_adapter = false;
    let mut has_hardware_adapter = false;

    if let Ok(factory) = unsafe { CreateDXGIFactory1::<IDXGIFactory1>() } {
        let mut index = 0u32;
        loop {
            match unsafe { factory.EnumAdapters1(index) } {
                Ok(adapter) => {
                    if let Ok(desc) = unsafe { adapter.GetDesc1() } {
                        let is_software = (desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32)) != 0
                            || desc.VendorId == MICROSOFT_VENDOR_ID;
                        if !is_software {
                            has_hardware_adapter = true;
                            if desc.VendorId == NVIDIA_VENDOR_ID {
                                has_nvidia_adapter = true;
                            }
                        }
                    }
                    index += 1;
                }
                Err(err) if err.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(_) => break,
            }
        }
    }

    let system_root = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
    let system32 = system_root.join("System32");
    let has_nvcuda = system32.join("nvcuda.dll").is_file();
    let has_vulkan = system32.join("vulkan-1.dll").is_file();

    HwdecCapabilities {
        has_nvdec: has_nvidia_adapter && has_nvcuda,
        has_d3d11va: has_hardware_adapter,
        has_videotoolbox: false,
        has_vaapi: false,
        has_vulkan,
    }
}

#[cfg(target_os = "macos")]
fn probe_system_hwdec_capabilities() -> HwdecCapabilities {
    HwdecCapabilities {
        has_nvdec: false,
        has_d3d11va: false,
        has_videotoolbox: true,
        has_vaapi: false,
        has_vulkan: false,
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn has_non_nvidia_drm_render_node() -> bool {
    let Ok(entries) = std::fs::read_dir("/dev/dri") else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.starts_with("renderD") {
            continue;
        }
        let vendor_path = format!("/sys/class/drm/{}/device/vendor", name_str);
        match std::fs::read_to_string(&vendor_path) {
            Ok(vendor) if vendor.trim().eq_ignore_ascii_case("0x10de") => continue,
            _ => return true,
        }
    }
    false
}

/// The DRM render nodes the built-in player's OpenGL renderer may use, lowest number first. A node
/// on an NVIDIA card, or one whose vendor can't be read, is left out: that renderer is for Intel
/// and AMD graphics (#19). Reads `dev_dri` and `sys_class_drm` as `/dev/dri` and `/sys/class/drm`.
pub fn gl_render_node_candidates(
    dev_dri: &std::path::Path,
    sys_class_drm: &std::path::Path,
) -> Vec<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir(dev_dri) else {
        return Vec::new();
    };
    let mut nodes: Vec<(u32, String)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let number = name.strip_prefix("renderD")?.parse::<u32>().ok()?;
            Some((number, name))
        })
        .collect();
    nodes.sort();
    nodes
        .into_iter()
        .filter(|(_, name)| {
            std::fs::read_to_string(sys_class_drm.join(name).join("device").join("vendor"))
                .is_ok_and(|vendor| !vendor.trim().eq_ignore_ascii_case("0x10de"))
        })
        .map(|(_, name)| dev_dri.join(name))
        .collect()
}

/// The render node the OpenGL renderer uses: the first candidate that opens for reading and
/// writing, with the descriptor that stays open for the session. mpv's VAAPI decoder uses it until
/// the player is gone, and doesn't close it.
#[cfg(target_os = "linux")]
pub fn gl_render_node() -> Option<(std::path::PathBuf, std::os::fd::OwnedFd)> {
    use std::path::Path;
    gl_render_node_candidates(Path::new("/dev/dri"), Path::new("/sys/class/drm"))
        .into_iter()
        .find_map(|path| {
            // Rust opens files with O_CLOEXEC.
            let file = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
                .ok()?;
            Some((path, file.into()))
        })
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn probe_system_hwdec_capabilities() -> HwdecCapabilities {
    use std::path::Path;

    let has_nvidia_dev = Path::new("/dev/nvidiactl").exists() || Path::new("/dev/nvidia0").exists();
    let has_libcuda = [
        "/usr/lib/libcuda.so.1",
        "/usr/lib64/libcuda.so.1",
        "/usr/lib/x86_64-linux-gnu/libcuda.so.1",
        "/usr/lib/aarch64-linux-gnu/libcuda.so.1",
        "/run/opengl-driver/lib/libcuda.so.1",
    ]
    .iter()
    .any(|p| Path::new(p).exists())
        || Path::new("/proc/driver/nvidia/version").exists();
    let has_nvdec = has_nvidia_dev && has_libcuda;

    let has_vaapi = has_non_nvidia_drm_render_node();
    let has_vulkan = [
        "/usr/lib/libvulkan.so.1",
        "/usr/lib64/libvulkan.so.1",
        "/usr/lib/x86_64-linux-gnu/libvulkan.so.1",
        "/usr/lib/aarch64-linux-gnu/libvulkan.so.1",
        "/run/opengl-driver/lib/libvulkan.so.1",
    ]
    .iter()
    .any(|p| Path::new(p).exists());

    HwdecCapabilities {
        has_nvdec,
        has_d3d11va: false,
        has_videotoolbox: false,
        has_vaapi,
        has_vulkan,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gl_render_nodes_are_sorted_by_number_without_nvidia_or_unknown_vendors() {
        let root = std::env::temp_dir().join(format!("crustyfin-dri-{}", std::process::id()));
        let (dev, sys) = (root.join("dev"), root.join("sys"));
        std::fs::create_dir_all(&dev).unwrap();
        for (node, vendor) in [
            ("renderD1000", Some("0x8086\n")),
            ("renderD200", Some("0x1002\n")),
            ("renderD128", Some("0x10DE\n")),
            ("renderD129", None),
            ("card0", Some("0x8086\n")),
            ("renderDx", Some("0x8086\n")),
        ] {
            std::fs::write(dev.join(node), b"").unwrap();
            if let Some(vendor) = vendor {
                let device = sys.join(node).join("device");
                std::fs::create_dir_all(&device).unwrap();
                std::fs::write(device.join("vendor"), vendor).unwrap();
            }
        }
        let found = gl_render_node_candidates(&dev, &sys);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(found, vec![dev.join("renderD200"), dev.join("renderD1000")]);
        assert!(gl_render_node_candidates(&root.join("missing"), &sys).is_empty());
    }
}

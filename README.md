# CrustyFin 🦀

A fast native Jellyfin desktop client built in pure **Rust** with **GPUI** (`0.2.2`), **Tokio**, **Reqwest**, **Rusqlite**, and an external **MPV** playback engine.

## Features

- ⚡ **Pure Rust Native UI**: GPU-accelerated rendering via GPUI (`Outfit` & `JetBrains Mono` typography, embedded Lucide SVG icons, Win32 dark titlebar on Windows, native Metal/AppKit rendering on macOS) with zero webview overhead and smooth `ease_out_quint` hover transitions.
- 🎬 **MPV Playback & Track Intelligence**: Direct stream playback supporting `nvdec`/`d3d11va`/`vulkan` (Windows), `videotoolbox` (macOS), and `auto-safe` hardware decoding, configurable demuxer RAM cache (`512` / `1024` / `2048 MB`), optional audio passthrough (`--audio-spdif`), and language/track ranking for audio and subtitles.
- 🏠 **Hero Spotlight & Custom Home Layout**: Full-bleed hero backdrop blending into Continue Watching, ClearLogo metadata, animated slide progress pill, plus per-user section ordering/visibility toggles and Display Resolution Scaling (`Auto`, `90%`–`130%`).
- 📺 **Movies, TV Shows, YouTube & Playlists**: High-performance catalog grids with search, sort, genre filtering, hover actions, Season/Episode drilldowns, Next Up, and a 16:9 YouTube Archive view.
- 🎵 **Music Library**: 8-tab Music view supporting Albums, Suggestions, Album Artists, Artists, Playlists, Songs, Genres, and Collections.
- 🛠️ **Metadata, Artwork & Multi-Server Failover**: Dual LAN (`HTTP`) + remote (`HTTPS`) server pairing with latency probing and automatic failover, Startup Wizard, Profile Switcher, Quick Search (`Ctrl+K` / `Cmd+K`), context menus, Media Technical Info, `Edit Images` artwork picker, and `Edit Metadata` + Jellyfin `Identify` remote lookup.

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+K` / `Cmd+K` | Quick Search |
| `Ctrl+,` / `Cmd+,` | Open Settings |
| `F5` or `Ctrl+R` / `Cmd+R` | Refresh Active View |
| `Alt+Left` | Navigate Back |
| `F11` | Toggle Fullscreen |
| `Esc` | Close Modal / Context Menu / Details |

## Development Setup

### Prerequisites
- [Rust](https://rustup.rs/) (stable toolchain)
- [MPV](https://mpv.io/) installed:
  - **Windows**: `MPV Player` installed (e.g., `C:\Program Files\MPV Player\mpv.exe`), in `PATH`, or placed next to `CrustyFin.exe`.
  - **macOS**: `brew install mpv` or `mpv.app` in `/Applications` (or placed inside `CrustyFin.app/Contents/MacOS/mpv`). **Xcode** is required at build time so `xcrun -sdk macosx metal` can compile GPUI's Metal shaders.

### Run Tests & Development Build
```bash
cargo test
cargo run
```

### Build Production Binary

#### Windows (x86_64)
```bash
cargo build --release
```
The compiled binary is written to `target/release/crustyfin.exe`.

#### macOS (Apple Silicon / Intel / Universal)
```bash
# Native host architecture
cargo build --release

# Or build a Universal Binary (Apple Silicon + Intel)
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin
lipo -create \
  target/aarch64-apple-darwin/release/crustyfin \
  target/x86_64-apple-darwin/release/crustyfin \
  -output crustyfin
```
The native release binary is written to `target/release/crustyfin`.

> **macOS Gatekeeper Note:** Ad-hoc signed macOS `.app` builds from CI must be opened via **Right-Click → Open** on first launch (or cleared with `xattr -cr /Applications/CrustyFin.app`).

### Automated CI & Releases

[`.github/workflows/release.yml`](.github/workflows/release.yml) automatically runs tests and builds release artifacts on every push to `main` or manual **workflow_dispatch**:
- **Windows (`x86_64`)**: `CrustyFin-windows-x86_64.zip` *(with bundled MPV)* and standalone `CrustyFin.exe`
- **macOS (`arm64` & `x86_64`)**: `CrustyFin-macos-arm64.dmg` / `.app.zip` and `CrustyFin-macos-x64.dmg` / `.app.zip` *(each with bundled `mpv.app`)*

Both **MPV Engine Updates** and **CrustyFin App Updates (GitHub)** can also be managed directly in **Settings → MPV Engine & Hardware**.

Pushing a version tag (e.g. `git tag v0.2.1 && git push origin v0.2.1`) automatically publishes a GitHub Release with all Windows and macOS downloads attached.

## App Data Location

- **Windows**: `%LOCALAPPDATA%\CrustyFin`
- **macOS**: `~/Library/Application Support/CrustyFin`
- **Linux / Unix**: `$XDG_DATA_HOME/CrustyFin` (or `~/.local/share/CrustyFin`)

## License
Private repository. All rights reserved.

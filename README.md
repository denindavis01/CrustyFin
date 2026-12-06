<p align="center">
  <img src="assets/logo.svg" alt="CrustyFin" width="96" />
</p>

# CrustyFin

A lightweight, fast native Jellyfin desktop client built in Rust—designed to give you control over how your media plays without losing progression tracking.

## Philosophy

Most desktop media clients either wrap a heavy browser engine that wastes memory or lock you into an inflexible player with little control over playback. CrustyFin is built around three core principles:

- **Lightweight & Fast**: Pure native desktop performance with GPU-accelerated rendering and zero webview overhead, keeping startup instant and memory usage lean even across massive Jellyfin libraries.
- **Controller-Friendly**: Clean spatial layouts, high-contrast focus targets, and big-screen-friendly ergonomics designed to feel effortless whether you are at a desk or leaning back with a keyboard, remote, or controller.
- **Your Player, Your Progress**: Intended for people who want real control over what plays their media—without giving up Jellyfin library sync and progression tracking. Enjoy a seamless inbuilt player with full watch-state and resume tracking, or launch media in your preferred external player of choice.

## Core Features

- **Inbuilt Player & External Player Choice**
  - **Inbuilt Player**: Stream directly inside CrustyFin with hardware decoding, HDR tone mapping, a subtle pause showcase overlay, buffered cache progress on the seek bar, Picture-in-Picture mode, an interactive Episodes drawer, audio/speed controls, customizable subtitle appearance (size, color, and background), a stream & file technical info inspector, and automatic Jellyfin progress and resume syncing.
  - **External Player Support**: Switch anytime between **MPV**, **VLC**, **MPC-HC**, **PotPlayer**, **IINA**, **QuickTime**, or a **custom player executable**, with managed MPV installation and updates right inside Settings.
- **Smart Playback & Track Intelligence**: Configurable hardware video decoding (`NVDEC`, `D3D11VA`, `Vulkan`, `VideoToolbox`, or `Auto Safe`), tunable demuxer RAM cache sizes (`512` / `1024` / `2048 MB`), optional audio passthrough, and automatic language/track ranking for audio and subtitles.
- **Theming Engine & Ambient Personalization**: Supports **System**, **Light**, and **Dark** appearance modes, six curated presets (**CrustyFin**, **Fjord**, **Ocean**, **Grove**, **Ember**, **Obsidian**), custom hex theme cloning and editing, tunable contrast and glass opacity sliders, selectable interface fonts (**Outfit**, **System Sans**, **JetBrains Mono**), and optional adaptive ambient page gradients sampled from each title's backdrop or album cover.
- **Customizable Home & Hero Spotlight**: Full-bleed hero spotlight blending into Continue Watching and Next Up, customizable Home section ordering and visibility per profile, and flexible display scaling (`Auto`, `90%`–`130%`).
- **Movies, TV Shows, YouTube & Playlists**: Responsive catalog grids with instant search, sorting, genre filtering, hover actions, Season/Episode drilldowns, and a dedicated 16:9 YouTube Archive view.
- **Dedicated Music Library**: Multi-tab Music browser supporting Albums, Suggestions, Album Artists, Artists, Playlists, Songs, Genres, and Collections.
- **Multi-Server Failover & Profile Switching**: Dual LAN (`HTTP`) and remote (`HTTPS`) server pairing with latency probing and automatic failover, Startup Wizard, quick Profile Switcher, and global Quick Search (`Ctrl+K` / `Cmd+K`).
- **Metadata & Artwork Management**: Edit media metadata, run Jellyfin remote **Identify** lookups, and manage artwork directly inside the app.
- **Built-in Engine & App Updates**: Check for, install, or update both the managed MPV playback engine and CrustyFin releases straight from **Settings → MPV Engine & Hardware**.

## Upcoming Features

- **Deeper Controller & External Tracking Support**: Full end-to-end gamepad navigation across every view and expanded progression tracking workflows across external player sessions.

## Keyboard Shortcuts

### App Navigation

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+K` / `Cmd+K` | Quick Search |
| `Ctrl+,` / `Cmd+,` | Open Settings |
| `F5` or `Ctrl+R` / `Cmd+R` | Refresh Active View |
| `Alt+Left` | Navigate Back |
| `F11` | Toggle Fullscreen |
| `Esc` | Close Modal / Context Menu / Details |

### Inbuilt Player

| Shortcut | Action |
| :--- | :--- |
| `Space` / `K` | Play / Pause |
| `Left` / `Right` | Seek ±10s (`Shift` for ±30s) |
| `Up` / `Down` | Volume Up / Down |
| `M` | Mute / Unmute |
| `E` | Toggle Episodes Drawer |
| `C` | Toggle Subtitles Menu |
| `I` | Toggle Stream & File Technical Info |
| `P` | Enter Picture-in-Picture |
| `F` / `F11` | Toggle Fullscreen |
| `Esc` | Close Menu / Exit Fullscreen / Close Player |

## Development Setup

### Prerequisites

- [Rust](https://rustup.rs/) (stable toolchain)
- **macOS builds**: **Xcode** installed (required for native macOS builds)
- **Linux builds**: `pkg-config`, `libssl-dev`, `libasound2-dev`, `libclang-dev`, `libfontconfig-dev`, `libfreetype-dev`, `libvulkan-dev`, `libwayland-dev`, `libx11-dev`, `libx11-xcb-dev`, `libxcb1-dev`, `libxcb-render0-dev`, `libxcb-shape0-dev`, `libxcb-xfixes0-dev`, `libxkbcommon-dev`, `libxkbcommon-x11-dev`
- **Playback Engine**:
  - **Windows / macOS**: Inbuilt `libmpv` and external MPV CLI can be installed and updated directly from **Settings → MPV Engine & Hardware**, or via a system [MPV](https://mpv.io/) install (`C:\Program Files\MPV Player\mpv.exe` on Windows, `brew install mpv` / `/Applications/mpv.app` on macOS).
  - **Linux**: Install system `mpv` / `libmpv2` (e.g., `sudo apt install mpv libmpv2`).

### Run Tests & Development Build

```bash
cargo test
cargo run
```

### Build Production Binary

#### Windows (`x86_64`)

```bash
cargo build --release
```

The compiled binary is written to `target/release/crustyfin.exe`.

#### Linux (`x86_64`)

```bash
cargo build --release
```

The compiled binary is written to `target/release/crustyfin`.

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

[`.github/workflows/release.yml`](.github/workflows/release.yml) runs tests and builds release artifacts on pushes to `main` or manual **workflow_dispatch**:
- **Windows (`x86_64`)**: `CrustyFin-windows-x86_64.zip` *(with bundled MPV)* and standalone `CrustyFin.exe`
- **macOS (`arm64` & `x86_64`)**: `CrustyFin-macos-arm64.dmg` / `.app.zip` and `CrustyFin-macos-x64.dmg` / `.app.zip` *(each with bundled `mpv.app`)*
- **Linux (`x86_64`)**: `CrustyFin-linux-x86_64.tar.gz` *(uses system `mpv` / `libmpv2`)*

Pushing a version tag (e.g. `git tag v1.0.0 && git push origin v1.0.0`) automatically publishes a GitHub Release with all Windows, macOS, and Linux downloads attached.

## App Data Location

- **Windows**: `%LOCALAPPDATA%\CrustyFin`
- **macOS**: `~/Library/Application Support/CrustyFin`
- **Linux / Unix**: `$XDG_DATA_HOME/CrustyFin` (or `~/.local/share/CrustyFin`)

## Contributing & Bug Reports

CrustyFin is under active development, with ongoing work focused on playback reliability, customizability, and controller ergonomics.

Contributions, bug reports, UX feedback, and feature ideas are welcome:
- **Found a bug or rough edge?** Open an issue on GitHub with your OS, player mode (`Inbuilt` or external), and steps to reproduce.
- **Want to contribute?** Fork the repository, create a branch from `main`, verify with `cargo test`, and submit a pull request.

## License

Licensed under the [MIT License](LICENSE).

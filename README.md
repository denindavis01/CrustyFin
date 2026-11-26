# CrustyFin 🦀

A high-performance native Jellyfin desktop client built in pure **Rust** with **GPUI** (`0.2.2`), **Reqwest**, **Rusqlite**, and an embedded **MPV** playback engine.

> **Note:** The original Tauri v2 + React/TypeScript version is deprecated and preserved for reference on the `tauri-legacy` branch.

## Features

- ⚡ **Pure Rust Native UI**: Hardware-accelerated GPU rendering via GPUI (`Outfit` & `JetBrains Mono` typography, embedded Lucide SVG icons, Win32 dark titlebar) with zero webview overhead.
- 🎬 **MPV Player Integration**: Direct playback supporting 4K, HDR, Dolby Vision, intelligent native/track audio ranking, and SSA/ASS/PGS subtitle selection.
- 🏠 **Cinematic Spotlight**: Dynamic hero carousel with ClearLogo art, interactive scrims, Continue Watching, Next Up, and Recently Added feeds.
- 📺 **Movies, TV Shows, YouTube & Playlists**: Paged high-performance catalog grids with search, sort, genre filters, hover actions, Season/Episode drilldowns, and 16:9 YouTube Archive view.
- 🎵 **Full Music Experience**: 8-tab Music library supporting Albums, Suggestions, Album Artists, Artists, Playlists, Songs (1-click playback), Genres, and Collections.
- 👥 **Multi-Profile & Multi-Server**: Startup setup wizard, profile switcher, quick search (`Ctrl+K`), right-click context menu, media technical info modal, artwork scraper (`Edit Images`), and live Jellyfin server dashboard.

## Tech Stack

- **UI Framework**: [GPUI](https://www.gpui.rs/) (`gpui 0.2.2`)
- **Backend / Engine**: Rust, Tokio, Reqwest, Rusqlite, MPV runner

## Development Setup

### Prerequisites
- [Rust](https://rustup.rs/) (stable toolchain)
- [MPV](https://mpv.io/) installed and accessible in system PATH (or application folder)

### Run Tests
```bash
cargo test
```

### Run in Development
```bash
cargo run
```

### Build Production Binary
```bash
cargo build --release
```
The compiled executable will be located at `target/release/crustyfin.exe`.

## License
Private repository. All rights reserved.

# CrustyFin 🦀

A high-performance native Jellyfin desktop client built with **Tauri v2**, **Rust**, **React 19**, **TypeScript**, and **Tailwind CSS**, featuring an embedded **MPV** playback engine.

## Features

- ⚡ **Ultra-Fast & Lightweight**: Native Rust backend with zero bloat and minimal memory overhead.
- 🎬 **MPV Player Integration**: Hardware-accelerated direct playback supporting 4K, HDR, Dolby Vision, custom audio tracks, and SSA/ASS subtitles.
- 🏠 **Cinematic Spotlight**: Expansive dynamic hero carousel showcasing high-res backdrops and artwork.
- 📺 **TV & Movies Exploration**: Dedicated catalog views with "Continue Watching", "Next Up", and "Recently Added" feeds.
- 🎵 **Full Music Experience**: Comprehensive music library supporting 8 views:
  - Albums
  - Suggestions
  - Album Artists
  - Artists
  - Playlists
  - Songs (with 1-click playback)
  - Genres
  - Collections
- 👥 **Multi-Profile & Multi-Server**: Fast profile switcher and server connection dashboard with live ping and status indicators.
- 🖼️ **Image Editor & Scraper**: Built-in poster, backdrop, and logo selector fetching artwork directly from Jellyfin/TheMovieDb metadata.

## Tech Stack

- **Desktop Framework**: [Tauri v2](https://v2.tauri.app/)
- **Backend / Engine**: Rust, Reqwest, Rusqlite, MPV runner
- **Frontend**: React 19, TypeScript, Vite, Tailwind CSS, Lucide React

## Development Setup

### Prerequisites
- [Node.js](https://nodejs.org/) (v18+)
- [Rust](https://rustup.rs/) (stable toolchain)
- [MPV](https://mpv.io/) installed and accessible in system PATH (or local folder)

### Install Dependencies
```bash
npm install
```

### Run in Development
```bash
npm run dev
```
Or with Tauri:
```bash
npx @tauri-apps/cli dev
```

### Build Production Binary
```bash
npx @tauri-apps/cli build --no-bundle
```
The compiled executable will be located at `src-tauri/target/release/crustyfin.exe`.

## License
Private repository. All rights reserved.

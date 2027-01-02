<p align="center">
  <img src="assets/logo.svg" alt="CrustyFin" width="96" />
</p>

# CrustyFin

A lightweight, fast native Jellyfin client for Windows, macOS, Linux, Android and Android TV, built in Rust—designed to give you control over how your media plays without losing progression tracking.

![CrustyFin Home Spotlight (Grove Dark)](docs/screenshots/home-spotlight.png)

## Download

From the [latest release](https://github.com/denindavis01/CrustyFin/releases/latest):

| System | File |
| :--- | :--- |
| **Windows** (x86_64) | `CrustyFin-windows-x86_64-setup.exe` installs it for you, or `CrustyFin-windows-x86_64.zip` runs from any folder. Both include the player. Or `CrustyFin.exe` alone; then install the player from **Settings → MPV Engine & Hardware** |
| **macOS** 12 and later | `CrustyFin-macos-arm64.dmg` for Apple Silicon, `CrustyFin-macos-x64.dmg` for Intel |
| **Linux** (x86_64) | `CrustyFin-x86_64.AppImage` or `CrustyFin-linux-x86_64.tar.gz`. Both need [your system's mpv](#prerequisites) and glibc 2.35 or later |
| **Android and Android TV** 7.1 and later | `CrustyFin-<version>-android-arm64-v8a.apk` for most devices. See [which one to pick](#android-and-android-tv) |

Or with a package manager. All of them include the player:

- **Windows**, with [winget](https://learn.microsoft.com/windows/package-manager/winget/), which comes with Windows. A new version can take a few days to get there:

  ```
  winget install denindavis01.CrustyFin
  ```

- **Windows**, with [Scoop](https://scoop.sh):

  ```
  scoop bucket add crustyfin https://github.com/denindavis01/scoop-crustyfin
  scoop install crustyfin
  ```

- **macOS**, with [Homebrew](https://brew.sh):

  ```
  brew install --cask denindavis01/crustyfin/crustyfin
  ```

**On a Mac**, the first launch is blocked, because the app isn't notarized by Apple. On macOS 15 and later, try to open it once, then choose **Open Anyway** in **System Settings → Privacy & Security**. On macOS 12–14, use **Right-Click → Open**. Or run `xattr -cr /Applications/CrustyFin.app` first.

## Philosophy

Most desktop media clients either wrap a heavy browser engine that wastes memory or lock you into an inflexible player with little control over playback. CrustyFin is built around three core principles:

- **Lightweight & Fast**: Pure native desktop performance with GPU-accelerated rendering and zero webview overhead, keeping startup instant and memory usage lean even across massive Jellyfin libraries.
- **Controller-Friendly**: Clean spatial layouts, high-contrast focus targets, and big-screen-friendly ergonomics designed to feel effortless whether you are at a desk or leaning back with a keyboard, remote, or controller.
- **Your Player, Your Progress**: Intended for people who want real control over what plays their media—without giving up Jellyfin library sync and progression tracking. Enjoy a seamless inbuilt player with full watch-state and resume tracking, or launch media in your preferred external player of choice.

## Core Features

- **Inbuilt Player & External Player Choice**
  - **Inbuilt Player**: Stream directly inside CrustyFin with hardware decoding (up to 4K `D3D11` on Windows; up to 1080p with OpenGL on Intel and AMD graphics on Linux, and with software `libmpv` on macOS), HDR tone mapping on Windows and Linux, a subtle pause showcase overlay, buffered cache progress and **seek-bar trickplay previews** (Jellyfin 10.9+), **Skip Intro / Credits / Recap** (manual or automatic with per-show rules and Undo, and by the episode's chapters when the server has no marks), **Up Next** auto-play countdown, an interactive Episodes drawer, external subtitle loading (`.srt`, `.ass`, `.ssa`, `.vtt`, `.sup`), customizable subtitle appearance, with a font of your choice for ASS subtitles too (positioned cleanly above the seek bar while controls show), a stream & file technical info inspector, display/system wake locks, and automatic Jellyfin progress and resume syncing.
  - **External Player Support**: Switch anytime between **MPV**, **VLC**, **MPC-HC**, **MPC-BE**, **PotPlayer**, **IINA**, **Celluloid**, **SMPlayer**, **QuickTime**, or a **custom player executable or script**. CrustyFin starts each where you left off and syncs live playback progress and completion, wherever the player allows it (`MPV` IPC, `VLC` HTTP, `MPC-HC`/`MPC-BE` web UI, `PotPlayer` `WM_USER`, and Linux `MPRIS2`). MPV can be installed and kept up to date right inside Settings. See [External Players](#external-players).
- **Live TV**: Dedicated **Live TV** channel grid with channel numbers, logos, `LIVE` badges, current programme metadata and progress bars, automatic guide refresh, and direct/HLS channel tuning with proper Jellyfin tuner release on stop.
- **Picture-in-Picture Mode**: Pop video out from the inbuilt player (`P` or the player HUD button) into a floating mini window while browsing the rest of your library or working across other apps. Drag it from anywhere but its buttons and scrub bar. It opens where you last left it, at the size you left it. On Windows and macOS it keeps the video's shape as you resize it, and its pin button (or **Settings → Audio & Subtitles**) chooses whether it stays on top; on top on macOS, it follows you across Spaces and sits alongside fullscreen windows. Drags and edge-resizes on Linux/GNOME, includes hover playback controls (play/pause, ±10s skip, mute, scrub bar with cache progress, elapsed/total duration), continuous Jellyfin resume tracking, and one-click return via **Expand** or **Resume Full Player** in the top navigation bar.
- **Smart Playback & Track Intelligence**: Configurable hardware video decoding (`NVDEC`, `D3D11VA`, `VAAPI`, `Vulkan`, `VideoToolbox`, `Auto Safe`, or decoding on the CPU), tunable demuxer RAM cache sizes (`512` / `1024` / `2048 MB`), optional audio passthrough, and automatic language/track ranking for audio and subtitles.
- **Lower Quality When You Need It**: for a slow connection or computer, pick **40**, **20**, **10**, **5** or **3 Mbit/s** in the inbuilt player's **Audio & Playback** menu, or as the default in **Settings → Audio & Subtitles → Video quality**, and your Jellyfin server converts the video while you watch. **Original** stays the default: unless you choose otherwise, the file plays as it is. See [Video Quality](#video-quality).
- **Unified Library, Multi-Server Failover & Quick Connect**: Link one saved profile per Jellyfin server into a **Unified Library** that combines tabs (same name, or every movie library in one tab and every show library in another) and merges matching titles across servers with selectable **Video Versions** or only the **best quality** copy, per-profile **Watched / Favorite** sync switches, dual LAN (`HTTP`) and remote (`HTTPS`) endpoint probing with automatic failover, passwordless **Quick Connect** sign-in, a **Profiles & Servers** management view, and global Quick Search (`Ctrl+K` / `Cmd+K`).
- **Theming Engine & Ambient Personalization**: Supports **System**, **Light**, and **Dark** appearance modes, six curated presets (**CrustyFin**, **Fjord**, **Ocean**, **Grove**, **Ember**, **Obsidian**), custom hex theme cloning and editing, tunable contrast and glass opacity sliders, selectable interface fonts (**Outfit**, **System Sans**, **JetBrains Mono**), **Font Size Scaling** (`100%`–`140%`), and optional adaptive ambient page gradients sampled from each title's backdrop or album cover.
- **Customizable Home & Responsive Catalogs**: Full-bleed hero spotlight blending into Continue Watching and Next Up (with **Remove** + Undo directly on cards), independent **Home hero** and **Details backdrop** height sliders, a **Home card size** slider (`50%`–`130%`), optional **Info on hover** for Home's cards (synopsis, and the languages: original, dub, subtitles or multi-language), customizable Home section ordering and visibility per profile, an optional row with a card for each library, Recently Added rows for each movie, show or video library and without watched titles if you like, background poster prefetching, virtualized card grids for smooth scrolling on massive libraries, and flexible display scaling (`Auto`, `90%`–`130%`).
- **Movies, TV Shows, YouTube & Playlists**: Responsive catalog grids with instant search, sorting dropdowns, genre filtering, hover actions, Season/Episode drilldowns, and a dedicated 16:9 YouTube Archive view.
- **English, French, Brazilian Portuguese & Ukrainian**: Menus, buttons and messages in English, Français, Português (Brasil) or Українська (**Settings → Home & Interface**), switched without a restart. On Linux, the first start follows the system's language.
- **Credits & Filmographies**: Details pages name the director, writers and cinematographer, with a **Cast** row of actors below. Click any of them for their page: photo, birth date, biography, and every movie and show they are in or worked on, across every server of the Unified Library.
- **Downloads for Offline**: keep movies, episodes or whole seasons on your computer, phone or tablet, as the original files with their subtitles, and play them without your server. What you watch meanwhile is sent when the server is back, and never replaces a newer place from another device. The **Downloads** page shows what is there and what is on its way. Your server decides who may download.
- **Android & Android TV**: One app for phones, tablets and TVs (Android 7.1 and later) with your libraries, profiles and the Unified Library. It plays most films without the server converting them, Dolby and DTS sound included. See [Android and Android TV](#android-and-android-tv).
- **Your Phone as a Remote**: **Play on** in the Android app starts a movie or episode in CrustyFin on a computer or TV, controls it from there, and moves what is playing from one device to another, or back to the phone. It goes through your Jellyfin server, with the same account on both, so they don't have to share a Wi-Fi. CrustyFin has to be open there. **Settings → Audio & Subtitles → Remote control** turns it off (on a TV, **Settings → Playback**).
- **Dedicated Music Library**: Multi-tab Music browser supporting Albums, Suggestions, Album Artists, Artists, Playlists, Songs, Genres, and Collections with a persistent cross-app mini-player.
- **Native Window Polish**: App-drawn title bar and resize borders on GNOME (Wayland), an option to **open videos in full screen**, optional **Title bar while watching** setting on Windows and Linux that hides it with the player's controls, and full `Cmd+Q` / app menu quit handling on macOS.
- **Metadata & Artwork Management**: Edit media metadata, run Jellyfin remote **Identify** lookups, and browse/apply high-resolution remote artwork directly inside the app.
- **Built-in Engine & App Updates**: Check for, install, or update both the managed MPV playback engine and CrustyFin releases (including AppImage updates when running from an AppImage) straight from **Settings → MPV Engine & Hardware**. The Android app [updates itself](#android-and-android-tv) too.

## Screenshots

### Ambient Details, Inbuilt Playback & Music Mini-Player

<table>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/title-details.png" alt="Title Details with Ambient Backdrop Inheritance" width="100%" />
      <br />
      <sub><strong>Ambient Details Page</strong> — backdrop-derived gradient, clearlogo, version &amp; track preferences</sub>
    </td>
    <td width="50%">
      <img src="docs/screenshots/inbuilt-player.png" alt="Inbuilt libmpv Player with Seek Cache and Picture-in-Picture Controls" width="100%" />
      <br />
      <sub><strong>Inbuilt Player</strong> — hardware decoding, cache seek preview, subtitles, audio/speed &amp; Picture-in-Picture HUD</sub>
    </td>
  </tr>
  <tr>
    <td colspan="2" align="center">
      <img src="docs/screenshots/music-player.png" alt="Music Album View and Persistent Cross-App Mini-Player" width="100%" />
      <br />
      <sub><strong>Music Album &amp; Persistent Mini-Player</strong> — album-derived ambient background, full tracklist &amp; docked playback controls</sub>
    </td>
  </tr>
</table>

### Theming Engine (`Settings → Home & Interface`)

Customize appearance mode (**System**, **Light**, **Dark**), switch between six built-in palettes, clone or create custom hex color themes live, and fine-tune contrast, glass opacity, backdrop color inheritance, and interface typography.

<table>
  <tr>
    <td colspan="2" align="center">
      <img src="docs/screenshots/theming-presets.png" alt="Settings Color Scheme and Built-in Theme Presets" width="100%" />
      <br />
      <sub><strong>Color Schemes &amp; Built-in Presets</strong> — System, Light &amp; Dark modes paired with CrustyFin, Fjord, Ocean, Grove, Ember &amp; Obsidian</sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/theming-custom-editor.png" alt="Custom Hex Theme Creator in Settings" width="100%" />
      <br />
      <sub><strong>Custom Theme Creator</strong> — customize accent colors, surface tints &amp; hex values with live preview</sub>
    </td>
    <td width="50%">
      <img src="docs/screenshots/theming-controls.png" alt="Contrast, Glass Opacity, Ambient Backdrop Toggle &amp; Interface Fonts" width="100%" />
      <br />
      <sub><strong>Fine-Grained Controls</strong> — Contrast, Glass opacity, Backdrop inheritance toggle &amp; Outfit / System Sans / JetBrains Mono fonts</sub>
    </td>
  </tr>
</table>

### Theme Showcase

<table>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/home-spotlight.png" alt="Grove Dark Theme on Home Spotlight" width="100%" />
      <br />
      <sub><strong>Grove (Dark)</strong> — Home Spotlight &amp; Continue Watching</sub>
    </td>
    <td width="50%">
      <img src="docs/screenshots/theme-ember.png" alt="Ember Dark Theme on TV Shows" width="100%" />
      <br />
      <sub><strong>Ember (Dark)</strong> — Shows catalog &amp; Next Up</sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/theme-obsidian.png" alt="Obsidian Dark Theme on Music Library" width="100%" />
      <br />
      <sub><strong>Obsidian (Dark)</strong> — Dedicated Music Albums library</sub>
    </td>
    <td width="50%">
      <img src="docs/screenshots/theme-fjord-light.png" alt="Fjord Light Theme on Movies Catalog" width="100%" />
      <br />
      <sub><strong>Fjord (Light)</strong> — Crisp Light mode across Movies catalog</sub>
    </td>
  </tr>
</table>

## Upcoming Features

- **Deeper Controller & External Tracking Support**: Full end-to-end gamepad navigation across every view and expanded progression tracking workflows across external player sessions.

## Keyboard Shortcuts

### App Navigation

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+K` / `Cmd+K` | Quick Search |
| `Ctrl+,` / `Cmd+,` | Open Settings |
| `F5` or `Ctrl+R` / `Cmd+R` | Refresh Active View |
| `Alt+Left` / `Backspace` / Mouse Back, or `Cmd+[` / `Option+Left` *(macOS)* | Navigate Back |
| `Alt+Right` / Mouse Forward, or `Cmd+]` / `Option+Right` *(macOS)* | Navigate Forward |
| `F11`, or `Ctrl+Cmd+F` *(macOS)* | Toggle Fullscreen |
| `Esc` | Close Dialog (Settings, Search, …) / Menu / Details |
| `Cmd+Q` | Quit CrustyFin *(macOS)* |

### Inbuilt Player

| Shortcut | Action |
| :--- | :--- |
| `Space` / `K` | Play / Pause |
| `J` / `L` or `Left` / `Right` | Back / Forward 10s (`Shift` for 30s) |
| `Up` / `Down` | Volume Up / Down |
| Scroll over the video (mouse wheel or two fingers) | Volume Up / Down |
| `M` | Mute / Unmute |
| `V` | Subtitles On / Off |
| `0`–`9` | Jump to 0%–90% of the Video |
| `,` / `.` | Step One Frame Back / Forward (Pauses) |
| `<` / `>` (`Shift+,` / `Shift+.`) | Slower / Faster (0.75×–2×) |
| `E` | Toggle Episodes Drawer |
| `C` | Toggle Subtitles Menu |
| `I` | Toggle Stream & File Technical Info |
| `S` | Skip Active Intro / Credits / Recap |
| `N` | Play Next Episode |
| `P` | Enter Picture-in-Picture |
| `F` / `F11` | Toggle Fullscreen |
| `Esc` | Close Menu / Exit Fullscreen / Close Player |

The playback keys work without bringing up the player's controls; moving the pointer brings them back.

In picture-in-picture, the playback keys (`Space`/`K`, `J`/`L`, the arrows, `M`, `V`, `0`–`9`, `,` `.` `<` `>`) work the same, scrolling over it changes the volume, and `F` or `Esc` returns to the full player.

### Media Keys and System Media Controls

CrustyFin shows what is playing in the player, picture-in-picture or the music player, with its title, artwork and position, in the system's media controls:

- **Windows**: the media panel in the volume flyout and on the lock screen.
- **macOS**: Now Playing in Control Center and on the lock screen, AirPods and other headphones.
- **Linux**: GNOME's and KDE Plasma's media controls, through MPRIS. `playerctl` works too.

The play/pause, next and previous keys on keyboards and headsets control it, as do remotes such as KDE Connect on a phone. Next plays the next episode or track; Previous goes back to the start (for music, to the track before when near the start already); Stop closes the player or picture-in-picture, or stops the music. Dragging the position seeks. On Linux, the volume can be set from the media controls too, and clicking CrustyFin there brings its window to the front.

## Video Quality

CrustyFin plays the original file. If your connection or computer can't keep up, you can have the Jellyfin server convert videos to a lower bitrate while you watch:

- **For one video**: **Audio & Playback → Quality** in the inbuilt player; on Android, the **Quality** tab in the player's menu. It holds until you close the player, for the next episodes too, and goes on from where you are.
- **Always**: **Settings → Audio & Subtitles → Video quality**; on Android, **Settings → Playback**. Each profile has its own, on that device only. Videos already within the limit still play as they are.

Good to know:

- Converting is work for the server. If it can't convert a video, takes too long, or stops halfway, the original goes on from the same place and CrustyFin says so.
- Your account needs permission: **Allow video playback that requires transcoding**, in the user's settings on the Jellyfin dashboard. Without it, the lower qualities are greyed out and the original always plays.
- HDR becomes SDR. Colours look right only if **tone mapping** is turned on in the server's playback settings.
- While a lower quality plays on the desktop, changing the sound track, or subtitles that are pictures (PGS, DVD), takes a few seconds, because the server has to make a new stream.
- [External players](#external-players) always get the original.

## External Players

**Settings → MPV Engine & Hardware → System / External Player** plays videos in a player of your own, in its own window. CrustyFin tells it where you left off and follows how far you watch, so Jellyfin keeps your place:

| Player | Starts where you left off with | Follows progress through |
|---|---|---|
| MPV | `--start` | mpv's IPC |
| VLC | `--start-time` | VLC's web interface, which CrustyFin turns on for that playback with a password of its own |
| MPC-HC, MPC-BE (Windows) | `/start` | the player's Web Interface: turn it on in **View → Options → Web Interface** (CrustyFin says so when it is off) |
| PotPlayer (Windows) | `/seek` | messages to PotPlayer's window |
| IINA (macOS) | `--mpv-start` | mpv's IPC, through `iina-cli` |
| Celluloid (Linux) | `--mpv-start` | mpv's IPC, or MPRIS |
| SMPlayer | `-start` (SMPlayer 19.5 or later) | MPRIS, on Linux only |
| QuickTime (macOS) | — | — |

### Custom executable

Choose **Custom Executable** and give the path to a program file. A program CrustyFin recognises by its file name, such as `vlc.exe`, `mpc-be64.exe` or `mpv`, is started as that player. Any other program, such as a script, depends on **Takes mpv options**:

- **On**: for mpv under another name, players built on mpv that accept its options, and scripts that pass mpv's options on. It gets the same options as MPV, including `--start` and `--input-ipc-server`, so it starts where you left off and its progress syncs.
- **Off** (the default): it gets the stream's address as its only argument. It starts at the beginning and CrustyFin can't tell how far you watched, so your place in Jellyfin stays where it was. On Linux, CrustyFin still follows the program it started if it shows up in the system's media controls (MPRIS) itself, so a script has to `exec` the player.

Either way, the program gets two environment variables:

- `CRUSTYFIN_START_SECONDS`: where to start, in whole seconds (`0` for the beginning).
- `CRUSTYFIN_IPC_SERVER`: an mpv IPC path that CrustyFin watches, a named pipe on Windows and a socket in the temporary folder elsewhere. Hand it to mpv as `--input-ipc-server` and CrustyFin follows the playback.

A script around mpv, with **Takes mpv options** on:

```sh
#!/bin/sh
exec mpv --profile=my-profile "$@"
```

The same with it off, using the environment instead:

```sh
#!/bin/sh
exec mpv --input-ipc-server="$CRUSTYFIN_IPC_SERVER" --start="$CRUSTYFIN_START_SECONDS" "$1"
```

On Windows, a `.bat` file with **Takes mpv options** on:

```bat
@echo off
"C:\Program Files\mpv\mpv.exe" --profile=my-profile %*
```

- The script has to wait for the player and end when it closes (`exec`, and no `&` at the end): CrustyFin takes the playback as stopped when the program it started exits.
- On Windows, a script has to be a `.bat` or `.cmd` file: a `.ps1` or `.py` file can't be started directly.
- On Linux and macOS, a script needs a `#!` line and permission to run (`chmod +x`). On macOS, choose the program inside an app (`Something.app/Contents/MacOS/…`), not the `.app` itself.
- A `.bat` or `.cmd` file can't hand quote marks on to mpv intact, so CrustyFin sends it none: the sign-in goes in the stream's address instead of a header, and quote marks in titles become apostrophes. A console window shows while it runs.
- The stream's address carries your sign-in whenever it isn't sent as a header: with **Takes mpv options** off, and from a `.bat` or `.cmd` file. Keep a script's arguments out of logs.
- An mpv run as a Flatpak (`flatpak run io.mpv.Mpv`) has a temporary folder of its own, where CrustyFin can't reach the IPC socket, so its progress isn't followed.

## Android and Android TV

One app for phones, tablets, TVs and TV boxes, for Android 7.1 and later. Download it from the [latest release](https://github.com/denindavis01/CrustyFin/releases/latest):

| File | For |
| :--- | :--- |
| `CrustyFin-<version>-android-arm64-v8a.apk` | Most phones and newer TVs |
| `CrustyFin-<version>-android-armeabi-v7a.apk` | Many TV boxes and sticks |
| `CrustyFin-<version>-android-universal.apk` | Everything, if unsure (the largest) |

- **Installing**: Android asks once whether your browser or file manager may install apps.
- **Updating**: once a day the app asks GitHub for a new version. When there is one, it shows what's new and offers **Update**; Android then asks before installing it, and the first time also whether CrustyFin may install apps. **Settings → Look for new versions** turns the daily check off, and **Check for updates** looks right away. [Obtainium](https://github.com/ImranR98/Obtainium) works too.
- **Watching on a phone**: swipe sideways to seek, up and down on the left for the brightness and on the right for the volume, and double-tap a side to jump 10 seconds. The lock button shuts all of that off. Leaving for the home screen keeps the video in a small window (Android 8 and later).
- **With a TV's remote**: **Play** or **Play/Pause** starts the movie, show, episode or collection that has the focus. While another app plays music, the button is for the music.
- **As a remote**: open a movie or episode and choose **Play on** to start it on a computer or TV where CrustyFin is open. The phone then has its controls. Tap the device's name at the top to move the video to another device, or back to the phone.
- **Not in it yet**: music, Live TV, external players, and editing metadata.
- **TVs**: it was built and tested for TVs on emulators only, so [reports](https://github.com/denindavis01/CrustyFin/issues) from real ones are welcome.
- **Servers with their own certificate authority** work once that certificate is installed on the device. Google TV has no way to install one, so use HTTP on your own network there, or a public certificate.

## Development Setup

### Prerequisites

- [Rust](https://rustup.rs/) (stable toolchain)
- **macOS builds**: **Xcode** installed (required for native macOS builds)
- **Linux builds**: `pkg-config`, `libssl-dev`, `libasound2-dev`, `libclang-dev`, `libfontconfig-dev`, `libfreetype-dev`, `libvulkan-dev`, `libwayland-dev`, `libx11-dev`, `libx11-xcb-dev`, `libxcb1-dev`, `libxcb-render0-dev`, `libxcb-shape0-dev`, `libxcb-xfixes0-dev`, `libxkbcommon-dev`, `libxkbcommon-x11-dev`
- **Playback Engine**:
  - **Windows / macOS**: Inbuilt `libmpv` and external MPV CLI can be installed and updated directly from **Settings → MPV Engine & Hardware**, or via a system [MPV](https://mpv.io/) install (`C:\Program Files\MPV Player\mpv.exe` on Windows, `brew install mpv`, MacPorts' `sudo port install mpv` or `/Applications/mpv.app` on macOS). mpv's own macOS builds need macOS 15 or later, so on macOS 12–14 Settings can't install the external MPV; install it with MacPorts instead.
  - **The Windows zip** includes `libmpv` (mpv's official LGPL build), so music and the inbuilt player work straight away. The standalone `CrustyFin.exe` doesn't; install the engine from Settings.
  - **macOS releases** include `libmpv` (mpv 0.36, from [media-kit/libmpv-darwin-build](https://github.com/media-kit/libmpv-darwin-build), LGPL), so music and the inbuilt player work without Homebrew. When Homebrew's `mpv` is installed, CrustyFin uses its newer `libmpv` instead. The external MPV player bundled with them needs macOS 15 or later; on macOS 12–14, CrustyFin uses an mpv you install yourself instead, for example with MacPorts (`sudo port install mpv`).
  - **Linux**: Requires `glibc 2.35+` (Ubuntu 22.04+, Debian 12+, Fedora 36+, Arch/CachyOS) and system `mpv` / `libmpv2` (e.g., `sudo apt install mpv libmpv2` on Debian/Ubuntu, `sudo dnf install mpv mpv-libs` on Fedora, `sudo pacman -S mpv` on Arch/CachyOS). Ubuntu 22.04 has no `libmpv2`, so the inbuilt player doesn't work there, and the `.tar.gz` also needs `sudo apt install libxkbcommon-x11-0`.
    - Download either `CrustyFin-x86_64.AppImage` (`chmod +x CrustyFin-x86_64.AppImage && ./CrustyFin-x86_64.AppImage`) or `CrustyFin-linux-x86_64.tar.gz`, which includes `./install.sh` (`./install.sh --uninstall` to remove) to register the binary, icon, and `.desktop` entry for app menus and docks.
    - AppImages newer than 1.0.2 can be updated with [AppImageUpdate](https://github.com/AppImageCommunity/AppImageUpdate), Gear Lever, AppImageLauncher and similar tools. They use the release's `CrustyFin-x86_64.AppImage.zsync`; you don't need to download that file yourself.
    - **The inbuilt player draws on the graphics card** with OpenGL on graphics other than NVIDIA's, such as Intel and AMD, so HDR is tone-mapped and it uses less of the processor. NVIDIA cards, mpv older than 0.36 and drivers that draw OpenGL on the processor use the software renderer, as does **Settings → MPV Engine & Hardware → Video renderer → Software**, or `CRUSTYFIN_GPU_RENDERER=0` for one run. With mpv 0.40 and 0.41, whose OpenGL renderer leaks memory with every frame, CrustyFin works around the leak.
    - **WSLg note**: Under WSL2/WSLg, unset `WAYLAND_DISPLAY` (`env -u WAYLAND_DISPLAY ./crustyfin`) so GPUI uses XWayland instead of WSLg Weston's `xdg_wm_base` v1.

### Run Tests & Development Build

```bash
cargo test --workspace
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

#### Android and Android TV

One app for phones and TVs. It lives in [`android/`](android) and shares its core (`crates/crustyfin-core`) with the desktop app.

It needs JDK 21, the Android SDK (platform 37.2, build-tools 36.0.0, NDK 28.2.13676358), `cargo install cargo-ndk --version 4.1.2`, and `rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android`.

```bash
bash android/ffmpeg/build.sh     # once: the decoders for Dolby and DTS sound
cd android
./gradlew :app:assembleDebug     # -Pabis=x86_64 is enough for an emulator
```

- **Debug builds only reach the test servers** in [`tools/test-servers`](tools/test-servers/README.md), so that testing can't change a real library. See [`docs/android/RELEASING.md`](docs/android/RELEASING.md) for real builds.

### Automated CI & Releases

[`.github/workflows/release.yml`](.github/workflows/release.yml) runs tests and builds release artifacts on pushes to `main` or manual **workflow_dispatch**:
- **Windows (`x86_64`)**: `CrustyFin-windows-x86_64-setup.exe` and `CrustyFin-windows-x86_64.zip` *(both with bundled MPV and `libmpv`)* and standalone `CrustyFin.exe`
- **macOS (`arm64` & `x86_64`)**: `CrustyFin-macos-arm64.dmg` / `.app.zip` and `CrustyFin-macos-x64.dmg` / `.app.zip` *(each with bundled `mpv.app` and `libmpv`)*
- **Linux (`x86_64`)**: `CrustyFin-x86_64.AppImage` and `CrustyFin-linux-x86_64.tar.gz` *(both require system `mpv` / `libmpv` and `glibc 2.35+`, see [Prerequisites](#prerequisites) for what Ubuntu 22.04 needs; the tarball includes `install.sh` for `.desktop` and dock integration)*, plus `CrustyFin-x86_64.AppImage.zsync` for tools that update AppImages
- **Android & Android TV**: `CrustyFin-<version>-android-arm64-v8a.apk`, `-armeabi-v7a.apk` and `-universal.apk`, signed. Only version tags build these; other runs check that the app compiles and passes its tests. See [`docs/android/RELEASING.md`](docs/android/RELEASING.md).

Pushing a version tag (e.g. `git tag v0.10.0 && git push origin v0.10.0`) automatically publishes a GitHub Release with all Windows, macOS, Linux, and Android downloads attached.

## App Data Location

- **Windows**: `%LOCALAPPDATA%\CrustyFin`. The installer puts the app itself in `%LOCALAPPDATA%\Programs\CrustyFin`; uninstalling it keeps your data.
- **macOS**: `~/Library/Application Support/CrustyFin`
- **Linux / Unix**: `$XDG_DATA_HOME/CrustyFin` (or `~/.local/share/CrustyFin`)
- **Android**: inside the app's own storage. It isn't part of the device's backups, and uninstalling the app removes it.

## Contributing & Bug Reports

CrustyFin is under active development, with ongoing work focused on playback reliability, customizability, and controller ergonomics.

Contributions, bug reports, UX feedback, and feature ideas are welcome:
- **Found a bug or rough edge?** Open an issue on GitHub with your OS (or your phone or TV and its Android version), player mode (`Inbuilt` or external), and steps to reproduce.
- **Want to contribute?** Fork the repository, create a branch from `main`, verify with `cargo test --workspace`, and submit a pull request.

## License

Licensed under the [MIT License](LICENSE). The Android app also contains [FFmpeg](https://ffmpeg.org) (LGPL 2.1 or later) for Dolby and DTS sound, see [`android/ffmpeg`](android/ffmpeg/README.md).

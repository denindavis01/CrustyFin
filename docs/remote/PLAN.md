# The phone as a remote: plan

Status: revision 1, waiting for the council. Nothing is built. Written on `feat/remote-control`, which starts from `android/port` at `6c0bb7b`. File and line numbers are from that commit.

## 1. Goal and scope

Someone holding the CrustyFin phone app can send a film or episode to CrustyFin on a PC or TV, and control what plays there.

It uses Jellyfin's own remote control. The phone asks the server, and the server passes it on to the other device. There is no pairing: the devices only have to be signed in to the same account on the same server. It works away from home, and other Jellyfin apps can control CrustyFin the same way.

**Agreed with the user (2026-12-25):**
- Jellyfin's remote control, not our own protocol.
- The first version has: "Play on…" from the phone; a remote page with pause, seeking, skipping, next episode, volume, sound and subtitle tracks; moving playback between the phone and the device; a switch on each device to turn it off.
- CrustyFin must already be open on the PC or TV.
- Only the built-in player is controlled.
- Work starts after Android's first release (0.9.7), so it doesn't delay it.

**Chosen here, for the user to overrule:**
- Remote control is **on by default** on the PC and TV, as in Jellyfin's own apps.
- A device only obeys **its own account**. The server also lets administrators control everyone's devices; CrustyFin ignores that.
- The PC shows up under its **computer name**. Today every Windows PC is called "Windows Desktop".

**Not in this version:** an arrow pad for the TV app; controlling external players; queues ("play next", shuffle); music sent to a device; the PC or TV as the remote; a notification or lock-screen remote on the phone; waking a device up; showing messages from the server.

## 2. Facts

### 2.1 Checked against real servers

Measured on 2026-12-25 on the two throwaway Jellyfin 12.4 servers of `tools/test-servers` (B runs under `/jf`), with a Python probe and a small Rust program. No other server was used. §9 makes the probe a permanent tool.

| # | Fact |
|---|---|
| J1 | `GET {base}/socket` upgrades with our `Authorization` header alone, also under a base path. Without a valid token it answers **403**, not 401. |
| J2 | The server sends `ForceKeepAlive` with `60`. It answers each `{"MessageType":"KeepAlive"}` with one of its own. Without them it ends the session at 60 s but **leaves the socket open**, so a client can't rely on being told. |
| J3 | A device can be controlled when it has posted its capabilities **and** has an open socket. The capabilities are remembered, so a new socket is enough. The session keeps its id. |
| J4 | When the last socket closes, the session goes at once. A command to it then gets 404. The next playback report brings back the session with what is playing. |
| J5 | Commands arrive in 7–60 ms. A report from the player shows in `GET /Sessions` and in pushes within 10–180 ms. |
| J6 | `Play` arrives as `{ItemIds, PlayCommand, ControllingUserId, StartPositionTicks?, StartIndex?, AudioStreamIndex?, SubtitleStreamIndex?, MediaSourceId?}`. One episode arrives **with the ones after it**. An unknown id gives an empty list and still 204. |
| J7 | `Playstate` arrives as `{Command, SeekPositionTicks?, ControllingUserId}`, and `GeneralCommand` as `{Name, Arguments, ControllingUserId}`, with arguments as **text** (`{"Volume":"40"}`, `{"Index":"-1"}`). |
| J8 | Every report **replaces** volume, mute and tracks. What a report leaves out is gone. |
| J9 | Between reports the server moves the position along by itself. |
| J10 | An administrator sees and can control everyone's devices. A normal user gets 403 for someone else's. `ControllingUserId` says who asked. |
| J11 | With two sockets for one session, a command goes to the one that last sent something. |
| J12 | After `/Sessions/Logout` the server closes the socket within 0.03 s. |
| J13 | **Live TV:** if reports name the `LiveStreamId`, the server closes the channel **as soon as the socket drops**. If only the stop names it, the channel survives a drop, but when another app watches the same channel the tuner **is never released**. Leaving it out everywhere and calling `POST /LiveStreams/Close?liveStreamId=` after the stop is right in all three cases tried (alone, we leave first, the other app leaves first). |
| J14 | From Rust: reqwest 0.12.28 with `http1_only()`, then `Response::upgrade()`, then `tokio_tungstenite::WebSocketStream::from_raw_socket` works over HTTP, over HTTPS where the server also offers HTTP/2, and under a base path. |

Read in Jellyfin 12.4's source, not measured:
- With `InactiveSessionThreshold` set, the server sends `Stop` to a session paused for too long, in that session's own name.
- When an account remembers its track choices, reported track indexes are stored for the title.
- Each connection and disconnection is a line in the server's activity log, as with Jellyfin's own apps.
- The values in the `Authorization` header are percent-decoded.
- A new device name with a known token renames the device. Nobody is signed out.

### 2.2 In our code

| Area | Fact |
|---|---|
| HTTP | One `client_builder()` for each platform (`http.rs:83/90`), with an IPv4-first resolver, redirects only within one origin, and `HostPolicy` checked in `send_checked` (`:103`). No WebSocket crate in `Cargo.lock`. `android.yml:61` fails the build when `aws-lc`, `native-tls` or `openssl` gets in |
| Header | `auth_headers` (`jellyfin.rs:416`) builds the header with `HeaderValue::from_str` and **leaves it out silently** when that fails. It fails for any letter outside ASCII |
| Name | `ClientIdentity::desktop` (`platform.rs:22`) has three fixed names. `host_label` falls back to `USER`, which is what a Mac app started from Finder gets |
| Reports | `playing_json` (`jellyfin.rs:1586`) always says `IsMuted: false` and never gives a volume. The desktop never names its tracks. `base_playstate_json` puts `LiveStreamId` in every report |
| Reporter | One worker per playback (`reporter.rs`). `Command::Tracks` changes what the next report says without sending one |
| Desktop timing | `LiveReportThrottle` (`inbuilt_player_view.rs:114`), for the player and picture-in-picture: every 5 s, on pause, and on jumps of 8 s or more |
| Desktop commands | `media_controls::run_command` (`:357`) already does play, pause, seek, next, stop and volume for the player, then picture-in-picture, then music |
| Desktop playing | `play_item` (`app_state.rs:2872`) → `spawn_mpv_for_item` (`:3732`), which uses the external player when `playback_mode` says so. `resume` is a yes or no; there is no start position to pass |
| External players | Tracked in `active_external_sessions` (`app_state.rs:342`). Starting another title doesn't close them |
| Tracks | mpv numbers tracks by place; Jellyfin has its own indexes. `build_inbuilt_playback_request_with_mode` (`:3240–3300`) converts from Jellyfin to mpv. Nothing converts back |
| Core play | `LibraryStore::play` (`store/play.rs:84`) needs the title to be loaded already. `fetch_typed_item_details` (`jellyfin.rs:2636`) gets one by id |
| TV player | `PlayerActivity` is `singleTop` and has no `onNewIntent`. Starting it again while it's open **does nothing** |
| On screen | `Graph.showing` → `set_foreground` already follows whether the Android app is on screen |

## 3. How it fits together

```
phone                         Jellyfin                     PC or TV
remote::control  ── HTTP ──►  /Sessions/{id}/…  ── socket ──►  remote::target
                 ◄── HTTP ──  /Sessions          ◄── HTTP ───  PlaybackSessionReporter
```

A new module `crustyfin_core::remote` holds everything both apps share:

| File | Holds |
|---|---|
| `remote/message.rs` | Turns a socket message into a `RemoteAction`. No I/O |
| `remote/link.rs` | One socket to one server: connect, keep alive, reconnect |
| `remote/target.rs` | `RemoteTarget`: a link per server, the capabilities, who may give commands |
| `remote/control.rs` | The phone's side: which devices there are, and sending commands |

The desktop and `crustyfin-ffi` stay thin: they feed `RemoteTarget` and carry out `RemoteAction`s.

**The device needs a socket. The phone doesn't.** The phone asks `GET /Sessions` when it needs to know (§5.2). That has no connection to look after, works behind a proxy that blocks WebSockets, and gets only the one session instead of everyone's.

**New crate:** `tokio-tungstenite` 0.28 with only its `handshake` feature, which brings `tungstenite`, `sha1`, `data-encoding` and `utf-8`. TLS, DNS, redirects and the host rules stay reqwest's (J14).

## 4. The device being controlled

### 4.1 The link

- **Where to:** every member server that is online, with its current address. For one server without Unified Library, that is the signed-in one.
- **Kept right by comparing, not by hooks.** The desktop's 2 s monitor loop and the core's `watch_servers` tick both call `RemoteTarget::set_servers(wanted)`. It does nothing when the list is the same. That covers signing in and out, switching profile, a server coming and going, a changed address, and the setting. Signing out, switching profile and leaving the screen on Android also call it directly, so the link closes at once.
- **On Android only while the app is on screen.**
- **Connecting:** post the capabilities, then open the socket. The request has the normal headers, a 10 s limit, `http1_only`, and passes `HostPolicy`. It checks `Sec-WebSocket-Accept`. The token is never in the address or the log.
- **Alive:** a `KeepAlive` every 30 s. If nothing at all arrived within 10 s after one, the link is dead (J2): close it and connect again. This also covers waking from sleep.
- **Reconnecting:** after 1, 2, 4… up to 60 s, with some randomness, and from 1 s again once a link has lasted a minute.
- **403 or 401:** stop until `set_servers` gives another token. The existing health checks deal with expired sign-ins.
- **Any other answer than 101** means that something in between doesn't pass WebSockets on. Try again every 10 min, and say so in Settings (§6).
- **Messages** over 16 MiB close the link. Only `MessageType` is read first; kinds we don't use are dropped without reading further.
- **After connecting while something plays**, the player reports at once, so the session shows it again (J4).

### 4.2 Capabilities

`POST /Sessions/Capabilities/Full` with `SupportsMediaControl: true`, `SupportsPersistentIdentifier: true` and:

| | Desktop | TV app |
|---|---|---|
| `PlayableMediaTypes` | `Video`; empty when libmpv is missing | `Video` |
| `SupportedCommands` | `PlayState`, `SetVolume`, `VolumeUp`, `VolumeDown`, `Mute`, `Unmute`, `ToggleMute`, `SetAudioStreamIndex`, `SetSubtitleStreamIndex`, `ToggleFullscreen` | The same without `ToggleFullscreen`, and without the volume ones when `AudioManager.isVolumeFixed` |

**While an external player is open** the desktop posts an empty `SupportedCommands` and an empty `PlayableMediaTypes`, and the full lists again when it closes. The phone then says "Playing in another player" instead of showing buttons that do nothing. Without this, a "Play on…" would also start a second film next to the first, because nothing closes an external player.

Turning the setting off posts `SupportsMediaControl: false` and closes the links.

### 4.3 Commands

```rust
pub struct RemoteCommand { pub server_id: String, pub action: RemoteAction }
pub enum RemoteAction {
    Play { item_id: String, start_secs: f64, source_id: Option<String>,
           audio: Option<i32>, subtitle: Option<Option<i32>> },
    Resume, Pause, PlayPause, Stop, Next, Previous, SeekTo(f64), SkipBack, SkipForward,
    Volume(f64), VolumeBy(f64), Mute(Option<bool>),
    Audio(i32), Subtitle(Option<i32>), ToggleFullscreen,
}
```

Rules, all in the core and tested there:
- **Who:** `ControllingUserId`, compared as a GUID, must be the account this link is signed in with. Anything else is dropped. The server's own idle `Stop` passes, because it carries our id.
- **Play:** only `PlayNow`. It plays `ItemIds[StartIndex or 0]` and ignores the rest; the device's own Up Next goes on from there. No `StartPositionTicks` means from the beginning, as in Jellyfin's web app. A missing track means "as this device prefers", and subtitle `-1` means off.
- **Checked values:** ids must be GUIDs, since they go into request paths. Positions are clamped to 0 or more, volume to 0–100. Numbers come as text (J7) and both forms are read.
- Everything else is ignored and noted in the debug log without its contents.

Commands are carried out in the order they came, on the app's UI thread. A `Play` while another is still being fetched replaces it. A `Play` that comes back after the profile changed is dropped, through the existing generation counters.

### 4.4 Desktop

- `play_remote(server_id, item_id, …)` gets the title from that member with `fetch_typed_item_details`, tags it with its server, and calls `spawn_mpv_for_item`. A channel goes through `play_live_channel`. Something that isn't a video or a channel gets a message on the PC.
- `spawn_mpv_for_item` gets two more inputs: a start position that replaces the resume point, and "use the built-in player". The second is a copy of the settings with `playback_mode = Inbuilt`, so the saved choice stays as it is.
- The window comes to the front and is restored if minimised, as for any title played there (`activate_window` already does both).
- The rest goes to `run_command`. New there: muting, the two track choices, skipping by the app's usual step, and full screen for the window the video is in.
- **Tracks:** the code that turns Jellyfin's indexes into mpv's numbers also returns the list to go back. It's kept with the session and used for choosing a track and for reporting. Subtitles that are off or hidden are `-1`.

### 4.5 TV app

- `LibraryStore::play_by_id(server_id, item_id, start, source, tracks)` gets the title and joins the normal path at `play_card`, which gets a start position and tracks to use.
- The core sends `CoreEvent::Remote(action)`. It must not get lost, so `AppEvents` gives it its own unlimited channel, like `messages`, instead of the shared flow that drops the oldest.
- **Playing while the player is open:** `PlayerActivity.onNewIntent` closes the current `PlayerModel`, waits for its stop report, and makes a new one. This is needed whether it was started by hand or remotely.
- Volume is the TV's own media volume through `AudioManager`, as the phone's volume swipe already does.

### 4.6 Reports

- The reporter learns the volume and mute with a `Command::Sound`, next to `Command::Tracks`. `playing_json` sends `VolumeLevel` and the real `IsMuted`. When the app doesn't know the volume, it leaves it out.
- The desktop reports its tracks too, as the Android app already does. **This is visible elsewhere:** Jellyfin then remembers the choice for that title when the account asks it to.
- Changes in volume, mute or tracks, and seeks of 2 s or more, are reported at once, at most four times a second. The regular pace stays 5 s on the desktop and 10 s on Android.
- **Live TV (J13):** `LiveStreamId` leaves the reports. After the stop, the worker calls `POST /LiveStreams/Close`. This applies whether remote control is on or not, so there's one way to close a channel. A crash leaves the tuner open until the server restarts, as today: the server's own idle check doesn't name the stream either.

### 4.7 The name of the PC

- `device_name` becomes the computer's name: `COMPUTERNAME` on Windows, `scutil --get ComputerName` on macOS, `/proc/sys/kernel/hostname` on Linux. Without one it stays as it is today. The user name is no longer used for `host_label`. Existing device ids are saved and don't change.
- Values in the `Authorization` header are percent-encoded where they aren't plain ASCII letters, digits, spaces or `-._`. Without this, a PC called "Büro" would send **no sign-in at all** (§2.2). The device id must come out unchanged for every id we make.
- `auth_headers` logs an error if the header still can't be made.
- An administrator of the server sees this name in the device list. The release notes say so.

## 5. The phone

Only on phones and tablets (`!isTv`).

### 5.1 Which devices

- `control::devices()` asks each online member for `GET /Sessions?controllableByUserId={me}` and keeps sessions of **our own account** that aren't this phone.
- One device on several servers is one entry, joined by `DeviceId` and `Client`. It remembers its session on each server.
- It asks when Home or a title's page opens, and every 20 s while one of them is on screen.

### 5.2 What is on the screen

**Title page.** A round button "Play on…" after Play, only when a device is there. It opens the usual menu with one line per device: its name, and what it plays now. Choosing one sends the title with the chosen version and the resume point, and opens the remote page. "Play from the start" keeps meaning this phone.

A device that isn't signed in to a server with this title is shown greyed out with the reason. When the title is on several servers, the chosen version's server is used if the device is there, else the first server in the usual order where it is.

**"Playing on" line.** Above the bottom bar, only while one of our devices plays something: the title and the device's name. A tap opens the remote page. This is how to control something started on the PC itself.

**Remote page.** Everything is on one screen:

```
 ‹   Living room PC                    ⋮   (Move here, Full screen, Stop)

              [ poster ]
        Show • Season 2, episode 5
               Title

   0:41:12 ───────●──────────── 1:32:40

        ⏮    ↺10     ❚❚     10↻    ⏭

   🔈 ────────●────────────   Sound and subtitles
```

- The phone's volume buttons change the device's volume while this page is open.
- Parts that the device doesn't offer are left out: volume, full screen, tracks when there is nothing to choose, previous and next for films.
- Dragging the seek bar sends one command, on letting go. Dragging the volume sends at most one every 150 ms, and the last one always.
- When the device plays in an external player, the page says so in place of the buttons.
- The page has its own simple bars. The phone player's seek bar and swipes stay untouched.

**Keeping up.** The page asks for that one session every 2 s, moves the position along itself in between, and asks 0.3 s and 1 s after each command. It stops when the page or the app isn't on screen. The seek bar and pause button move at once and go back if the device disagrees.

**Did it arrive?** A 204 only means that the server took it. The phone waits for the device's own report to show the change: 4 s for a command, 15 s for a title to start. If that doesn't come, it says "Living room PC didn't react". That one rule covers a closed app, a dropped link, no libmpv and an older CrustyFin.

### 5.3 Moving playback

- **Move here** (remote page): read the position, send `Stop`, wait up to 3 s until the session shows nothing playing, then play here from that position. Waiting makes the device's last report come before our first one. If the stop doesn't go through, nothing starts here and the phone says so.
- **Play on…** (phone player): pause here, send the title with position, version and tracks, and wait until the device plays it. Then close the player and open the remote page. If the device doesn't start, playback goes on here. The button sits in the top line next to the lock, only when a device is there.

Version and track indexes belong to one server. If the title moves to another server's copy, they are left out and only the position goes along.

## 6. Settings and texts

| Where | What |
|---|---|
| Desktop, Settings → Preferences | "Remote control", two cards like the picture-in-picture ones: **On** "Your phone and other Jellyfin apps can play and control videos here" / **Off** "Nothing can control this computer" |
| TV app, Settings → Playback | The same as a switch |
| Under both, only when a link can't be made | "Remote control doesn't get through to {server}. Its proxy may not allow WebSockets." |
| Phone | No setting |

The setting belongs to the device, not the profile, and is read before the first link is made.

Every text goes through `tr`/`trf` with French in `fr.rs`; the existing test fails when one is missing. To be decided with the screens: "Play on…" (*Lire sur…*), "Playing on {}" (*Lecture sur {}*), "Move here" (*Continuer ici*), "{} didn't react" (*{} n'a pas réagi*), "Playing in another player" (*Lecture dans un autre lecteur*).

## 7. Privacy and safety

- Everything goes through the person's own Jellyfin server, with the sign-in the app already has.
- Someone who shares the account can play something on the PC. That is how Jellyfin works, and the reason for the switch.
- An administrator of the server can't start or control anything on someone's CrustyFin, unlike with other Jellyfin apps.
- A command can only do what §4.3 lists. No text, address or path from a message is shown or opened.
- The phone never sends a token to the device or the other way round.

## 8. Phases

Each phase ends with a gate, noted in `docs/remote/gates/`. Nothing is pushed, merged or released without the user.

| Phase | What | Gate |
|---|---|---|
| 0 | The link on Android: J14 in an Android build, against the sandbox over plain HTTP and the TLS proxy | Connects on the emulator with rustls and the platform's certificate check; a wrong or untrusted certificate is refused; the banned-crates check passes for all three Android targets |
| 1 | Core: messages, link, target, reports, Live TV closing, name and header | Core tests (§9). Desktop behaves as before with remote control off. The live channel cases of J13 pass with the real reporter |
| 2 | Desktop as a device, and its setting | From the probe: play with position and tracks, every command, picture-in-picture, external player open, a server restart in the middle of a film, a dropped link in the middle of a live channel. The user tries it from Jellyfin's web app |
| 3 | Phone: devices, title page, remote page | Phone emulator against the desktop on the sandbox. **Screens go to the council first, as pictures.** Then the user's own phone and PC |
| 4 | TV app as a device | TV emulator: play from Home, play while a film is open, commands, leaving the app |
| 5 | Moving playback both ways | Positions stay within 2 s; the resume point on the server is right afterwards; a device that doesn't answer loses nothing |

Phases 2 and 3 are useful by themselves, so a release can come after phase 3.

**Keeping it small.** Expected size without tests: about 900 lines in the core, 500 on the desktop, 250 in the FFI and 900 in Kotlin. If a phase needs much more, stop and ask the user.

## 9. Testing

**Never on the user's home server.** Opening a link posts capabilities and shows a session, so it writes. The user does the last check of phase 3 with their own devices.

- **Probe:** `tools/test-servers/remote.py`, from the program behind §2.1. It plays the phone's part from the command line (`devices`, `play`, `send`, `watch`) and has `check`, which repeats J1–J13 so that a new Jellyfin version can be checked in about a minute.
- **Core, without a server:**
  - real recorded messages in, `RemoteAction`s out, with the refusals of §4.3;
  - a small socket server in the test for: capabilities before the socket, silence after a `KeepAlive`, reconnecting, 403, an answer that isn't 101, changing the server list;
  - reports with volume, mute and tracks; no `LiveStreamId` in any report, and one `LiveStreams/Close` after the stop;
  - a PC name with accents, quotes and commas, and an unchanged device id.
- **Desktop:** track numbers both ways, with embedded and external subtitles. End to end with a separate profile folder, silent, without taking the mouse. Full screen isn't scripted; the user tries it.
- **Android:** the remote page's model with the fake core: the 4 s and 15 s limits, a drag, going back when the device disagrees, both moves with a device that doesn't answer. The TV's second "play" in an instrumented test.

## 10. Known limits

- The TV must have CrustyFin on screen. A screensaver ends the link.
- Two CrustyFin windows on one PC share one session, and a command goes to either one (J11).
- "Next" does nothing in the desktop's picture-in-picture, as with the media keys today.
- Volume on a TV that leaves it to the amplifier or HDMI can't be changed from here.
- A PC with its screen off starts playing, but the screen may stay off.

## 11. Later

An arrow pad for the TV app (`MoveUp`… `Select`, `Back`). External mpv through the IPC pipe it already has. Queues and music. A notification with controls on the phone.

# The phone as a remote: plan

Status: ready to build from, after four council rounds. Claude Fable: 7.5, 8.5, 9.0, 9.2, satisfied. GPT Astra: 6.7, 7.6, 8.2, not satisfied, then out of usage before it could review the fixes for its last findings; Fable checked those. Gemini was out of usage throughout. §12 lists what changed. Astra's review of revision 4 came late, after most of it was built: 8.4, not satisfied; §12 says what became of its findings. All phases are built (`docs/remote/gates/`); §5 was revised after the council saw the screens as pictures and the user asked for switching devices. Written on `feat/remote-control`, which starts from `android/port` at `6c0bb7b`. File and line numbers are from that commit.

## 1. Goal and scope

Someone holding the CrustyFin phone app can send a film or episode to CrustyFin on a PC or TV, and control what plays there.

It uses Jellyfin's own remote control. The phone asks the server, and the server passes it on to the other device. There is no pairing: the devices only have to be signed in to the same account on the same server. It works away from home too. Jellyfin's own apps can control CrustyFin the same way, which is why §4.3 has a few commands that our phone doesn't send.

**Agreed with the user (2026-12-25):**
- Jellyfin's remote control, not our own protocol.
- The first version has: "Play on" from the phone; a remote page with pause, seeking, skipping, next episode, volume, sound and subtitle tracks; moving playback between the phone and the device; a switch on each device to turn it off.
- CrustyFin must already be open on the PC or TV.
- Only the built-in player is controlled.
- Switching the device that plays, as in Spotify: one list with every device and this phone, and what plays goes on where one taps (§5.4).
- Work starts after Android's first release (0.9.7), so it doesn't delay it.

**Chosen here, for the user to overrule:**
- Remote control is **on by default** on the PC and TV, as in Jellyfin's own apps. The first time it's ready, the PC and the TV each say so once and name the setting.
- A device only obeys **its own account**. The server also lets administrators control everyone's devices; CrustyFin ignores that.
- While remote control is on, the PC shows up under its **computer name**. Today every Windows PC is called "Windows Desktop", and it's called that again when remote control is off.

**Not in this version:**
- on the device: external players, music, starting a Live TV channel, queues ("play next", shuffle), waking a device up, messages from the server, an arrow pad for the TV app;
- on the phone: controlling other apps than CrustyFin, a notification or lock-screen remote, moving a Live TV channel. The PC and TV aren't remotes themselves, so devices are switched from the phone.

## 2. Facts

### 2.1 Checked against real servers

Measured on 2026-12-25 on the two throwaway Jellyfin 12.4 servers of `tools/test-servers` (B runs under `/jf`), with Python probes and small Rust programs. No other server was used.

| # | Fact |
|---|---|
| J1 | `GET {base}/socket` upgrades with our `Authorization` header alone, also under a base path. Without a valid token it answers **403**, not 401. |
| J2 | The server sends `ForceKeepAlive` with `60`. It answers each `{"MessageType":"KeepAlive"}` with one of its own. Without them the session was gone after 60 s, while our end of the socket still looked open at 78 s. |
| J3 | A device is listed as controllable when it has posted its capabilities **and** has an open socket. The capabilities are remembered per device, so a new socket is enough. The session keeps its id. Capabilities only inform: the server passes on commands that a device didn't list. |
| J4 | When the last socket closes, the session goes at once. A command to it then gets 404. The next playback report brings back the session with what is playing. |
| J5 | Commands arrive in 7–60 ms. A report from the player reached another device's session updates within 10–180 ms. |
| J6 | `Play` arrives as `{ItemIds, PlayCommand, ControllingUserId, StartPositionTicks?, StartIndex?, AudioStreamIndex?, SubtitleStreamIndex?, MediaSourceId?}`. One episode arrives **with the ones after it** when the account plays next episodes by itself. An unknown id gives an empty list and still 204. |
| J7 | `Playstate` arrives as `{Command, SeekPositionTicks?, ControllingUserId}`, and `GeneralCommand` as `{Name, Arguments, ControllingUserId}`, with arguments as **text** (`{"Volume":"40"}`, `{"Index":"-1"}`). |
| J8 | Every report **replaces** volume, mute and tracks. What a report leaves out is gone. |
| J9 | Between reports the server moves the position along by itself. `LastPlaybackCheckIn` only changes with a real report. |
| J10 | The sandbox's administrator could see and control another user's device. A normal user got 403. `ControllingUserId` says who asked. |
| J11 | With two sockets for one session, a command goes to the one that last sent something. |
| J12 | After `/Sessions/Logout` the server closes the socket within 0.03 s. |
| J13 | **Live TV:** if reports name the `LiveStreamId`, the server closes the channel **as soon as the socket drops**. If only the stop names it, the channel survives a drop, but when another app watches the same channel the tuner **is never released**. Leaving it out everywhere and calling `POST /LiveStreams/Close?liveStreamId=` works: alone, when we leave first, when the other app leaves first, as an administrator, as a normal user, before, after or together with the stop, and with a channel the server converts, whichever `PlayMethod` the reports name. **Closing twice** counts twice: the other viewer loses the picture. Signing out closes no channel, with or without the id in the reports. |
| J14 | From Rust: reqwest 0.12.28 with `http1_only()`, then `Response::upgrade()`, then `tokio_tungstenite::WebSocketStream::from_raw_socket` works over HTTP, under a base path, and over HTTPS with the desktop's TLS. |
| J15 | **Not with Android's TLS as it is.** With a ready-made rustls setup, reqwest leaves its protocol list alone. Offering `h2` and `http/1.1`, the server picked `h2` and the request failed. Offering only `http/1.1` worked. |
| J16 | `HeaderValue::from_str` refuses "Büro" and "電脳". Percent-encoded, the server shows the name correctly. |
| J17 | A signed-in device that sends another name, with an accent, a comma and quotes, is renamed. Its token still works and there is still one device. |

Read in Jellyfin 12.4's source, not measured:
- A show or season sent to a device becomes all its episodes by name, not the one to go on with.
- A stop clears whatever the session plays, also when that is already the next title.
- With `InactiveSessionThreshold` set, the server sends `Stop` to a session paused for too long, in that session's own name.
- When an account remembers its track choices, reported track indexes are stored for the title.
- Each connection and disconnection is a line in the server's activity log, as with Jellyfin's own apps.

### 2.2 In our code

| Area | Fact |
|---|---|
| HTTP | One `client_builder()` for each platform (`http.rs:83/90`), with an IPv4-first resolver, redirects only within one origin, and `HostPolicy` checked in `send_checked` (`:103`). No WebSocket crate in `Cargo.lock`. `android.yml:61` fails the build when `aws-lc`, `native-tls` or `openssl` gets in |
| Header | `authorization` (`jellyfin.rs:392`) writes the value, for image loading too. `auth_headers` (`:411`) **leaves the header out silently** when it can't be made |
| Name | `ClientIdentity::desktop` (`platform.rs:22`) has three fixed names. `host_label` falls back to `USER`, which is what a Mac app started from Finder gets |
| Reports | `playing_json` (`jellyfin.rs:1586`) always says `CanSeek: true` and `IsMuted: false`, and never gives a volume. The desktop never names its tracks. `base_playstate_json` puts `LiveStreamId` in every report |
| Reporter | One worker per playback (`reporter.rs`), so nothing orders the stop of one title and the start of the next. The desktop (`app_state.rs:3047`) and Android (`PlayerModel.kt:298`) both send the stop in the background and go on |
| Desktop timing | `LiveReportThrottle` (`inbuilt_player_view.rs:114`), for the player and picture-in-picture: every 5 s, on pause, and on jumps of 8 s or more since the last report |
| Desktop commands | `media_controls::run_command` (`:357`) does play, pause, seek, next, stop and volume for the player, then picture-in-picture, then music, whichever server they are from |
| Desktop playing | `play_item` (`app_state.rs:2872`) → `spawn_mpv_for_item` (`:3732`), which uses the external player when `playback_mode` says so, and opens Settings when libmpv is missing. `resume` is a yes or no; there is no start position to pass |
| External players | Tracked in `active_external_sessions` (`app_state.rs:342`) from the moment they run. Starting another title doesn't close them. One that is still starting while the profile changes is never listed. Two ways of starting one on a Mac (IINA without its helper, QuickTime) can't be tracked |
| Tracks | mpv numbers tracks by place; Jellyfin has its own indexes. `build_inbuilt_playback_request_with_mode` (`:3240–3300`) converts from Jellyfin to mpv. Nothing converts back. A subtitle file that fails to load shifts the numbers after it |
| Core play | `LibraryStore::play` (`store/play.rs:84`) finds the episode to go on with (`PoolView::next_in_series`, `library/pool.rs:126`, which may answer with a copy on one server only), but needs the title to be loaded already. `fetch_typed_item_details` (`jellyfin.rs:2636`) gets one by id |
| Android player | `PlayerActivity` is `singleTop` and has no `onNewIntent`: starting it again while it's open **does nothing**. Its screen holds one model for good, and `model.closed` finishes the activity |
| Live TV | `play_live_channel` (`app_state.rs:1295`) opens the channel first. If the player then doesn't start, for whatever reason, nobody closes it. `sign_out` (`:965`) ends the session before it ends playback |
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

**The device needs a socket. The phone doesn't.** The phone asks `GET /Sessions` when it needs to know (§5.3). That has no connection to look after, works behind a proxy that blocks WebSockets, and gets only the one device instead of everyone's.

**New crate:** `tokio-tungstenite` 0.28 with only its `handshake` feature, which brings `tungstenite`, `sha1`, `data-encoding` and `utf-8`. TLS, DNS, redirects and the host rules stay ours (J14). `client_builder` takes the protocols to offer, and the link's client offers only `http/1.1` (J15). The normal API client keeps HTTP/2.

## 4. The device being controlled

### 4.1 The link

- **Where to:** every member server that is online, with its current address. For one server without Unified Library, that is the signed-in one.
- **Kept right by comparing, not by hooks.** The desktop's 2 s monitor loop and the core's `watch_servers` tick both call `RemoteTarget::set_servers(wanted)`. It does nothing when the list is the same. That covers signing in and out, switching profile, a server coming and going, a changed address, and the setting. Signing out, switching profile and leaving the screen on Android also call it directly, so the link closes at once.
- **On a TV only while the app is on screen. On a phone never:** no link, no capabilities.
- **Connecting:** post the capabilities, then open the socket. The request has the normal headers and a 10 s limit, and passes `HostPolicy`. It checks `Sec-WebSocket-Accept`. The token is never in the address or the log.
- **Alive:** a `KeepAlive` every 30 s. If nothing at all arrived within 10 s after one, the link is dead (J2): close it and connect again. This also covers waking from sleep.
- **Reconnecting:** after 1, 2, 4… up to 60 s, with some randomness, and from 1 s again once a link has lasted a minute. A server error (5xx) counts as a dropped link.
- **401 or 403:** ask `validate_session`. If it can't answer, that is a dropped link. If the sign-in is refused there too, or belongs to another account, stop until `set_servers` gives another token, and act on it directly, provided the profile and the token are still the same: `reject` in the store (`note_errors` doesn't do, since it only knows 401), and on the desktop a call that reloads that member, whose refusal `app_state/federation.rs:343` handles. If the sign-in is fine, something in between refused the socket.
- **Something in between** also explains any other answer than 101. Try again every 10 min and whenever the address changes, and say so in Settings (§6).
- **Messages** over 16 MiB close the link. Only `MessageType` is read first; kinds we don't use are dropped without reading further.
- **After connecting**, a player that has already started reports once, so the session shows it again (J4).

### 4.2 Capabilities

`POST /Sessions/Capabilities/Full` with `SupportsMediaControl: true`, `SupportsPersistentIdentifier: true` and:

| | Desktop | TV app |
|---|---|---|
| `PlayableMediaTypes` | `Video`; empty when libmpv is missing | `Video` |
| `SupportedCommands` | `PlayState`, `SetVolume`, `VolumeUp`, `VolumeDown`, `Mute`, `Unmute`, `ToggleMute`, `SetAudioStreamIndex`, `SetSubtitleStreamIndex`, `ToggleFullscreen` | The same without `ToggleFullscreen`, and without the volume ones when `AudioManager.isVolumeFixed` |

While an external player is open, the desktop posts both lists empty, and the full ones again when it closes. It also posts them again when libmpv has just been installed. This only tells the phone what to show. The device itself refuses too (§4.3), because the server passes everything on (J3).

Turning the setting off posts `SupportsMediaControl: false` and closes the links.

### 4.3 Commands

```rust
pub struct RemoteCommand { pub server_id: String, pub action: RemoteAction, /* which link it came over */ }
impl RemoteCommand { pub fn is_current(&self) -> bool }   // false once `set_servers` dropped that sign-in

pub enum RemoteAction {
    Play { item_id: String, start_secs: f64, source_id: Option<String>,
           audio: Option<i32>, subtitle: Option<Option<i32>> },
    Resume, Pause, PlayPause, Stop, Next, Previous, SeekTo(f64), SkipBack, SkipForward,
    Volume(f64), VolumeBy(f64), Mute(Option<bool>),
    Audio(i32), Subtitle(Option<i32>), ToggleFullscreen,
}
```

**Read and checked in the core:**
- **Who:** `ControllingUserId`, compared as a GUID, must be the account this link is signed in with. Anything else is dropped. The server's own idle `Stop` passes, because it carries our id.
- **Play:** only `PlayNow`. It plays `ItemIds[StartIndex or 0]` and ignores the rest; the device's own Up Next goes on from there. No `StartPositionTicks` means from the beginning, as in Jellyfin's web app. A missing track means "as this device prefers", and subtitle `-1` means off.
- **Values:** item ids must be GUIDs, since they go into request paths. A source id is only looked up among the title's own versions; an unknown one is ignored. Positions are clamped to 0 or more, volume to 0–100. Numbers come as text (J7) and both forms are read.
- Everything else is ignored and noted in the debug log without its contents.

**Rules for carrying them out, the same in both apps:**
1. **Only what plays from that server.** Anything but `Play` acts on the video in the built-in player or picture-in-picture, and only if that video is from the command's server. Otherwise it's dropped, without a report. It never reaches music or a film from another server.
2. **`Play` replaces** what plays, music included and whichever server it is from, as choosing a title by hand does.
3. **`Play` is refused** while an external player is being started or is open, and when libmpv is missing. It's checked before anything that plays is touched, when the command comes and again right before playing. The count of external players belongs to the device, not to the profile. Nothing opens on the PC; the phone says that it didn't start.
4. **A waiting `Play` is called off** by a newer `Play`, by `Stop`, by a title started on the device itself, and when `is_current()` turns false (signing out, another profile, the setting, leaving the screen on Android). A link that only dropped and came back calls nothing off. Fetching the title doesn't hold up the commands after it: each `Play` takes a number, and only the newest may start.
5. One loop carries them out in order: on the desktop an App-level loop like the one in `media_controls::attach`, never inside a state update; on Android one collector in `Graph`. At most 64 wait; more are dropped.
6. **A report follows every command that rule 1 lets through**: once the player shows the effect, or after 0.3 s if nothing changed. mpv confirms a pause or a track only by an event, so a report made at once would still show the old state. That report is the phone's answer (§5.3). Before the file has loaded nothing is reported, whoever started the title (the check `LiveReportThrottle` makes today), so a command that comes while it loads can't make it look as if it plays.

### 4.4 Desktop

- `play_remote(server_id, item_id, …)` gets the title from that member with `fetch_typed_item_details`, tags it with its server, and calls `spawn_mpv_for_item`. Only films, episodes and other videos.
- `spawn_mpv_for_item` gets two more inputs: a start position that replaces the resume point, and "use the built-in player". The second is a copy of the settings with `playback_mode = Inbuilt`, so the saved choice stays as it is.
- A title started this way uses the reporter's `FirstFrame` rule, as on Android. A film that mpv can't open is then never reported as played, and keeps its resume point. Titles started on the PC itself report as today.
- An open dialog closes first, as with Esc, since it would cover the video. While someone edits a title's details or pictures, `Play` is refused as in rule 3, so nothing typed is lost.
- The window comes to the front and is restored if minimised, as for any title played there (`activate_window` does both in GPUI 0.2.2, `platform/windows/window.rs:690`).
- `run_command` does what it can already do, after rule 1. New: muting, the two track choices, skipping by the app's usual step, and full screen. In picture-in-picture, full screen brings back the full player, as the F key does there.
- **Tracks:** tracks inside the file keep the place-based numbers used today. `PlayerTrack` also reads mpv's `external-filename`, so a subtitle file is recognised by its address instead of a predicted number. Choosing an index that didn't load does nothing. Reports say `-1` for subtitles that are off or hidden, and leave out a track that can't be matched.

### 4.5 TV app

- `LibraryStore::play_by_id(server_id, item_id, start, source, tracks)` gets the title and joins the normal path at `play_card`, which gets a start position and tracks to use.
- The core hands each command over as an object, through a listener of its own (`RemoteOrders`) instead of the events' shared flow, which drops the oldest. `Controlled` in the app keeps at most 64 waiting and carries them out one after the other.
- **Playing while the player is open, on the TV only:** `PlayerKeeper.model` becomes Compose state and the screen is keyed by it. `onNewIntent` takes the new order, puts the new model in place and closes the old one. Only the current model's `closed` finishes the activity. On the phone, with its small window, nothing changes.
- `Stop` also clears an order that the player hasn't picked up yet. A model that is still loading is closed like any other.
- Volume is the TV's own media volume through `AudioManager`, as the phone's volume swipe already does. Where the TV refuses to go down to nothing, as Android 7 does, the video itself plays without sound until it's unmuted or the volume changes. That lasts when a remote sends another title.
- When a remote pauses the film, the TV shows its controls, as after its own pause key. When a remote changes the volume or mutes, the TV shows its own volume bar. Nothing else a remote does shows there.

### 4.6 Reports

- **Stop before start.** A new playback's first report waits for a stop that was **already asked for** in the same session (known by its token), for 3 s at most. It looks for one when the report is due, not when the title is prepared. A film that goes on in an external player isn't waited for. The worker waits, so neither app does. The wait ends at once when the new playback is itself stopped or the app quits. Without it, a late stop clears the new title from the session. After the 3 s, the next regular report puts it right, as it does today.
- The reporter learns volume and mute with a `Command::Sound`, next to `Command::Tracks`. `playing_json` sends `VolumeLevel` and the real `IsMuted`. When the app doesn't know the volume, it leaves it out.
- The desktop reports its tracks too, as the Android app already does. **This is visible elsewhere:** Jellyfin then remembers the choice for that title when the account asks it to.
- Changes in volume, mute or tracks are reported at once, at most four times a second and always the last one. The regular pace stays 5 s on the desktop and 10 s on Android, and the 8 s jump rule stays.
- **Live TV (J13):** `LiveStreamId` leaves the reports, and `CanSeek` is false for channels.
  - From the moment a channel is open, a small owner holds it and closes it when dropped. The reporter takes it over once the player runs. That covers every way in which playing doesn't start. If mpv fails later, the channel is closed right then, while the error is still on screen.
  - On stopping, the worker sends the stop and `POST /LiveStreams/Close` side by side, within the same time limit when the app quits. The close is only tried again if it never got a connection, since a second one would cut someone else off.
  - Signing out on the desktop ends playback first, then the session, so the stop and the close still have a valid sign-in.
  - All of this applies whether remote control is on or not, so there's one way to close a channel. A crash leaves the tuner open as today, though Jellyfin ends a converted channel by itself after a minute. So does an external player that can't be tracked: the owner lets go of the channel without closing it, since someone is watching.

### 4.7 The name of the PC

- The computer's name is `COMPUTERNAME` on Windows, `scutil --get ComputerName` on macOS, and `/proc/sys/kernel/hostname` on Linux. `authorization` uses it as `Device` while remote control is on **and only next to a token**, so a server that is just being looked up or signed in to doesn't see it. Otherwise, or without such a name, it's today's name. The setting is read before the first request with a token. Android's name stays as it is. The user name is no longer used for `host_label`. Existing device ids are saved and don't change.
- `authorization` percent-encodes its values where they aren't plain ASCII letters, digits, spaces or `-._` (J16). Every device id we make must come out unchanged.
- `auth_headers` logs an error if the header still can't be made.
- An administrator of the server sees this name in the device list. The release notes say so.

## 5. The phone

Only on phones and tablets (`!isTv`).

### 5.1 Which devices

- `control::devices()` asks each online member for `GET /Sessions?controllableByUserId={me}` and keeps sessions of **our own account** and of **CrustyFin** that aren't this phone.
- One device on several servers is one entry, joined by `DeviceId`. It remembers its session on each server.
- While the app is on screen it asks every 20 s when a device is known, and every 60 s when none is, so that a PC opened later and a film started there show up. A title's page and every list of devices ask when they open, also whether the title can play there. In the phone's player only its controls ask, at most every 10 s.

### 5.2 What is on the screen

The council judged these as pictures first (§12). Layout, texts and states below are the result.

**Title page.** A round button "Play on", only when a device is there. Its icon is a screen with a phone in front of it, the sign Spotify uses for this. It stands last in the row, so that nothing moves under a thumb when a device appears, and the row wraps where it's too narrow. It opens the list of §5.4 without this phone. Choosing a device sends the title and opens the remote page. "Play from the start" keeps meaning this phone.

What is sent is worked out as for playing here, but **only among the servers where the device is**: `LibraryStore::play` is split before it asks the server for a stream, and both use the first part with a `PoolView` of the servers that count. It finds the episode a show goes on with, the copy, its version and its own resume point. That way the episode always exists where the device is. A chosen version that isn't there falls back to the usual one.

**"Playing on" line.** Above the bottom bar on every screen that has one, only while one of our devices has a video open: a small poster, the title, and "Playing on {}" or "Paused on {}". A tap opens the remote page. This is how to control something started on the PC itself. With several, one that plays comes before a paused one, and the one shown stays as long as it has its title. It has no Pause and no progress: what it knows can be 20 s old. Messages stand above it.

**Remote page.** Everything is on one screen:

```
 ‹        Living room PC ▾         ⋮   (Full screen, Stop)

              [ poster ]
        Show • Season 2, episode 5
               Title

   0:41:12                     1:32:40
   ────────────●──────────────────────

   ▤     ↺10     ( ❚❚ )     10↻     ⏭

   🔈 ──────────────●─────────────────
```

- Pause is in the middle and everything keeps its place, also when a part is left out, so that a thumb finds it in the dark. The first button is sound and subtitles, with the icon the phone's player has for it.
- **Stop** can't be undone, so it isn't among these buttons. Where the menu would hold nothing else (a TV), the Stop button itself stands in its place.
- The times are above the bar, where the thumb doesn't cover them.
- **The two bars** react to dragging only. A tap that missed Pause must not move the film or the volume. A drag that ends far away from the bar is called off, as in the phone's player. Dragging the seek bar sends one command, on letting go. Dragging the volume sends at most one every 150 ms, and the last one always.
- The speaker shows when the device is muted, and a tap turns that on and off.
- The phone's volume buttons change the device's volume while this page is open.
- For an episode the poster is the show's, so nothing jumps when the next one begins. On a short screen the poster gives way first. On its side, and on a wide and low window, it stands at the left. The column is 480 dp wide at most.
- Left out when they don't apply: volume and full screen when the device doesn't list them, next when it isn't an episode, the seek bar and the skips for a channel.
- The track names come from the title itself, fetched once for the version that plays, and shown like in the phone's own player. The session's list can be another version's.
- The page has its own simple bars in the theme's colours. The phone player's seek bar and swipes stay untouched.
- **Texts in place of the buttons**, without the ▾ and ⋮ that could do nothing: starting or moving (with a button), playing in another player, waiting for the next episode, nothing playing, device gone. The page closes by itself only after its own Stop, never under a thumb.
- Its messages stand at the top, below the name, one at a time.
- Long names end in "…", rows grow with the font, and all of it works in a light theme, at 200 % and with TalkBack.

### 5.3 Did it arrive?

- **Asking:** `GET /Sessions?deviceId=…&controllableByUserId=…` on the server it plays from, then our session is picked by its id. Every 2 s, and 0.3 s and 1 s after a command; during a drag only after the last one. The position moves along by itself in between. It stops when the page or the app isn't on screen.
- One question at a time. An answer to a question asked before the last command is thrown away.
- **Shown at once:** the seek bar, pause and volume move immediately. The device's answer at 0.3 s confirms them. An answer that disagrees is believed from the 1 s question on, so nothing flickers.
- **The answer** to a control is a newer `LastPlaybackCheckIn` than before the command (J9, rule 6). What the device then says is what is shown, also if someone else changed it meanwhile. Without one in 4 s after the last command: "Living room PC didn't respond", and the buttons go back to what the device last said. A regular report can count as the answer by chance; what is shown is still true.
- **`Stop` is different:** it doesn't change `LastPlaybackCheckIn`. Its answer is that the session is still there and plays nothing. The page then closes.
- **For a title** the answer is that this title plays there, reported after the command and near the position sent, within 15 s. Until then the page shows that it's loading, with only Stop.
- **Nothing plays, or the session is missing**, and we didn't send `Stop`: a next episode may be loading, perhaps from another server. The page stays as it is for 10 s and asks all of the device's servers each time. It follows the title to where it turns up, with its version and tracks. After that it says that nothing plays, or that the device is gone when it's missing everywhere. A film that ends with its session still there has nothing to wait for, and says so at once.
- A 204 only means that the server took it.

### 5.4 Switching the device

**One list, "Play on".** The name on the remote page opens it, and in the phone's own player the icon from the title page, left of the lock and only when a device is there. In the player it's a card like the ones for sound and chapters.

- This phone first, then the devices by name, then those that can't play it, greyed out with the reason: not signed in to a server with this title, another player is open, its player is missing. The order doesn't depend on what plays; only the tick moves.
- A second line stands only where it says something: the reason, or "Replaces Moss" on a device that has another title open.
- "Also playing" below it names what other devices play, and opens their remote page. Only on the remote page.
- Choosing a device moves what plays there, to the same spot, with its version and tracks. The volume stays each device's own.
- A channel can't be moved, so its page shows a plain name, or only "Also playing".

**A move is one task in the core** (`store/handover.rs`), not tied to a page: it ends properly when the page is left or the phone is locked. Sending a title from its page is the same task without an old device. Only one runs at a time; a newer one calls off the one before and waits for its end. Jellyfin doesn't say who caused a change, so it checks the state it needs instead of trusting any report.

1. **Pause the old one** and wait until the same title on the same server is **paused**; that report has the position. On this phone the player is simply paused. After 4 s without it, or if something else plays there by now, nothing moves and the phone says so.
2. **Send the title** to the new one with position, version and tracks. It's looked up among the new device's servers (§5.2). On another server's copy the version and tracks are left out, because their numbers belong to one server. The answer is that this title plays there near the position sent, within 15 s.
3. **Stop the old one**, but only if it still has that title and is still paused. The session being gone counts as stopped. If it doesn't confirm (§5.3) the phone says so, and the old copy stands under "Also playing".

To this phone there is nothing to wait for in step 2, so the old one is stopped first, and then `play_by_id` plays here from that position. From this phone, the player closes once the new one plays, and the remote page opens.

- **Until step 3** the old device keeps the title, paused. The page says "Moving to Bedroom TV…" with **Cancel**.
- **Cancel** sends `Stop` to the new device, which calls off a waiting title (§4.3, rule 4), and goes back to the old one, still paused. What the new one had open ends too; that was already agreed to by choosing it.
- **If it doesn't start** in time, the same, but without the `Stop` when the new device still has its other title: it refused, and someone may be watching that. "Bedroom TV didn't start it".
- **Where the position ends up:** the new device gets the exact position with the command. The old one's stop then reaches the server after the new one's first report, so the saved position can be a few seconds behind until the next one.
- **In the last tenth** a film counts as watched when one side stops, on every server that is kept in step, as closing it there does today. It still goes on at the right spot.
- **Where it was left** shows on the phone too: once a device is done with a title, the phone asks the title's server how far it got (`remote_ended`), so its page and Home offer to resume there.
- `NowPlaying` tells the phone which server, title and version really play, also after the next episode started. `PlayOrder` gets a start position and tracks.

## 6. Settings and texts

| Where | What |
|---|---|
| Desktop, Settings → Audio & Subtitles, below picture-in-picture | "Remote control", two cards like those: **On** "Your phone can play and control videos here" / **Off** "Nothing can control this computer" |
| TV app, Settings → Playback | The same as a switch |
| Under both, only when a link can't be made | "Remote control doesn't get through to {server}. Its proxy may not allow WebSockets." |
| Desktop and TV, once, when the first link is ready and the device can play | "Your phone can now control CrustyFin here. You can turn this off in Settings." On the desktop it has a Close button and stays until someone presses it, also over a restart; it waits while a video is open, and other messages only cover it for as long as they last (the user's wish, after missing it) |
| Phone | No setting |

The setting belongs to the device, not the profile. It's saved next to `client_device_id` and read before the first link is made.

Every text goes through `tr`/`trf` with French in `fr.rs`; the existing test fails when one is missing. On the phone: "Play on" (*Lire sur*), "This phone" / "This tablet" (*Ce téléphone* / *Cette tablette*), "Replaces {}" (*Remplace {}*), "Also playing" (*Aussi en lecture*), "Playing on {}" (*Lecture sur {}*), "Paused on {}" (*En pause sur {}*), "Moving to {}…" (*Transfert vers {}…*), "Cancel" (*Annuler*), "{} didn't respond" (*{} n'a pas répondu*), "{} didn't start it" (*La lecture n'a pas démarré sur {}*), "Playing in another player" (*Lecture dans un autre lecteur*).

## 7. Privacy and safety

- Everything goes through the person's own Jellyfin server, with the sign-in the app already has. The server is trusted: whoever runs it could forge a command.
- Someone who shares the account can play something on the PC. That is how Jellyfin works, and the reason for the switch and the one-time message.
- Commands sent in another account's name are ignored, an administrator's too. So are those sent with an API key, unless they name this account.
- A command can only do what §4.3 lists. No text, address or path from a message is shown or opened.
- The phone never sends a token to the device or the other way round.

## 8. Phases

Each phase ends with a gate, noted in `docs/remote/gates/`. Nothing is pushed, merged or released without the user.

| Phase | What | Gate |
|---|---|---|
| 0 | The link on Android, with its own protocol list. A small TLS tunnel for the sandbox that passes every byte on and offers HTTP/2 like real proxies, on the allowed ports 8443–8445 in place of `proxy.py`, which drops upgrades | On the emulator, over HTTP and HTTPS, also under `/jf`: the link connects, and the tunnel notes `http/1.1`. An instrumented test drives the link alone, with a token from the plain address, because Jellyfin behind the tunnel can't speak the HTTP/2 that the normal client would pick. Refused: a wrong host name, an untrusted certificate, a redirect to another address (on `/socket`, to be added to `fake_jellyfin.py`). The banned-crates check passes for all three Android targets |
| 1 | Core: messages, link, target, reports, their order, Live TV closing, name and header | Core tests (§9). In the report goldens only the Live TV case changes, and only by `LiveStreamId`, `CanSeek` and the close call, which may come before or after the stop; volume, mute and tracks appear only when set. J13 and J17 again with the real reporter and header, as a normal user, with a converted channel too |
| 2 | Desktop as a device, its setting, the one-time message | From the command line (§9): play with position and tracks, every command, picture-in-picture, a film from the other server, an external player being started, open, and started just before a change of profile, libmpv missing, a sent file that mpv can't open, a sent title while the window is minimised, behind another or showing a dialog, a server restart in the middle of a film, and in the middle of a channel: a dropped link, quitting, signing out, a failing player with its error left on screen |
| 3 | Phone: devices, title page, remote page | Phone emulator against the desktop on the sandbox, also with the PC opened after the phone, and a next episode that loads slowly from the other server. **Screens go to the council first, as pictures.** Then the user's own phone and PC |
| 4 | TV app as a device | TV emulator: play from Home, play while a film is open, commands, leaving the app also while a sent title still loads, a dropped link while the server converts |
| 5 | Switching the device: phone to PC, PC to phone, PC to PC (two test profiles) | Goes on within 2 s of where it was; the resume point on the server is right after the next report; the last tenth as written in §5.4; a device that doesn't answer or can't open the film; Cancel, early and late; a second remote that changes the title on either side during a move; the old device gone before step 3; the phone locked during a move; the phone's small window and lock still work |

**Order: 1, 2, 3, 5, 0, 4.** The phone only sends requests, so it doesn't need the link on Android; the TV app does. Phone and PC can then be used while the TV app is still to come, and phase 4 checks moving to and from it. What was agreed is complete after phase 4. Phase 3 is a good point to try it out.

**Keeping it small.** If something needs a change to how either app plays videos beyond what is written here, stop and ask the user.

## 9. Testing

The rules of `docs/android/PLAN.md` §10 apply: sandbox servers and accounts, a separate data folder, test builds that refuse other addresses.

**Never on the user's home server.** Opening a link posts capabilities and shows a session, so it writes. The last check of phase 3 is the user's own. Tell them first what their server will see: the PC under its new name, remembered tracks, and connection lines in the activity log. Their PC is set to an external player, so sent titles open in the built-in one, which needs libmpv next to the test EXE.

- **Tool:** `tools/test-servers/remote.py` plays the phone's part from the command line: `devices`, `play`, `send`, `watch`. Its `live-tv` repeats the shared-channel cases of J13.
- **Core, without a server:**
  - real recorded messages in, `RemoteAction`s out, with the refusals of §4.3;
  - a small socket server in the test for: capabilities before the socket, silence after a `KeepAlive`, reconnecting, 403 with a good and a refused sign-in (which must reach the store), an answer that isn't 101, changing the server list, a command from a sign-in that was dropped;
  - a slow stop followed by a new start arrives in order; a stop that never ends holds the next one up for 3 s at most, and not when quitting;
  - a channel that is opened and dropped is closed once; a close that got no connection is tried again, one that got no answer isn't;
  - reports with volume, mute and tracks; no `LiveStreamId` in any report, and one `LiveStreams/Close`;
  - a PC name with accents, quotes and commas, and unchanged device ids.
- **Desktop:** rule 1 and the refusals of rule 3; track numbers both ways, with a subtitle file that fails to load. End to end with a separate profile folder, silent, without taking the mouse. Full screen isn't scripted; the user tries it.
- **Android:** the remote page's model with the fake core: the 4 s and 15 s limits, `Stop`, a late answer, going back when the device disagrees, both moves with a device that doesn't answer or plays something else by then.
- **CI:** `ci.yml` only runs for branches named `android/**`. This branch adds itself to that list, for when the user wants it pushed.

## 10. Known limits

- The TV must have CrustyFin on screen. A screensaver ends the link.
- Two CrustyFin windows on one PC share one session, and a command goes to either one (J11).
- "Next" does nothing in the desktop's picture-in-picture or on the last episode, as with the media keys today.
- When two CrustyFins watch the same converted channel, and the close from one arrives but its stop doesn't, Jellyfin closes the channel a second time after a minute and the other one loses the picture.
- Signing out in the second or two while a channel is being opened leaves the tuner on, as today.
- A device that is out of reach when the phone gives up on it can still start the title later.
- When the old device is out of reach at the end of a move, it keeps the title, paused at the old spot. Closing it there later saves that spot over the newer one.
- Turning remote control off and on again while the server takes seconds to answer can leave the PC out of the phone's list until something changes there. Turning it off and on once more helps.
- Someone who chooses a channel on the PC in the same second as a title is sent there may see neither, when the title turns out not to be a video.
- Once the phone is locked, pausing takes an unlock.
- A sent episode that the device hasn't loaded itself may be marked as watched only on the server it played from. Phase 2 checks this; if so, it's written down rather than built.
- On a Mac, a player that can't be tracked (§2.2) isn't noticed, so a sent film starts next to it.
- Volume on a TV that leaves it to the amplifier or HDMI can't be changed from here.
- A PC with its screen off starts playing, but the screen may stay off.

## 11. Later

An arrow pad for the TV app (`MoveUp`… `Select`, `Back`). External mpv through the IPC pipe it already has. Live TV channels, queues and music. Other Jellyfin apps as devices. A notification with controls on the phone.

## 12. What the council changed

**Round 1** (Fable 7.5, Astra 6.7). Android's link offers only HTTP/1.1. A command only touches a video from its own server. The device refuses `Play` itself. A show is sent as the episode to go on with. A real report is the sign that the device reacted. Stop comes before start. Replacing the player on the TV, a 403 that isn't about the sign-in, subtitle files, the PC's name, the one-time message, and which devices are listed are spelled out. Cut: starting channels remotely, a tool that repeats every fact, a test for dragging, a line count per phase.

**Round 2** (Fable 8.5, Astra 7.6). Reports wait for the player to show the effect. The wait between stop and start is only for a stop already asked for. A channel is closed however playing fails to start, never twice (measured), and before signing out. Moving checks for the paused title. Fetching a title doesn't block `Stop`. External players are counted for the device. Episodes are chosen among the device's servers. The PC's name goes only next to a token. The TV's player change leaves the phone alone. The phase 0 gate can be run.

**Round 3** (Fable 9.0 and satisfied, Astra 8.2).

| From | Change |
|---|---|
| Both | A refused sign-in is handed over in a way that works (§4.1) |
| Astra | `Stop` has its own answer (§5.3) |
| Astra | A film that fails on the PC is never reported as playing (§4.4, rule 6) |
| Astra | A channel is closed as soon as its player fails (§4.6) |
| Astra | The page waits for a next episode that is still loading (§5.3). Home finds a PC opened later (§5.1) |
| Astra | Open dialogs, full screen in picture-in-picture, libmpv installed meanwhile, the real name of the settings tab (§4.2, §4.4, §6) |
| Fable | A channel in a player that can't be tracked is left alone (§4.6) |
| Fable | A phone is never a device (§4.1). API keys (§7). Where the ports of phase 0 come from (§8). An instrumented test that phase 4 already covers is gone (§9) |

**Round 4** (Fable 9.2 and satisfied; Astra 8.4, late, see below). Four small corrections: rule 6 covers titles started on the PC too, where phase 0's redirect comes from, API keys, and what Jellyfin does by itself with a converted channel (§4.6, §10), instead of a wait in phase 1 that couldn't have failed.

**The code of phases 1 and 2** (Fable 8.5, 9.2; Helium 8.5, 9.2; both satisfied): in the gate document.

**The phone's screens as pictures** (Fable 7.5, Helium 7.8, neither satisfied before the changes that are now in §5.2–5.4). Both: Pause in the middle, Stop in the menu, the message at the top, the show's poster, no bare monitor as the icon, a button row that wraps, Cancel during a move, a last Stop only for the same title, a move that doesn't depend on the page, no menus where they could do nothing. Fable: bars that ignore a tap, the button last in its row, a fixed order in the list, "Replaces {}", which device the line shows. Helium: the times above the bar, the muted speaker, messages above the line, its edges and sizes.

Where they disagreed: the line has no Pause button (Fable; Helium wanted one), because its state can be 20 s old and it sits right above the tabs. The icon is Spotify's kind (Fable) rather than Cast (Helium), which promises Chromecast. Cancel stops the new device (Fable); Helium's worry about the other film there is met by not doing so when the device merely refused.

**The code of phases 3 and 5** (Fable 8.6, 9.1; Helium 8.2, 8.8; both satisfied): in the gate document.

**The code of phases 0 and 4** (Fable 8.9, 9.3; Helium 8.4, 9.0; both satisfied): in the gate document.

**Astra's late review of revision 4** (8.4), checked against what was built by then:

- Taken over: with "Best quality only", a device that has only another copy was offered and then refused. The phone's page of a title kept the position from before it was watched on a device.
- Already so: the wait for the next episode ends the wait for a report; a title that never started keeps its place on the PC.
- Not taken over: reporting a start on the PC only with its first picture. A file that opens and then shows no picture is rare, and the PC says so on its screen. Treating the spot a film is moved to as chosen by the viewer, so that an intro or the credits there aren't skipped: it matters only to someone who turned on automatic skipping, went back into that part and moves the film just then. Waiting for a half-finished sign-in or theme on the PC before a film starts there.

**Not taken over**
- Off by default for people who update (Astra, round 1). It's the user's choice, listed in §1; the one-time message makes it visible.
- Stopping a slow old worker from sending anything after the 3 s, and reporting again after an uncertain stop (Astra). The next regular report already does that within 5–10 s, as today.
- Tying every button to the exact playback it was pressed for (Astra). Commands take well under a second, and someone who presses Stop as the next episode begins wants that one stopped too.
- No report for a command that changed nothing (Astra). Fable asked for it: without it, "next" on the last episode would claim that the device didn't react.
- Leaving out the watched marks when a film is moved in its last tenth (Astra). Closing it there does the same today.
- Reporting how a channel is really sent (Astra, round 3). It was measured with the `DirectPlay` that our reports name today: a converted channel closes just as well, alone and shared.
- Announcing a stop on Android before the next title is shown (Astra, round 3). The stop is asked for within milliseconds, and the next title's first report needs a picture first.
- Making a sign-out wait for a channel that is still being opened (Astra, round 3). It's as today, and listed in §10.

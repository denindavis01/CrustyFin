# Plan: choosing a lower, server-converted quality

Branch `feat/playback-quality`. Revision 3, 2026-12-28: the plan after two council rounds and trials against a local Jellyfin 12.4 (section 3), corrected to what was built.

## 1. Goal and rules

The viewer can pick a lower quality for a video. The Jellyfin server then sends a converted stream instead of the file. Suggested in [#19](https://github.com/denindavis01/CrustyFin/issues/19#issuecomment-8151034613). It helps slow computers and connections, and is not a cure for the judder in #19.

1. **The original file stays the default.** Someone who never touches the setting sees no change: on the desktop the same address, the same mpv options, and no `PlaybackInfo` request (except the one that exists today for a sound file next to the video). Nobody gets a limit they didn't choose, a new profile included.
2. **A quality choice never costs the video.** If the server doesn't convert, or stops halfway, the original plays from the same place and the viewer is told. No error page, no black screen, and nothing is marked watched that wasn't.
3. Reports say what is true: `PlayMethod`, `PlaySessionId`, tracks.
4. The server stops converting when playback stops, the quality changes, the question is overtaken or the app closes.
5. The user's home server is never written to and never converts anything for a test.

Decided by the user: the choice appears in Settings *and* in the player; Android gets it too; it ships in 1.0.1.

## 2. What the viewer sees

Levels: **Original**, 40, 20, 10, 5 and 3 Mbit/s: what the server aims for, not a promise. Jellyfin picks the picture size to suit, so the menu names no size; the info panel shows the real one.

- **Player:** a QUALITY section in the "Audio & Playback" menu (Android: a Quality tab in the player's card). Levels at or above the file's bitrate are left out, since they would play the original; with an unknown bitrate all are there. A choice lasts until the player closes, next episodes included, "Original" as a choice too. It doesn't change the default.
- **Settings:** "Video quality" on the Audio & Subtitles page (Android: Playback), per profile on this device. It says that lower qualities make the server convert. The selector stays usable as long as one server may convert, and names the servers that don't for this account.
- **Account that may not convert:** the player's levels are greyed with "This server doesn't let your account convert video". Greyed, not hidden, so that the feature doesn't seem to be missing.
- **Being told:** a toast, only when a limit was asked for and the original plays instead. An account that may not convert is told at the start of a video once per server and run of the app, not with every film, and each time when a level is picked.
- **Info panel:** the method reads "Converted by the server, up to 10 Mbit/s". On a converted stream every value (container, codec, size, HDR, bitrate, sound) comes from the stream; where mpv doesn't know one it shows "—", never the file's value. The file's size and path are labelled as the original's.

| What | Behaviour |
|---|---|
| Picture-in-picture | keeps the stream it has, or gets the one being asked for; no menu there |
| Next episode, "Up next" | the player's choice, else the default; its own bitrate and server decide anew |
| Title sent from a phone | this computer's default; the remote's sound and subtitle buttons work on converted streams, a few seconds slower when they need a new stream |
| Live TV, music, "Copy stream URL" | unchanged |
| External players | always the original. Their menus can't ask the server for another track, and some can't be followed, so nothing would tell the server to stop. Settings says so |
| Downloads | the app has none |

## 3. What the server and mpv do

Tried on 2026-12-28 against the sandbox (`tools/test-servers/sandbox.py`, a real Jellyfin 12.4) with a throwaway account, and read in the sources.

- **An account that may not convert gets no refusal.** With `Policy.EnableVideoPlaybackTranscoding` off, `PlaybackInfo` still says `SupportsTranscoding: true` and gives an address. The playlist claims the asked bitrate (`BANDWIDTH=1000000`), but `EncodingHelper` forces the picture to be *copied*: the full-size video arrives, HEVC included. Status 200 throughout. Only the policy tells. No address is given only when video, sound *and* remuxing are all off.
- The limit counts against the file's whole bitrate (40 Mbit/s is assumed when unknown). Above it, the picture is copied if its codec fits and its own bitrate is under the target, otherwise converted and made smaller.
- An HLS conversion holds one sound track and no image subtitles. Text subtitles come as separate files, others are drawn into the picture.
- The address names no start position. mpv fetches the first segment, then seeks: 2.5 s to a picture at 5:00 of a 10 minute 1080p file.
- **Segments that fail are skipped, not reported.** With every segment after the second refused, mpv was at `eof-reached` after 6 of 599 seconds. Its position can't be trusted then: started at 60 s of 300 it reported 300. With all refused it reads the playlist as a list of files.
- An account's sign-in goes to mpv as a header, which it sends with every request of a stream, to wherever the server's playlists lead. That is so today for direct play, Live TV and sound files, and the address comes from the server that issued the sign-in. The app's own check doesn't follow a playlist to another server.
- Jellyfin ended a conversion nobody fetched from, as in a long pause, although progress was reported. (The council read the sources differently on whether reports should prevent that.) It makes no difference to the viewer: the next segment request starts it again.
- HDR becomes SDR in H.264. How good that looks depends on tone mapping being set up on the server; the app can't tell. The README says so.

## 4. Design

### 4.1 Shared core (`crates/crustyfin-core`)

`playback.rs`:

- `StreamRequest.max_bitrate: Option<u32>`. `None` gives today's body. `Some` sets `MaxStreamingBitrate` in the device profile.
- `desktop_profile()` for limited requests: any file plays directly; the conversion is HLS/ts, H.264, AAC, may copy AC-3 and E-AC-3, up to 6 channels; srt, subrip, vtt, webvtt, ass and ssa come separately.

`quality.rs`:

- `QUALITY_LEVELS`, their names, and which of them make sense for a file.
- `limited_stream(jf, sign-in, item, request, profile, player_agent, patience) -> Result<LimitedStream, KeepOriginal>`: the one way to a limited stream, for both apps. Jellyfin tells conversions apart by the `User-Agent` among others, so the check asks under the player's.
  1. The account's policy (`/Users/Me`, read now, so a permission changed since sign-in counts) and `PlaybackInfo`, together. Conversion not allowed: `KeepOriginal::NotAllowed`, and the address isn't touched, so the server starts nothing. The policy can't be read: `Refused`.
  2. `choose_stream`. `DirectPlay`: `KeepOriginal::WithinLimit`, nothing to tell. An error, no address, another source than the one asked for, or no session id: `Refused`.
  3. **Check:** the playlist, its variant and the first bytes of the segment the player loads first: the first one for mpv, the one at the resume position for ExoPlayer (`start_secs`). Links are resolved against their parent, must stay on this server and lose their token; sizes are capped. This catches a server whose ffmpeg doesn't work. It is no proof for the rest of the film: 4.2 covers that.
  4. All within `patience`: 20 s, or 8 s for a title a phone sent, whose sender gives up after 15. `TooSlow` otherwise.
- `Conversion`: a guard like `ChannelHold`, made as soon as the session id is known and part of `LimitedStream`. Dropped, it ends the conversion; `hand_over()` when a reporter takes it. So a closed player, an overtaken question and a cancelled task all end it without a rule of their own.
- A file known to be within the limit, or a limit of `None`, is never asked about; the caller finds out with `limit_for(bitrate, limit)`.

Elsewhere:

- `can_convert: Option<bool>` next to `is_admin` in the member data, only to grey out menus. The policy's field is an `Option`: a server that leaves it out counts as "maybe".
- `UserMediaPreferences.max_bitrate`, `serde(default)`; a value that isn't a level counts as Original. **It is left out of the global copy** that `cache.rs` writes for profiles without preferences of their own. No release has ever put one there, so reading needs no rule.
- `reporter.rs`: `Rebind` after a stop ends the new conversion and changes nothing. Ending the old one doesn't hold up later reports. A sound file streamed under a `DirectPlay` report is ended on `rebind` too.

### 4.2 Desktop: a new stream is a new player, in the same playback

"Next episode" already ends one mpv and starts another in the same view. Changing the stream does the same for the same title:

- **Kept:** the view with its menus, episode list, fullscreen and last picture; the reporter, so the server sees one playback, not a stop and a start (each start counts as a play).
- **Carried over:** position, pause, speed, volume, mute. The new request gets `initial_paused` and `initial_speed` next to the existing `initial_volume` and `initial_muted`.
- **Fixed for a player's life:** its address, method, limit, track map and end flag. A late event of an old stream can't touch the new one.

Revision 1 loaded the new stream into the running mpv (`loadfile … replace`). That works, but round 1 showed the price: a reset list for some ten fields, telling old events from new ones, swapping the track map under four readers, all inside `inbuilt_player.rs`, which `feat/linux-gl-renderer` rewrites by 2,300 lines. "Next episode" is proven, and costs a few hundred milliseconds more per change, with the last picture on screen.

**`InbuiltPlaybackSession`** gains `asked: AskedStream`, shared by all its clones: what is being asked for, a count that outdates earlier questions, and the quality picked in the player. Its `stream_url` and `stream_method_label` go: they and the track map come from `player.stream()`, a `StreamInfo`.

**Start.** The request carries the whole original, as today, plus an optional `limited` question. The player's thread settles it once, before the first load, where it settles `AudioFile` now:
- a stream: it replaces the address and tracks, `StreamInfo` is set, and `rebind` is sent to the reporter *before* the load. Reports only begin once a file is loaded.
- `KeepOriginal`: the request goes on unchanged, the sound file's own question included.

Waiting for either question ends at once when the player is shut down: `shutdown()` signals the wait, so closing never hangs on a slow server. (Today's sound-file question gets that too.)

**Change while playing** (`src/ui/stream_change.rs`). `change_stream` counts up, asks in the background while the old stream plays on, and then (a track picked meanwhile has it ask again, for a stream with that track):
- count moved on, or the playback stopped: the answer is dropped, and its guard ends the conversion;
- otherwise whoever holds the playback *now*, the player view or picture-in-picture, gets the new session: shut the old player down, so that no late request of its starts the old conversion again, `rebind`, start the new one from the old one's last position. The spinner shows over the last picture until the first new frame;
- `KeepOriginal` and a lower quality was asked for: the current stream goes on, with a toast that says so. If the current one is converted and can't show what was asked (a track), the original takes over.

**Breaking off** (`src/backend/lower_quality.rs`). On a converted stream only, `Watch` sets `broke_off` instead of `eof_reached` or `error` when mpv fails, when it ends early, or after 30 s without progress while not paused, loading included. Buffering further counts as progress, and waking the computer from sleep starts the 30 s again. Early means more than 10 s, or a tenth of a short clip, before the known runtime, by the lesser of the position and what was loaded, because mpv's position jumps to the end. The view and picture-in-picture answer `broke_off` with the original from the last place that was really shown. Each converted player can break off once, so a viewer who picks a lower quality again is covered again. Since `eof_reached` and `error` were never set, nothing is marked watched, no next episode starts and no error shows. A viewer at the real end is not affected. The new renderer's own failure isn't the server's, and keeps its own message. Converted streams run with `keep-open-pause=no`: an early end would otherwise pause mpv, and the original would take that over.

### 4.3 Tracks on a converted stream

- The menus list the *server's* tracks of the file.
- The stream's `TrackMap` holds its one sound track under the server's number, the subtitle files added so far, and the drawn subtitle. `Heard::from`, the remote and the info panel read it as they do today.
- One pure function decides what wanted subtitles need: nothing, hide, add a file, or a new stream. The menus, `V` and `media_controls` (the remote, also in picture-in-picture) all go through it.
  - Text subtitles: added when chosen, by `mpv_command_async("sub-add")`, which mpv runs beside playback and drops when it ends. The server may need a while to extract one from a big file. It is added unselected and shown on arrival only if it is still the one wanted.
  - Image subtitles: a new stream with them drawn in; another to switch them off.
  - Another sound track: a new stream. The server joins a dub stored as its own file.
- Styled subtitles loaded apart lose fonts attached to the file. Accepted.

### 4.4 Ending the conversion

Before the hand-over the guard ends it. Afterwards the reporter does: `rebind` to another stream, or the stop report, also the blocking one when the app closes. After a crash the server ends it when nobody fetches segments.

### 4.5 Android

The same `limited_stream` with the device's own profile.

- `LibraryStore::open` and `Playback::ask_again` take the limit; when they get `KeepOriginal` they ask again without one, which is today's path, with the conversions a device needs for files it can't decode. `Playback` gets `set_quality(level, position)` and remembers whether its stream is limited by *choice*. `play_next` carries the player's choice.
- An answer that comes after the playback was stopped isn't taken over; its guard ends the conversion.
- `PlayerModel`: on a stream limited by choice, an error, an early end or 30 s of waiting on screen without progress asks once without the limit and goes on from there. Only then do today's error pages apply. If that can't be had either, the player offers to retry.
- Kotlin: the Quality tab, the Settings row, the same texts.
- No emulators may be used for this work: covered by core tests, JVM tests and a build, then by the user's phone. The PR says so.

## 5. Steps

1. Done: the trials in section 3.
2. Done: core, with tests.
3. Done: fake server with a `PlaybackInfo` that obeys limit and policy with a new session id each time, a small HLS stream, conversions counted as running or ended, faults (`not_allowed`, `no_url`, `segments_refused`, `segments_stop`, `slow`).
4. Done: desktop player, menu, info panel, settings.
5. Done: Android.
6. Done: texts in French, Portuguese and Ukrainian; README; CHANGELOG under [Unreleased].
7. Done: main merged (`feat/linux-gl-renderer` included), and tested again. Left: council on the finished code, PR.

## 6. Tests

Only behaviour that would hurt a viewer if it broke:

- Without a limit: the request body is as before, and the fake server's log shows no `PlaybackInfo` from the desktop.
- `limited_stream`: within the limit, not allowed (no segment fetched), no address, wrong source, refused segment, too slow. None leaves a conversion running.
- An unused or late answer ends its conversion; `rebind` after stop does too.
- A limit saved in one profile doesn't reach a new one.
- An early end, an error and a stall break off; a real end doesn't; the original is never judged.
- What a wanted track needs, and the track numbers reported on a converted stream, drawn subtitles included.
- Android: a limited stream that fails goes on as the original; the player's choice reaches the next episode.

By hand on the hidden desktop with real mpv against the fake server and the sandbox: start, resume, seek, pause, change up and down, two changes in a row, picture-in-picture during a change, sound track, text and image subtitles, next episode, breaking off, closing while asking.

## 7. Left out

Different defaults at home and away, automatic quality, HEVC or AV1 conversions, quality for external players, changing another device's quality from the remote.

# Plan: choosing a lower, server-converted quality

Branch `feat/playback-quality`, based on main at 182ed9f. Revision 1, 2026-12-28. Nothing is built yet.

## 1. Goal and rules

The viewer can pick a lower quality for a video. The Jellyfin server then sends a converted stream instead of the file. Suggested in [#19](https://github.com/denindavis01/CrustyFin/issues/19#issuecomment-8151034613). It helps slow computers and connections, and is not a cure for the judder in #19.

1. **The original file stays the default.** Someone who never touches the setting sees no change: on the desktop the same address, the same mpv options, and no `PlaybackInfo` request (except the one that exists today for a sound file next to the video).
2. **A quality choice never costs the video.** If the server doesn't convert, the original plays and the viewer is told once. No error page, no black screen.
3. Reports say what is true: `PlayMethod`, `PlaySessionId`, tracks.
4. The server stops converting when playback stops, the quality changes or the app closes.
5. The user's home server is never written to and never converts anything for a test.

Two choices are the user's. This plan assumes the recommended answer to each, and is written so that the other answer only removes a part:

- **Where the choice appears:** a default in Settings *and* a choice in the player.
- **Android:** included, as the last step.

## 2. What the viewer sees

Levels: **Original**, 40, 20, 10, 5 and 3 Mbit/s, the most the stream may use. Jellyfin picks the picture size from the limit, so no size is promised in the menu; the info panel shows the real one.

- **Player (desktop):** a QUALITY section in the "Audio & Playback" menu. Levels at or above the file's own bitrate are left out, since they would play the original. A choice there lasts until the player closes, next episodes included. It doesn't change the default.
- **Settings (desktop):** "Video quality" on the Audio & Subtitles page, saved per profile on this device. It says that lower qualities make the server convert, and names the servers that don't allow it for this account.
- **Account that may not convert:** the levels show greyed with "This server doesn't let your account convert video". Greyed, not hidden, so that the feature doesn't seem to be missing.
- **Info panel:** the method reads "Converted by the server, up to 10 Mbit/s". Size, codec and bitrate come from the stream only; where mpv doesn't know one it shows "—" and never the file's value. The file's size and path are labelled as the original's.

| What | Behaviour |
|---|---|
| Picture-in-picture | keeps the stream it has; no menu there |
| Next episode, "Up next" | the level chosen in the player, else the default |
| Title sent from a phone | this computer's default; the remote's sound and subtitle buttons work on converted streams too |
| Live TV, music, "Copy stream URL" | unchanged |
| External players | always the original. Their own menus can't ask the server for another track, and some can't be followed, so nothing would tell the server to stop. Settings says so |
| Downloads | the app has none |

## 3. What the server does (Jellyfin source, read 2026-12-28)

- The permission is `Policy.EnableVideoPlaybackTranscoding` on the user, on by default. The app already reads `Policy.IsAdministrator` from the same answer (`jellyfin.rs` `JellyfinUserPolicy`, `library/staged.rs`).
- **`SupportsTranscoding` and `TranscodingUrl` don't show it.** `MediaInfoHelper.SetDeviceSpecificData` clears `SupportsTranscoding` only when video transcoding, audio transcoding *and* remuxing are all off. With just video off, the server hands out an address, and `TranscodeManager.StartFfMpeg` refuses when the first segment is fetched.
- ffmpeg's HLS reader skips a segment it can't open and tries the next. mpv could then walk through a whole film of refusals, or reach the "end" and count it as watched. To be confirmed in step 1.
- A limit counts against the file's whole bitrate (40 Mbit/s is assumed when unknown). Above it, the picture is copied only if its own bitrate is under the target, otherwise converted, and made smaller to suit.
- An HLS conversion holds one sound track and no image subtitles. Text subtitles come as separate files, others are drawn into the picture.
- HDR becomes SDR in H.264. How good that looks depends on tone mapping being set up on the server; the app can't tell. The README says so.

## 4. Design

### 4.1 Shared core (`crates/crustyfin-core`)

- `playback.rs`: `QUALITY_LEVELS` and `StreamRequest.max_bitrate: Option<u32>`. `None` gives today's body byte for byte (the goldens prove it). `Some` sets `MaxStreamingBitrate`.
- A desktop profile for a limited request: any file plays directly; the conversion is HLS/ts with H.264 and AAC, may copy AC-3 and E-AC-3, up to 6 channels; subtitles in srt, vtt and ass come separately. H.264 only: every computer decodes it.
- `JellyfinService::limited_stream(...)`: the one way to get a limited stream. In order:
  1. File bitrate known and within the limit: original, without asking.
  2. The account is known not to convert: original, reason `NotAllowed`, without asking.
  3. `PlaybackInfo`, read with `choose_stream`. No address or an `ErrorCode`: original, reason `Refused`.
  4. **Check:** fetch the playlist and its first segment, up to its first bytes. An HTTP error, or nothing in 30 s: end the conversion and play the original, reason `Refused`. mpv asks for the same segment next, so the work isn't wasted.

  It returns the stream, or the original with a reason to show.
- `can_convert: Option<bool>` next to `is_admin` in the member data, from the policy. Unknown counts as "maybe": it goes through steps 3 and 4. A permission changed since sign-in is caught by them too.
- `UserMediaPreferences.max_bitrate: Option<u32>`, `serde(default)`. A value that isn't a level counts as Original.

### 4.2 Desktop: the running player loads another stream

mpv keeps running and is told to load another address (`loadfile … replace`) from a position. Volume, mute, speed, pause and subtitle style are mpv's own state and stay. The `Arc<InbuiltMpvPlayer>` stays the same, so the player view, picture-in-picture, the remote and the system's media controls need no hand-over. The alternative, a new player for each change, would need all of that carried over by hand in two views.

New file `src/backend/stream_choice.rs` holds a `StreamChoice` per playback: the level, the tracks by the server's numbers, how the stream is made, its `TrackMap`, and what is needed to ask again. `inbuilt_player.rs` gets only:

- `PlayerCmd::Load { url, start, audio, subtitle, files }`: sets `start`, `aid`, `sid`, resets `file_loaded` and the added files, and loads. The last picture stays up meanwhile.
- An error, or an end well before the end (more than 30 s and 2 %), on a converted stream: load the original once from the last known position and say so. It never counts as watched.

**Start:** as with `AudioFile::ask` today, the question runs on the player's thread before the first load, behind the usual loading screen.
**Change while playing:** the question runs in the background and the old stream plays on. Only an answer that works is loaded, at the position of that moment. A second change while one is asked for replaces it: the older answer is dropped and its conversion ended.

### 4.3 Tracks

- On a converted stream the menus list the *server's* tracks of the file, not mpv's.
- Text subtitles: loaded separately when chosen, by `sub-add` without blocking the player's thread. Not all at once: the server has to read the whole file to extract each.
- Image subtitles, and anything the server can only draw: a new stream with them drawn in, and another when they are switched off (`V` too).
- Another sound track: a new stream. A dub stored as its own file is joined by the server.
- `TrackMap` gains the drawn subtitle, so that reports name it.
- The remote's and keyboard's track commands go through `StreamChoice` as the menus do.

### 4.4 Reports and ending the conversion

- `PlaybackSessionReporter::rebind` exists, is used by Android and ends the old conversion when the session changes. It is called before the new stream loads, so a stop right after names the right session.
- Going from the original with a separately streamed sound file: that stream is a conversion under a `DirectPlay` report. `rebind` must end it too.
- Closed while the server is still being asked: the conversion found is ended at once.
- The app closing uses the existing blocking stop. After a crash the server ends the conversion itself when nothing asks for segments.
- Reports keep going every 5 s while paused, which keeps the conversion alive.

### 4.5 Android

- `LibraryStore::open` and `Playback::ask_again` pass the limit and use `limited_stream`. `Playback` gets `set_quality(level, position)`. When the limited stream isn't given, they ask again without a limit, which is today's path, conversions for files the device can't decode included.
- Kotlin: a Quality tab in the player's existing card, a row in Settings → Playback, the same texts.
- "Original" means what it means today.
- No emulators may be used for this work, so it is covered by core tests, JVM tests and a build, then by the user's phone. This is said plainly in the PR.

## 5. Steps

1. **Try the unknowns** against the local sandbox (`tools/test-servers/sandbox.py`, a real Jellyfin 12.4 with test clips, not the home server): what fetching a segment answers with the permission off, what mpv does with refused segments, seeking and resuming in the HLS stream, `loadfile replace` with `start`.
2. Core, with tests.
3. Fake server: `PlaybackInfo` that obeys limits and permissions, a small HLS stream, conversions it counts as running or ended, faults (`no_url`, `segments_refused`, `segments_stop`).
4. Desktop player, menu, info panel, settings.
5. Android.
6. Texts in French, Portuguese and Ukrainian; README; CHANGELOG under a new [Unreleased].
7. Release build copied to `D:\Projects\CrustyFin\CrustyFin-quality.exe`.

`feat/linux-gl-renderer` rewrites much of `inbuilt_player.rs`, so edits there stay small and main is merged in once it lands.

## 6. Tests

Only behaviour that would hurt a viewer if it broke:

- Original: the request is as before and the fake server's log has no `PlaybackInfo`.
- A file within the limit isn't asked about.
- Permission off: nothing is asked, the original plays. Unknown permission with refused segments, and no address: the original plays, with the reason.
- Two servers, one of which doesn't convert, with a saved default: each does its own thing.
- Quality change: old conversion ended, new session and `Transcode` reported, position and tracks kept; the same back to Original.
- Closed while asking: no conversion left running.
- Segments that stop halfway: the original goes on from there, and the title isn't marked watched.
- Track numbers on a converted stream, drawn subtitles included.

By hand on the hidden desktop with real mpv: start, seek, pause, change up and down, picture-in-picture, sound track, text and image subtitles, next episode, closing.

## 7. Left out

Different defaults at home and away, automatic quality, HEVC or AV1 conversions, quality for external players, changing another device's quality from the remote.

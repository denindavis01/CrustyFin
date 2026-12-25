# Phase 3 gate: play

Run on 2026-12-22 on Windows 11, against sandbox A and sandbox B (`/jf`), each behind a proxy that logs requests. The home server was not contacted.

**Result: passed on emulators, and on the user's phone on 2026-12-23** (see "On the phone").

## Tests

| Item | Result |
|---|---|
| `cargo test --workspace --locked` | desktop 127 passed, 1 ignored; core 158; FFI 3 |
| `cargo test -p crustyfin-core --locked` | 158 passed |
| Desktop reporter goldens (`playback_reports.json`) | unchanged |
| Clippy | no errors |
| Unit tests against a fake core and player | 37 passed (12 view models, 6 device capabilities, 19 player) |
| Device tests, TV, API 36 with 16 KB pages | 20 of 20 |
| Device tests, TV, API 25 (32-bit) | 20 of 20, three times in a row; one failure in an earlier run, right after the emulator booted |
| Android lint | no errors |
| Forbidden crates in `crustyfin-ffi` (arm64, armv7, x86_64) | none |
| 16 KB check, minified x86_64 and arm64 APKs | passed |
| Test server tools | 9 passed |

## On the emulators

TV with Android 16, unless noted.

| Gate item | Result |
|---|---|
| H.264/AAC | DirectPlay with the server's `PlaySessionId`; no token in any URL |
| H.264 with DTS or AC3 | Transcode, video copied, sound to AAC |
| HEVC Main10 | Transcode, because the emulator's decoder is 8-bit |
| Subtitles | SRT, ASS and PGS show without a reload |
| Burned-in subtitles | position kept, old encoding deleted; switching back returns to DirectPlay |
| Sound switch | no reload; the reported index changes |
| Stopping a transcode | no ffmpeg left, 0 files left |
| Home | reports paused; returning resumes |
| Home while loading | nothing reported |
| Back while loading | nothing reported, encoding deleted (96 files to 0) |
| Resume | at 5:00 on the 10-minute clip; "Play from the start" at 0:00 |
| Up Next | counts down and plays the next episode, also into the next season |
| Segments | skip, automatic skip and "Watch it" work |
| Failover | the copy on B plays from a clean `/jf` URL and reports to B |
| Version picked by hand | not replaced by another copy |
| Connection lost during a video | a message; "Try again" goes on at the same place |
| Subtitle file missing | a message; the video goes on |
| Media keys, system media controls, seek pictures | work |
| Phone, Android 16 | taps, dragging, double taps, track panel; process death returns to the title with the right progress |
| Android 7.1, 32-bit | direct, converted, all three subtitle kinds, sound switch, seek, Home, Up Next; 81 MB after five videos |
| Minified build | plays, converts and shows subtitles on the phone and on Android 7.1; plays and converts with 16 KB pages |

## Found and fixed

- **Shared core:** a card in Continue Watching couldn't be played a second time, because the refreshed cards had lost their server.
- **Failover never happened** for a title opened from Home: the version chosen for the user counted as their own choice.
- **Subtitle files that fail** were retried forever, with no message.
- **Focus** was lost between Play and Pause, and got stuck when the track panel closed.
- **Subtitles** were hidden behind the controls.
- **Back needed two presses** on Android 12 and older when the controls were open. The first fix counted one press twice on Android 13 and newer. The tests now press the real key and cover both.

## Known limits

- When a server has just gone down and the app doesn't know yet, the first Play shows "Can't reach the server". "Try again" plays the other copy.
- Copies on different servers keep their own progress.
- Up Next isn't offered on videos shorter than two minutes, as on the desktop.

## On the phone

Run on 2026-12-23 with the minified `sandbox` build (arm64, 0.9.7, commit `bcce4f9`) on a Snapdragon 8 Gen 3 phone with Android 17, which is newer than any emulator used here. It reached sandbox A through `adb reverse` and the logging proxy (18096).

| Item | Result |
|---|---|
| HEVC Main10, 1080p | DirectPlay, decoded by `c2.qti.hevc.decoder` (hardware), nothing converted |
| H.264 with DTS 5.1, 9 minutes | Transcode: only the sound is converted, the video is passed through to `c2.qti.avc.decoder` |
| HEVC with DTS 5.1 | the same, with the HEVC video passed through |
| ASS subtitles, chosen in the track panel | shown, still DirectPlay |
| Seek bar in the converted video | a tap at 60 % goes to 358 s and plays on |
| Double tap right and left | 10 s ahead and back |
| Home button and return | pauses, then plays on |
| Leaving the player | the server shows nothing playing |
| Sign-in with a password, Home, Library, details | work |
| Crashes and playback errors in the log | none |

## Not run

1. **Sound and HDR on the phone.** The phone was silent during the check, and there is no HDR test clip.
2. **A real TV.** There is none to test on.

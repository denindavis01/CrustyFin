# Phase 3 gate: play

Run on 2026-12-22 on Windows 11, against sandbox A and sandbox B (`/jf`), each behind a proxy that logs requests. The home server was not contacted.

**Result: passed on emulators. The check on the user's phone is open**, so the phase isn't closed (see "Not run").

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

## Not run

1. **The user's phone:** HEVC DirectPlay in hardware, and one transcode, over `adb reverse tcp:8097 tcp:8097`. Needs the user. No emulator can show hardware HEVC, HDR or real sound output.
2. **A real TV.** There is none to test on.
3. **GitHub**, as in Phase 2.
4. **macOS and Linux**, as in Phase 1.

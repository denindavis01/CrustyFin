# The 0.9.7 features on Android

Checked on 2026-12-22 on Windows 11, with emulators, the two sandbox servers and a fake server for the desktop app. The home server was not contacted.

| Check | Result |
|---|---|
| Rust tests (`cargo test --workspace --lib --bins --locked`) | desktop 129, core 184, FFI 4 passed |
| Kotlin unit tests | passed |
| Android lint | no errors |
| Device tests (`FocusTest`, `PlayerTest`), 23 | passed on the Android 16 and the Android 7.1 TV emulator |
| TV and phone emulator, by eye | credits, cast, a person with and without picture and biography, card size, language |
| French | home, library, details, person, search, settings, sign-in, player with skip button and track list |
| Shrunken build (`sandbox`) on the phone emulator | keeps the sign-in of an older build; a person, French and HEVC with DTS work |
| arm64 and armv7 release build | builds; 16 KB pages pass |
| Combining libraries | "Kids Movies" on the second server joins "Movies"; without the switch it has its own tab |
| Best quality only | the same file on two servers keeps both copies, as on the desktop |
| Desktop app against the released 0.9.7 | home, details, a person, search and settings in English and French: the same, except for the random spotlight and the clock in "Ends at" |
| Desktop skip button in French | "Passer le générique" |

**Two device tests were unreliable, and the fault was in the tests:**
- `theMiddleButtonPausesAndShowsTheControls` allowed 5 seconds for controls that go after 4.3 on the test's clock. The emulator needs 4.9 to 5.3 real seconds for that.
- `theNextEpisodeIsOfferedAndRefused` took the offer away before it pressed the button, so the player could remove the button first.

**Not explained:** on Android 7.1 the second test also failed twice because "Play now" didn't get the focus within 5 seconds. It didn't happen again in more than 40 runs, with the PC busy, after idling, in touch mode and after a fresh start. The test now says where the focus was if it does.

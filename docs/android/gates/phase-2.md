# Phase 2 gate: browse

Run on 2026-12-22 on Windows 11, against sandbox A, sandbox B (`/jf`) and the fake servers. The home server was not contacted.

**Result: passed on emulators.** GitHub and a real phone followed on 2026-12-23. Nothing has run on a real TV (see "Not run").

## Tests

| Item | Result |
|---|---|
| `cargo test --workspace --locked` | desktop 127 passed, 1 ignored; core 133; FFI 2 |
| `cargo test -p crustyfin-core --locked` | 133 passed |
| View model tests against a fake core | 12 passed |
| Compose focus tests, TV, API 36 | 10 of 10, on the final build |
| Compose focus tests, TV, API 25 (32-bit) | 10 of 10, before the last change to `Picture` (the missing-artwork icon) |
| Deliberate breaks | 4 of 4 caught by the focus tests, 4 of 5 by the view model tests; the fifth showed a check that did nothing, now removed |
| Android lint | no errors |
| Forbidden crates in `crustyfin-ffi` (arm64, armv7, x86_64) | none |
| 16 KB check, debug and sandbox APKs | passed |
| Test server tools | 9 passed |

## On the emulators

| Gate item | Result |
|---|---|
| Password sign-in | works on the `/jf` server; a wrong password gives a clear message |
| Quick Connect | works on both sandboxes with the remote alone, and on Android 7.1 |
| Merged library (two fake servers, 6,250 titles) | artwork shows; no YouTube titles on Home; details show one server, then both versions |
| Search | says "Still loading", then finds item 4321 |
| Offline server | its titles stay, with a message and "Offline" in Settings |
| Recovery | 2.6 s after the server returned (limit 15 s) |
| Second server answers 401 | its titles go, and the app asks for a new sign-in |
| Main server expires on page 2 | sign-in screen; signing in brings everything back |
| Late 401 after an account switch, and a stale plan | rejected (core tests) |
| Offline copy of a shared title | the online copy is selected (core test) |
| Process death (`am kill`) | new PID, same details page and season |
| TV focus rules | hold on every screen |
| Isolation | 140 redirected pictures refused, the outside counter stayed at 0, no token in any URL |

## Scale

Minified build, phone emulator, final code.

| | Two servers | One server | Limit |
|---|---|---|---|
| First Home row | 1.03–1.29 s | not measured | 3 s |
| Peak memory | 308–325 MB | 227 MB | 350 MB |
| Steady memory | 217–227 MB | 211–222 MB | 250 MB |

The lazy fallback isn't needed.

## Found and fixed

- The app crashed at start on Android 7.1: UniFFI called a method that needs Android 9. `java_8_compatible` avoids it, and lint now covers generated code.
- Text fields trapped the TV remote's arrows.
- Removing a title sent the focus somewhere else.
- Pictures that failed during an outage stayed blank after the server returned.

## Not run

1. **GitHub.** `ci.yml` and the build in `android.yml` passed on 2026-12-23 ([run](https://github.com/denindavis01/CrustyFin/actions/runs/51316328642)), so the gate's "CI is green" item is closed. `release.yml` and the signed build have not run there.
2. **A real TV.** There is none to test on. The user's phone was checked at the Phase 3 gate.
3. ~~**macOS and Linux.**~~ Passed on 2026-12-23, see Phase 1.

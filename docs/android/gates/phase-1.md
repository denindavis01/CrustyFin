# Phase 1 gate: `crustyfin-core` extracted, desktop unchanged

Run on 2026-12-22 on Windows 11. The home server was not contacted.

**Result: passed on Windows, and on macOS and Linux on 2026-12-23** ([run](https://github.com/denindavis01/CrustyFin/actions/runs/51316328642), on commit `bcce4f9`).

## Tests

| Item | Result |
|---|---|
| Desktop, before the change | 230 passed, 1 ignored |
| `cargo test --workspace --locked` | desktop 130 passed, 1 ignored; core 120 passed |
| `cargo test -p crustyfin-core --locked` | 120 passed |
| Baseline test names (`phase-1-baseline.txt`) | all 231 still exist; the ignored one is still ignored |
| Merge, search, track and catalog goldens | match; recorded from the functions before they moved |
| Old function bodies against the new ones | same on 12 merges, 252 track choices and 8 searches |
| Error text with typed status | same as recorded before the change |
| Staged loaders against the desktop loader | same lists, same errors, same requests |
| Host policy | a refused address is never contacted; redirects stay under the server's base path |

## Dependencies

| Item | Result |
|---|---|
| Crates and features in the desktop app, against `baseline/` | same on Windows, macOS and Linux, plus `crustyfin-core` |
| `gpui` or `windows` crates in the core on Windows | none |
| `aws-lc-*`, `native-tls`, `openssl` on the four Android targets | none |
| `cargo ndk -t arm64-v8a -P 25 build -p crustyfin-core` | builds, in the dev and `android-release` profiles |

Adding the Android dependencies had moved six desktop crates to a newer `windows-sys`. The lockfile entries were put back by hand.

## Status sites

`HTTP {` in `jellyfin.rs` outside a one-line `status_error` call:

- `:621` is `describe_net_error`, which describes a `reqwest` error.
- `:3242`, `:3306`, `:3380` and `:3427` are the message lines of multi-line `status_error` calls, checked by hand.

## Desktop smoke test

The build from before Phase 1 and the final new one each ran the same clicks on a throwaway profile against the fake server: home, Movies, details, mark watched, favourite, play in the inbuilt player, pause, resume, seek, stop, back to home.

- The screens looked the same.
- The requests were the same, except for a few home-banner backdrops. The banner picks its titles from the launch time.
- The `Authorization` headers (client, device, device id, version) and the user agent were identical.
- The five kinds of playback report had the same fields and values, apart from the session id and small timing differences in the position.

## Not run

1. ~~**macOS and Linux.**~~ Run on 2026-12-23: desktop 125 passed, 2 ignored on macOS and 127 passed, 1 ignored on Linux; core 184 and FFI 4 on both.
2. **`release.yml`** changed and has not run on GitHub: it runs on `main` and version tags only. `ci.yml` passed on 2026-12-23.

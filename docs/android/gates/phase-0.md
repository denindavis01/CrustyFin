# Phase 0 gate: toolchain, test servers, spike

Run on 2026-12-22 on Windows 11. Every request went to the two sandbox servers (Jellyfin 12.4) or the fake server. The home server was not contacted.

**Result: passed, with four gaps listed below.** No gap blocks Phase 1.

## Emulator runs

The check app runs 28 checks. The builds were the minified `sandbox` build, except on Android 7.1, where it was the x86 debug build.

| Emulator | Failed | Outside connections | Notes |
|---|---|---|---|
| Phone, API 36 | 0 | 0 | private CA installed, so the whole TLS matrix ran |
| Google TV, API 36, 16 KB pages | 2 | 0 | both failures are the private CA (gap 1) |
| Google TV, API 36 | 2 | 0 | same two; an earlier build without the planted-token check |
| Android TV, API 25, 32-bit | 2 | 0 | same two; no CA installed |

The connection counter's positive control read 1 at the start of each run.

## Gate items

| Item | Result |
|---|---|
| HTTP over Rust and OkHttp | pass on all four |
| HTTPS with a private CA | pass on the phone; not possible on Google TV (gap 1) |
| Untrusted certificate, wrong host name | refused by both stacks on all four |
| Direct play and HLS transcode to the end, A and B (`/jf`) | pass on all four, header auth only, no token in any URL sent |
| Cancellation | cancelling the Kotlin coroutine drops the Rust call, and the abort guard stops the core task (returned in 0–2 ms) |
| Native builds | arm64, armv7, x86_64 and x86 link |
| 16 KB support | every 64-bit library aligned to 0x4000; `zipalign -c -P 16` passes; boots with 16,384-byte pages |
| Dependency audit | no `aws-lc-*`, `native-tls`, `openssl` or `openssl-sys` on any of the four targets |
| Isolation | direct requests, redirects, HLS master, child and segment, and video to another host are all refused; counter stayed at 0 |
| Fixtures | 66 captures; sanitizer check clean |
| Test-server self-tests | 8 of 8 |

## Gaps

1. **Private certificates on Google TV.** The API 36 image's certificate installer opens and closes at once, and the image can't be rooted, so a private CA can't be installed. HTTP and public certificates work. The README should say so. The positive test ran on the phone emulator instead.
2. **PGS subtitles** are untested, because no sample was made.
3. **`ErrorCode` responses** (such as `NoCompatibleStream`) never appeared in the captures, so that row of the decision table is still an assumption. A fake-server test covers it in Phase 3.
4. **First TV run.** The planted-token check was added after the plain API 36 TV run. The same check passed on the other API 36 TV image and on the phone.

## What changed in the plan

PLAN.md §18 lists the findings. The main ones:

- `AudioStreamIndex` must always be sent. Without it, 12.4 offers direct play for audio the device can't decode.
- 12.4 leaves the base path out of its URLs, and still writes a token into the playlist's trickplay line.
- There is no separate DirectStream case.
- The current AndroidX libraries need compileSdk 37. targetSdk stays 36.

## Licences

Nothing in the build is GPL-only, so the app can ship under CrustyFin's MIT licence with a notices screen.

| Part | Licences |
|---|---|
| Rust crates (arm64) | MIT, Apache-2.0, ISC, BSD-3-Clause, Zlib and Unicode-3.0 |
| UniFFI (6 crates) | MPL-2.0: unmodified, so the notice must link to its source |
| Android libraries (118 modules) | Apache-2.0 in the 103 whose POM names a licence, apart from JNA |
| JNA | LGPL-2.1-or-later or Apache-2.0; we use it under Apache-2.0 |

Fourteen Android modules had no licence in the local Gradle cache: 13 small AndroidX, Guava, JetBrains and JSpecify modules, and the rustls verifier's AAR. Check them when the notices screen is built in Phase 4, which must also be regenerated from the final dependency list, since this one came from the spike.

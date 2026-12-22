# Phase 4 gate: release

Prepared on 2026-12-22 on Windows 11, with a throwaway key and the sandbox servers. The home server was not contacted.

**Result: everything that can run on this computer passed. The gate itself is open**, because it needs the real signing key, a push to GitHub and the user's phone.

| Gate item | Here | Still open |
|---|---|---|
| Signed dry run | `android_release.py` builds three signed APKs (arm64 11.2 MB, armv7 8.5 MB, universal 25.5 MB); app ID, version codes, processors, signature and 16 KB pages are checked; a test build is refused | the run on GitHub, with the real key |
| No new release from a dry run | the publish job only runs for a pushed tag | the check with `gh release list` |
| Install | the universal APK installs, signs in and plays on the API 36 phone and TV emulators | the user's phone |
| Upgrade | a newer APK over it keeps the sign-in and a changed setting (version code 9060 to 9062) | the same between two dry-run builds |
| Desktop updater | with a release that also has the Android files, it picks `CrustyFin.exe` on Windows, and the tarball by the Linux rule | the macOS and Linux halves of the test run on GitHub |
| Workflows | `actionlint` passes | they have never run |
| First public release | | the user decides |

The themed launcher icon was checked as a picture, not on a phone's home screen.

[RELEASING.md](../RELEASING.md) has the steps for the user.

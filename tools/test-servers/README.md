# Test servers for the Android app

Local servers for testing CrustyFin without a real media server. They need Python 3 (standard library only), plus `ffmpeg` and `openssl` on `PATH`. Everything listens on this computer only, and all data goes in `%LOCALAPPDATA%\CrustyFinSandbox`.

**Never point these tools, or a debug or sandbox build of the app, at a real Jellyfin server.**

## First run

```
python make_media.py             # short generated clips, one per playback case
python sandbox.py fetch          # Jellyfin 12.4, checked against a pinned SHA-256
python sandbox.py start
python sandbox.py setup          # wizard, user, Quick Connect, libraries, trickplay
```

| Server | Address | Purpose |
|---|---|---|
| Sandbox A | `http://127.0.0.1:8097` | plain address |
| Sandbox B | `http://127.0.0.1:8098/jf` | address with a base path |
| Fake server | `http://127.0.0.1:18096` | 5,000 movies, 1,000 shows, and faults on demand |
| TLS proxies | 8443, 8444, 8445 | trusted, wrong host name, untrusted |
| Connection counter | 9999 | proves a build stays on its allowlist |

An emulator reaches this computer as `10.0.2.2`. Both sandboxes use the user `tester` with the password `sandbox-only`.

## Tools

| Script | What it does |
|---|---|
| `sandbox.py status`, `stop` | check or stop the two sandboxes |
| `make_certs.py` | makes a private CA and the three certificates for the TLS proxies |
| `gate_servers.py [seconds] [--sockets]` | runs the TLS proxies, the fake server and the counter together; with `--sockets`, tunnels that let sockets through |
| `fake_jellyfin.py` | the fake server on its own; its header lists the faults it can inject. With `--hls` it also "converts" videos to a lower quality, and can refuse, be slow or stop halfway |
| `proxy.py --segments` | adds intro, recap and credits segments to a sandbox; stop the fake server first and use its port, since test builds refuse any other |
| `remote.py` | plays the phone's part: lists, starts and controls a CrustyFin signed in to a sandbox; `channels` adds silent test channels |
| `releases.py app.apk 0.9.9 [notes.md] [--damaged]` | plays GitHub for the app's updater, on port 8099: offers the APK as that version, or a damaged one. Run `adb reverse tcp:8099 tcp:8099` first |
| `capture_playbackinfo.py` | records PlaybackInfo answers as sanitized fixtures; `check` rechecks the saved ones |
| `verify_streams.py` | plays through a transcode with the token only in the header |
| `check_16kb.py app.apk` | checks an APK for 16 KB page support |
| `test_servers_test.py` | tests these tools |

Before committing new fixtures, run `python capture_playbackinfo.py check`. It fails if a token, id or path from a server is left in a file.

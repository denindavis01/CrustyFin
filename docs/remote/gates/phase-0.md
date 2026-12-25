# Gate of phase 0: the link on Android

2026-12-25, with the debug app on the phone emulator (Android 16). `LinkTest` drives the link alone, with a token from the sandbox server's plain address. In front of the sandbox servers (Jellyfin 12.4) ran `tools/test-servers/gate_servers.py --sockets`: small TLS tunnels that pass every byte on, offer HTTP/2 like real proxies and note what each connection picked.

| Address | Result |
|---|---|
| Sandbox A, plain, and sandbox B below `/jf` | Ready |
| HTTPS on 8443, and the same below `/jf` | Ready. The tunnel offered `h2` and the link picked `http/1.1` |
| HTTPS with another host's certificate (8444) | Refused by Android's certificate check; no link |
| HTTPS with a certificate nobody trusts (8445) | The same |
| `/socket` redirects to another address | "Blocked", and nothing arrived at that address |

The banned-crates check passes for the three Android targets (arm64, 32-bit ARM, x86_64).

The TV app itself then ran over plain HTTP, also below `/jf`, on Android 16 and on 32-bit Android 7.1 (phase 4). The TV emulators don't accept a private certificate, so HTTPS was only checked on the phone emulator; the code is the same.

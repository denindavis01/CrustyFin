# Gate of phase 4: the TV app as a device

2026-12-25. The debug app ran on the TV emulator with Android 16, and for the commands also on the one with Android 7.1 (32-bit), signed in to both sandbox servers (Jellyfin 12.4), with silent clips. The commands were sent again to the shrunk build, which is made like a release. The phone's part was played by `tools/test-servers/remote.py`, and for switching by the phone app on its emulator and a desktop app on a hidden Windows desktop. Every connection went through a small pass-through that can cut links, hold answers back or refuse sockets.

## Automatic tests

- `cargo test -p crustyfin-core -p crustyfin-ffi`: 219 and 5 passed.
- Android unit tests: 95 passed, 10 of them new: what the player does and reports for each command, and which orders are carried out. Lint: no errors.
- On the phone emulator the touch, focus and player tests, 33 passed. On the TV emulator the focus and player tests, 24 passed.

## What was tried

| What | Result |
|---|---|
| Play from Home, from Settings and with a menu open | Plays from the asked position, with the asked sound and subtitles. First report after 0.4–2 s |
| Pause, resume, play/pause, seek, both skips, back to the start, volume, louder, quieter, mute, sound, subtitles in the file and next to it | Each shows on the TV and is reported within 0.03–0.2 s |
| Paused from a remote | The TV shows the title and its controls until it plays on, as after its own pause key |
| Commands that change nothing (pause while paused, a track that isn't there, next on a film, full screen) | Reported after 0.3–0.4 s |
| A title while another plays | Replaces it; the server hears the stop first |
| The same from the other server | Replaces it too. A pause from the first server then does nothing |
| Two titles right after each other | The last one plays |
| Stop right after Play, and while the server is slow to answer | Nothing plays, or what played before stops |
| Home while a sent title still loads | It doesn't play, the phone no longer sees the TV, and coming back shows the app |
| Home while a film plays | Pauses, and can't be controlled. Back in the app it plays on and can be controlled again |
| The link drops while a film plays or loads, or while the server converts it | It plays on, seeking still works, and it's controllable again after 1–2.5 s |
| The episode ends, and "next" | The next one plays |
| The switch in Settings | Off: gone from the phone's list, and a sent film doesn't play. On: back within a second |
| Switching the profile | The old server's link closes and the new one's opens at once |
| A proxy that refuses sockets | Settings names each server it doesn't get through to |
| The message at first use | Once |
| TV to PC | At 79.5 s, 0.3 s later |
| PC to TV | At 85.3 s |
| TV to phone, and phone to TV | At 92.2 s and at 144.7 s; phone to TV took 1.1 s |
| The remote page on the phone | Pause, skip, subtitles and Stop work on the TV |
| On the phone: Play tapped twice, and another title while the small window plays | As before |

## Found and fixed

- Android 7 on a TV takes mute and a volume of 0 for "Do not disturb" and refuses them. There the video itself plays without sound, until it's unmuted or someone changes the volume on the TV. Which later versions do this too isn't known.
- A volume of 0 was reported as the volume before it, muted.
- A film paused from the phone just stood still on the TV, as if it had got stuck. Now the controls show.
- Tapping Play twice left an order behind, which would have kept the closed player on screen.
- When Android starts the app without a screen, the TV no longer opens a link.

## Not checked here

- A real TV, a TV's own HDMI volume, and HTTPS on a TV.
- The user's own server.

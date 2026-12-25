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

## Council

**Round 1** on `87a0169..f5c48b8`: Fable 8.9, satisfied; Helium 8.4, not yet. No must-fix. Checked against the code, then changed:

- A core that can't open closed the app on a TV, where it should say that CrustyFin couldn't start (Fable). Tried with a build whose core fails on purpose.
- A title that was called off no longer asks the server, and leaves no error page when that fails (both). Tried with Home during a slow answer that then broke off.
- A player that is closing no longer takes commands, so a late one can't change the TV's volume (both). Tried with a volume right after Stop.
- Where the video itself is silent instead of the TV, that lasts when another title is sent, and the volume it goes back to is still known (Helium). On Android 7.1 the sound stayed at minus infinity across two films.
- When the server stops sending the video, the TV reports it as paused until it's tried again. Before, the phone showed it playing on (Fable). Tried by refusing only the video.
- A remote that changes the volume or mutes brings up the TV's own volume bar (Fable). Seen on Android 16, and on 7.1 for the volume. A TV that refuses to mute shows nothing.
- Settings names the servers it doesn't get through to only while the switch is on (Helium).

Not changed:

- A sent title that can't be fetched ends what played before; the PC fetches first. The TV then says why.
- Signing out doesn't wait for the stop of a film that is still open in the phone's small window, as before. It does wait for one that was closed just before.
- Dolby or DTS sound that an old TV passes on to an amplifier may ignore the silence. That needs a real device.

**Round 2** on `f5c48b8..1ab693e`: Fable 9.3 and Helium 9.0, both satisfied, no must-fix. Changed after it: when remote control is turned off and on again in Settings, a server it didn't get through to before is only named again if that is still so (Helium).

Not changed:

- On a TV that refuses to mute, the silence ends when the player closes (Helium wanted it to last). Nothing on such a TV says that it's muted, so a film started days later would be silent for no visible reason (Fable agrees).
- While the TV shows that the server stopped sending the video, only Stop works from the phone. The others end in "didn't respond" (both).
- Louder and quieter from other Jellyfin apps do nothing on a TV with fewer than 10 volume steps. Android's own number is 15, and our phone sends the volume itself (Fable).

## Not checked here

- A real TV, a TV's own HDMI volume, and HTTPS on a TV.
- The user's own server.

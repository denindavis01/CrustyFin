# Gates of phases 3 and 5: the phone as a remote, and switching the device

2026-12-25. The debug app ran on the phone emulator (Android 16), and one or two desktop apps from an optimised build on a hidden Windows desktop, all signed in to the two sandbox servers (Jellyfin 12.4), with silent clips. Every connection went through a small proxy that notes each request and can delay or swallow it. Both phases share their code, so they were built and checked together.

## Automatic tests

- `cargo test -p crustyfin-core -p crustyfin-ffi`: 218 and 5 passed. `cargo test -p crustyfin`: 132 passed, 1 ignored (needs GitHub).
- Android unit tests: 83 passed, of which 12 are for the devices and the remote page and 4 for the player's part. Lint: no errors.
- On the emulator: the touch, player and focus tests, 33 passed.

## The phone as a remote

| What | Result |
|---|---|
| "Play on" from a film's and a show's page | Plays 0.4 s after the tap; a show starts with the episode "Play" would choose |
| Pause, both skips, next, Stop, sound, subtitles, mute | The device reports each 20–60 ms after the phone sent it |
| Seek bar | Dragged to the middle it goes there with one command. A tap does nothing. Dragged far away it does nothing |
| Volume bar | Follows the finger. Dragged far away, the volume from before comes back |
| The phone's volume buttons | 5 % each on the device while its page is open, the phone's own elsewhere |
| Next episode reported 6 s late | "Waiting for the next episode", then the new one |
| The PC quits, and comes back | "Living room PC isn't there any more" after about 10 s, then "Nothing is playing" |
| PC opened after the phone, with a film started there | The line shows up by itself, within a minute |
| Line above the tabs | "Playing on" and "Paused on", also right after opening the app; opens the page |
| Sideways, text at 200 %, light theme, English and French | Everything fits; the poster makes room |

## Switching

| What | Result |
|---|---|
| PC to phone | At 150.9 s there and here, with its sound and subtitles; the PC stopped. 6 s, half of it the emulator opening the video |
| Phone to PC | At 165.8 s, with sound and subtitles; it plays there after 0.2 s, and the PC's page opens after 1 s |
| PC to PC | At 196.4 s, 3 s in all, and the first one stopped |
| To a PC with another title open | "Replaces Quiet Show S01E01", and that title under "Also playing" |
| The new one never starts | After 15 s "… didn't start it", back to the old one, paused where it was. The new one's own title plays on |
| Cancel after 3 s | Back to the old one, paused; the new one stopped |
| Cancel and Back in the phone's player | The film stays, paused |
| The new PC quits meanwhile | As if it never started |
| Phone locked, or its home screen opened, during a move | The move ends properly, and the PC's page is there afterwards |
| In the film's last seconds (293 of 300) | Goes on at 293.1 s. Marked watched on both servers when the old one stopped, as the plan accepts |
| The phone's small window and screen lock | As before |

The core's tests (`store::tests::remote`) cover someone changing the title on the old device or going on with it there, that device being gone before its Stop, and one that doesn't pause or stop.

## Found and fixed

- With the volume at 100 % its thumb is where Android's swipe back begins, so dragging it left the page. The bars keep that gesture away now.
- On a slow connection the steps of a dragged volume could pile up. Each waits for the one before.

## Not checked here

- A real phone and the home server. That is the user's own check.
- Full screen, which would take over this PC's screen. The user tries it.
- Moving to and from the TV app: phase 4.

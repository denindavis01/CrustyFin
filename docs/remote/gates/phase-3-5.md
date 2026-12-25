# Gates of phases 3 and 5: the phone as a remote, and switching the device

2026-12-25. The debug app ran on the phone emulator (Android 16), and one or two desktop apps from an optimised build on a hidden Windows desktop, all signed in to the two sandbox servers (Jellyfin 12.4), with silent clips. Every connection went through a small proxy that notes each request and can delay or swallow it. Both phases share their code, so they were built and checked together.

## Automatic tests

- `cargo test -p crustyfin-core -p crustyfin-ffi`: 219 and 5 passed. `cargo test -p crustyfin`: 132 passed, 1 ignored (needs GitHub).
- Android unit tests: 85 passed, of which 14 are for the devices and the remote page and 4 for the player's part. Lint: no errors.
- On the emulator: the touch, player and focus tests, 33 passed.

## The phone as a remote

| What | Result |
|---|---|
| "Play on" from a film's and a show's page | Plays 0.4 s after the tap; a show starts with the episode "Play" would choose |
| Pause, both skips, next, Stop, sound, subtitles, mute | The device reports each 20–60 ms after the phone sent it |
| Seek bar | Dragged to the middle it goes there with one command. A tap does nothing. Dragged far away it does nothing |
| Volume bar | Follows the finger. Dragged far away, the volume from before comes back |
| The phone's volume buttons | 5 % each on the device while its page shows a volume, the phone's own elsewhere |
| Next episode reported 6 s late | "Waiting for the next episode", then the new one |
| The PC quits, and comes back | The page stays for 10 s, as for a connection that drops. Then "Living room PC isn't there any more", and later "Nothing is playing" |
| Stopped from the phone halfway | The film's page says "Resume", and Home "4m left" |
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

## Council

**Round 1** on `b03c378..d6830b1`: Fable 8.6, satisfied once its first three findings are fixed; Helium 8.2, not yet. Checked against the code, then changed:

- The volume buttons belong to the phone when the page has no volume to change (both).
- After a move the line names the new device at once, not up to 20 s later (Fable).
- A film sent from its page is taken back when it doesn't start, as in a move, so it can't begin later by itself (both). It isn't stopped there when the device already had the same film open elsewhere in it (Helium).
- Several quick taps no longer end in a false "didn't respond" (Fable), and a row of steps is asked about only after the last (both).
- A device whose connection drops keeps its page for 10 s, also during a film (Fable).
- A command that failed on the old device isn't blamed on the new one (Helium). What one title says about the devices doesn't show for the next (both).
- The page closes only itself, also when Back is pressed at that moment. The server's refusal reads "Living room PC didn't respond" (Fable).

Not changed: a take that is left with Back is dropped where it is, which leaves the title paused on the PC (Helium wanted it finished, which would stop it there too). Rows that change places when the answer about a title arrives, narrow split screens below 332 dp, and the phone's own volume under a menu stay as they are.

**Round 2** on `d6830b1..f06c069`: Fable 9.1 and Helium 8.8, both satisfied, no must-fix. Changed after it:

- An answer about the devices that was on its way before a title ended, or before someone else signed in, no longer brings the old line back; the phone asks again (both).
- A page that is fading out can't close the one that was just opened (Helium).
- With "Best quality only" and that server away, an episode played from the other copy still knows the first one, so it is marked there too and can be sent there (Helium).
- When looking up the other copy fails, the message names the device (Fable). A channel that ends on a device isn't looked up (Helium).

Not changed, because they are rare and would cost more than they give: a refused send that crosses with a report of the same film at the same spot stops that film there; a device that can't take a title can be tapped for the first third of a second, and then says so.

On the emulator a lone request takes 0.3–0.5 s: its Wi-Fi sleeps between packets, also without our app. So the times here are longer than on a phone that is awake.

## Not checked here

- A real phone and the home server. That is the user's own check.
- Full screen, which would take over this PC's screen. The user tries it.
- Moving to and from the TV app: phase 4.

# Gates of phases 1 and 2: the core, and the desktop as a device

2026-12-25, on Windows 11, against the two sandbox servers (Jellyfin 12.4). The app ran from an optimised build with its own profile folder, on a hidden Windows desktop, with silent clips. The phone's part was played by `tools/test-servers/remote.py`. Connections went through a small proxy that notes every request and can cut or break them.

## Automatic tests

- `cargo test -p crustyfin-core --lib`: 215 passed.
- `cargo test -p crustyfin`: 131 passed, 1 ignored (needs GitHub).
- `cargo test -p crustyfin-ffi`: 4 passed.
- In the report goldens only the Live TV case changed: no `LiveStreamId`, `CanSeek` false, and the close call.

## With the real app

| What | Result |
|---|---|
| Link | Controllable 2–3.5 s after starting; capabilities are posted before the socket opens |
| Name | A computer called `Büro, "PC"` shows up as exactly that. Before signing in, the server only sees `Windows Desktop` |
| Play with a position, a sound and no subtitles | First report after 0.3–1.5 s, at the right place; the tracks follow with the next report |
| Every command | Pause, resume, toggle, seek, skip both ways, volume, louder, quieter, mute, unmute, toggle mute, sound, subtitles in the file, beside it and off, previous, next, stop: each answered within 0.5 s, also when nothing changes |
| A track number that doesn't exist | Ignored, and answered |
| Command from the other server | Dropped, without a report |
| Film from the other server | Replaces what plays; the first server gets its stop |
| Picture-in-picture | Pause, resume, seek, volume, mute and stop work; full screen brings the player back; a sent film replaces it |
| Minimised window | Restored |
| Settings open | Closed, and the keyboard works the player |
| Editing a title's details | Refused; works again once that is closed |
| libmpv missing | Says it plays nothing and refuses; within 2 s of installing it, it can play |
| A film that can't be opened | Nothing is reported, the resume point stays, and the next film plays |
| External player: being started, open, and after switching profile | Says it plays nothing and refuses; plays again once that player is closed, in the built-in one, and the saved choice stays |
| Server killed and started again in the middle of a film (9 s) | Playback goes on; controllable 0.3 s after the server is back, showing the film without a command |
| Setting off | Gone from the remotes' list within 0.6 s, and back within 0.2 s |
| Started with the setting off | The servers only see `Windows Desktop`; no capabilities, no socket, no message |
| A server whose proxy refuses the socket | The line in Settings, in English and French |
| Another account's command, an administrator's | Ignored |
| A film sent while the PC tunes a channel | The film plays and the channel is given back once |
| A channel chosen on the PC while a sent film is looked up | The channel plays |
| Stop, or a second film, while the first is looked up | The first never starts |
| Next pressed on the PC while a sent film is looked up | The next episode plays and the film doesn't start |
| An episode ends, and the next begins by itself, while a sent film is looked up | The film plays |
| A song ends, and the next begins by itself, while a channel is being tuned | The channel opens |
| libmpv removed and put back while the server takes 5 s to answer the first change | The server is left with "plays video" |
| One film on two servers, joined into one library | Marked watched on both. An episode the PC hasn't loaded is marked only on the server it played from, as the plan accepts |

**Live TV**, counting the server's own connections to the channel. Each case ends at 0 with exactly one close:

| Case | Account |
|---|---|
| The link drops: playback goes on, and the link comes back | normal user |
| Quitting (0.7 s) | administrator |
| Signing out: stop and close, then sign out | administrator |
| The player fails: given back while the error is still on screen | administrator |
| A channel the server converts, with a dropped link | normal user |
| Two apps on one channel, in all three orders (`remote.py live-tv`) | administrator |

## Found and fixed

- A film sent while the PC was still tuning a channel started, and the channel then opened over it. Now only the title chosen last starts, whether it was sent or chosen on the PC. The same goes for a show whose next episode is being looked up.

From the council's first round (Fable 8.5, Helium 8.5):

- The fix above went too far: a song that ended by itself called off a channel being tuned. Now only what someone chooses does that, and that includes Next, the N key and Up Next's button in the player.
- Two quick changes of what the PC can play were posted at the same time, so the server could be left with the older one. They go one after the other now.
- A sent title that can't be looked up is only noted in the log; the PC showed an error about something nobody did there.
- "Saved" in Settings only shows when the setting was saved.
- The event that carries a token can't be printed any more.

The second round (Fable 9.2, Helium 9.2) found nothing that had to change. Both are satisfied.

## After the user's own try

On 2026-12-25 the user tried it with their own phone, PC and server, and it worked. Only the message at first use never showed for them: it had come up during an earlier start and gone after 7 s. Now it has a Close button and stays until that is pressed. Tried on the hidden desktop: it is there after 12 s and after a restart, not over a film but again after it, comes back once "Removed … Undo" is gone, and doesn't return after Close or after turning remote control off. It fits the smallest window (960 × 640) in French.

## Not checked here

- A window behind another one coming to the front: the hidden desktop has no foreground window. Restoring a minimised window goes through the same call.
- Full screen on the main window, as agreed. The user tries it.
- macOS and Linux.

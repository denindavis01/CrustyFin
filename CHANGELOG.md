# Changelog

All notable changes to CrustyFin are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- **See what is still to come of a show** (desktop and Android): a show's page says when its next episode airs, and that line opens the season it is in. Below a season's episodes, **Not out yet** lists those to come with their number, title, picture, description and day. A season that hasn't begun is there too, with a clock. An episode leaves the list the day after it airs: if your server doesn't have it by then, it is missing and not upcoming. There is nothing to play, download or mark on them, and they don't count anywhere. The information comes from your server, and most servers don't have it until you turn it on: in Jellyfin 12, in the settings of the **TMDb** plugin (**Dashboard → Plugins**), where you also choose the libraries, and in older versions with the **TheTVDB** plugin. CrustyFin asks no other service.
- **Sort a library by when its titles were added** (desktop and Android): the sort menu of Movies, Shows and other libraries has **Recently Added**, newest first. It goes by the same date as Recently Added on Home: a show by when the show itself was added, not its newest episode. A title on several servers goes by its newest copy, and titles without a date come last. Libraries still open sorted by title. ([#77](https://github.com/denindavis01/CrustyFin/issues/77))
- **The remote's Play button starts what you point at** (Android TV): on a movie, show, episode, collection, Home's banner or a download, **Play** or **Play/Pause** on the remote starts it, just as the title's own **Play** does, so a movie goes on where you left it and a show with its next episode. On a title's page it plays that title, and on a season its first unwatched episode. While another app plays music, the button still controls the music, and nothing changes in the player. ([#74](https://github.com/denindavis01/CrustyFin/issues/74))

### Fixed
- **Episodes without a file no longer look playable** (desktop and Android): with **Display missing episodes within seasons** turned on in Jellyfin, a show's page listed missing and unreleased episodes as if they could be played.
- **AppImage tools can update the Linux AppImage** (desktop): AppImageUpdate, Gear Lever, AppImageLauncher and similar tools found no update information in it. It now says where new versions are, and each release has the `.zsync` file these tools need. Tools that support it download only what changed. An AppImage from 1.0.2 or older doesn't have this yet, so download the next version yourself once. ([#3](https://github.com/denindavis01/CrustyFin/issues/3))

## [1.0.2] - 2026-12-31

### Added
- **Downloads** (desktop and Android): take movies and episodes with you and watch them without your server. A title's page and its menu have **Download**, and a show has **Download season**. The new **Downloads** page shows what is on its way and what is here, where you can pause, go on, play and delete.
  - You get the original file, with its subtitles, chapters and markers for intros. A download that breaks off goes on where it stopped, also after a restart. On Android it goes on while the app isn't on screen, and only on Wi-Fi unless you allow mobile data on the Downloads page.
  - What you watch without the server is kept on the device and sent when the server answers again. Something you watched elsewhere since then is never overwritten. With the Unified Library, copies on your other servers are marked as watched too, if you turned that on.
  - Choose on the Downloads page where new ones go: a folder on the desktop, an SD card or USB drive on Android. That last choice hasn't been tried on a real card yet.
  - When the file on the server changes, the Downloads page says so and offers the newer one. The old one plays until the new one is here.
  - When you sign out, CrustyFin asks whether to keep or delete your downloads. Other profiles don't see them. A server can forbid downloads for your account, and CrustyFin says so then.
  - Music isn't included, and neither are smaller, converted files. ([#51](https://github.com/denindavis01/CrustyFin/issues/51))
- **Your libraries on Home** (desktop and Android): turn on **Libraries** among Home's sections in **Settings → Home & Interface** (on Android, **Settings → Home**) for a row with a card for each library, which opens it. On Android these are all libraries except music, playlists and live TV. Choose below the sections which libraries have a card; new ones get one by themselves. They are in your server's order, or on the desktop in the order you gave the top bar's tabs, and a library without a tab can still have a card. Off by default, and kept for each profile. ([#52](https://github.com/denindavis01/CrustyFin/issues/52))
- **Recently Added without what you have watched** (desktop and Android): turn on **Hide watched** in **Settings → Home & Interface** (on Android, **Settings → Home**), and Home's Recently Added rows show unwatched titles only. A title leaves as soon as you mark it as watched. With the Unified Library, a title you watched on one server counts as watched. Off by default. ([#43](https://github.com/denindavis01/CrustyFin/issues/43))
- **A Recently Added row for each library** of movies, shows or videos (desktop and Android): turn on **Recently Added by Library** among Home's sections, and choose below them which libraries get a row. New libraries get one by themselves. Off by default. ([#43](https://github.com/denindavis01/CrustyFin/issues/43))
- **Open videos in full screen** (desktop): **Settings → Audio & Subtitles → Player window → Open in Full Screen** makes the built-in player fill the screen as soon as a video starts, and closing it brings the window back as it was. Each profile has its own choice. The next episode, or another video started from an open player, leaves the window as you set it. Off by default. ([#41](https://github.com/denindavis01/CrustyFin/issues/41))
- **Choose the font of subtitles** (desktop): the built-in player's **Subtitles & Style** menu (`C`) has a **Font** list with the fonts installed on your computer. The one you pick shows at once, is kept for the next videos, and replaces the fonts that ASS subtitles set in their styles; their sizes, colors and positions stay. A font that a line switches to partway through, as some signs do, stays too. **The subtitles' own** is the default. ([#42](https://github.com/denindavis01/CrustyFin/issues/42))
- **Hide the title bar while watching on more Linux desktops** (desktop): **Settings → Audio & Subtitles → Title bar while watching → Hide With Controls** is now there on COSMIC, KDE and X11 too, where the desktop draws the title bar. While a video is open in the built-in player, CrustyFin asks the desktop to leave the title bar to it, and shows its own only together with the controls, as it does on GNOME. The title bar doesn't change hands while the window is maximized or in full screen, only once it is back to its normal size. Where the desktop refuses, its title bar stays. ([#3](https://github.com/denindavis01/CrustyFin/issues/3))

### Fixed
- **A title is either in progress or watched, never both** (desktop and Android): one you started again after watching it had a progress bar and the green tick at the same time. It is in progress now, with **Resume** and **Mark as watched**, and gets its tick back when you finish it or mark it. With the Unified Library, what happened last counts: a film you finished on one server no longer looks half watched because you left it halfway on another one before. **Play** goes on with the copy you are partway through, also when you have downloaded another server's copy. When that copy can't be opened, the downloaded one plays and CrustyFin says so; on the desktop, only in the built-in player.
- **Where you stopped survives a broken connection** (desktop and Android): when the server can't be reached at the end of a video, or CrustyFin is ended halfway, your place is kept on the device and sent as soon as the server answers, with the time you really watched. Something you watched elsewhere since then is never overwritten. Android did this before for the last 20 titles and 30 days; there is no limit now.
- **A film you leave in its first minutes goes on from there** (desktop), as it already did on Android. Jellyfin itself forgets a place in the first 5 % of a video.
- **Opening a collection shows what is in it** (desktop and Android): its page had a title and buttons but no movies or shows. They are listed now, in the collection's own order. **Play** on a collection starts the first title you haven't watched, and marking a collection as watched marks its titles everywhere in the app. With the Unified Library, a collection that several servers have is one card with the titles from all of them. They are matched by TMDB ID, so collections without one, such as most made by hand, stay separate for each server. ([#44](https://github.com/denindavis01/CrustyFin/issues/44))
- **A partly watched episode is only in Continue Watching** (desktop and Android), no longer in Next Up as well, as in Jellyfin's web app. With the Unified Library, that also goes for the same episode on your other servers. **Play** on a show still goes on with that episode, and when you remove one from Continue Watching, Next Up is refreshed so it can come back there. Thanks to [@arifsevban](https://github.com/arifsevban) for part of this. ([#40](https://github.com/denindavis01/CrustyFin/issues/40), [#47](https://github.com/denindavis01/CrustyFin/pull/47))
- **Each YouTube library opens its own videos** (desktop and Android): with several, all of them showed the first one's. On the desktop, the page now has the library's own name as its title, and **Refresh** brings that library up to date. With **Combine libraries of a kind**, a YouTube library that Jellyfin counts as movies or shows keeps its own tab.
- **Marking a show or season as watched takes its episodes off Continue Watching at once** (desktop and Android), instead of at the next refresh.
- **Closing the built-in player puts the window back as it was** (desktop): if CrustyFin was in full screen before the video, it stays in full screen. Before, closing the player or going to Picture-in-Picture always left it.
- **A title removed from Continue Watching stays away** (desktop and Android), also when Home was still refreshing.
- **The Linux AppImage opens on more systems** (desktop): it stopped with `libxkbcommon-x11.so.0: cannot open shared object file` where that library isn't installed, as on Ubuntu 22.04 and minimal installs. The AppImage now brings its own copy and uses it only when the system has none. CrustyFin for Linux also needs glibc 2.35, not 2.39 as the README said, so Ubuntu 22.04 and Debian 12 can run it.
- **Videos start at the volume you last set** (desktop): the built-in player started every video at 100%. It now goes on at the volume the last one was left at, also after a restart. A video you muted or turned all the way down doesn't make the next one silent: that one starts with sound, at the volume from before. Music keeps its own volume. ([#3](https://github.com/denindavis01/CrustyFin/issues/3))

## [1.0.1] - 2026-12-29

### Added
- **An installer for Windows** (desktop): `CrustyFin-windows-x86_64-setup.exe` adds CrustyFin to the Start menu and to Windows' list of installed apps, with the player included. It installs for your user only, so it needs no administrator, and CrustyFin still updates itself. The zip and the single `CrustyFin.exe` stay.
- **Choose a lower quality when the original is too much** for your connection or computer (desktop and Android): pick 40, 20, 10, 5 or 3 Mbit/s while watching, under **Audio & Playback → Quality** (on Android, the player's **Quality** tab), or a default in **Settings → Audio & Subtitles → Video quality** (on Android, **Settings → Playback**), and your Jellyfin server converts the video. **Original** stays the default, and then the file plays as before. Sound tracks and all kinds of subtitles can still be changed. When the server can't convert a video, is too slow or stops halfway, the original goes on from the same place and the app says why. When your account isn't allowed to convert, the lower qualities are greyed out. External players always play the original. ([#19](https://github.com/denindavis01/CrustyFin/issues/19))
- **The built-in player draws on the graphics card on Linux** (desktop): on graphics other than NVIDIA's, such as Intel and AMD, it now renders video with OpenGL instead of on the processor, and reads each finished picture back at up to 1080p. HDR is tone-mapped instead of clipped. With **VAAPI** decoding the video can stay on the graphics card until then, where before each decoded picture was copied back and converted on the processor; when the driver can't hand it over directly, it is copied back as before. NVIDIA cards, mpv older than 0.36 and drivers that draw OpenGL on the processor keep the software renderer. **Settings → MPV Engine & Hardware → Video renderer** switches between the two, and `CRUSTYFIN_GPU_RENDERER=0` turns the GPU renderer off for one run. With **Software (CPU)** decoding, the software renderer always draws. If the GPU renderer fails during a video, the video pauses and says so, and videos started after that use the software renderer. mpv 0.40 and 0.41 leak memory with every frame their OpenGL renderer draws, measured on Intel graphics at about 80 MB for each hour of film; CrustyFin works around it. **Playback & File Info** (`I`) now shows the renderer, the size it draws at, the time each frame takes and how many frames were shown, on every desktop system. ([#19](https://github.com/denindavis01/CrustyFin/issues/19))
- **Ukrainian interface**: the desktop app's **Settings → Home & Interface → Language** and the Android app's **Settings → Language** now offer **Українська**, and every text in both follows it. Both read one list of texts, so the two apps can't drift apart, and a text with no Ukrainian yet shows in English like the other languages. ([#29](https://github.com/denindavis01/CrustyFin/issues/29))

### Changed
- **Home is there as soon as the app opens**: CrustyFin keeps Home as it was last time and shows it at once, then brings it up to date when your servers answer. Before, the app showed nothing until then. What you open, play or mark in the meantime waits for the server. When a server can't be reached, its part of Home stays on screen.
- **Pictures are kept on the computer** (desktop), about 300 MB of them, so they no longer load from the server at every start.
- **Away from home, the app connects sooner**: a server's local and remote addresses are now tried at the same time. The local one is still preferred.
- **Home no longer waits for your whole library** (desktop) the first time you open a server.

### Fixed
- **The built-in player's menus can be read with a light theme** (desktop): **Playback & File Info** showed white values on white, and other menus dark text on dark. ([#19](https://github.com/denindavis01/CrustyFin/issues/19))
- **CrustyFin closed when a video was replaced from elsewhere** (desktop): in 1.0.0, sending a title from a phone with **Play on** while a video played in the built-in player closed the app. So did leaving the server with a video open, for example by switching profiles. ([#19](https://github.com/denindavis01/CrustyFin/issues/19))

## [1.0.0] - 2026-12-26

### Added
- **33 languages to choose for sound and subtitles**, up from 11 and 9: Ukrainian, Italian, Portuguese, Polish, Dutch, Turkish, Swedish, Czech and the others CrustyFin names on its cards are now offered in **Settings → Audio & Subtitles**, and on Android in **Settings → Playback** and **Settings → Subtitles**. A track is found whichever code its file uses, such as `ukr` or `uk`, `nld` or `nl`, so a Ukrainian dub plays instead of English. ([#21](https://github.com/denindavis01/CrustyFin/issues/21))
- **A custom player that takes mpv's options now resumes and keeps your place** (desktop): in **Settings → MPV Engine & Hardware → System / External Player → Custom Executable**, turn on **Takes mpv options** for mpv under another name, a player built on mpv that accepts its options, or a script that passes them on (`exec mpv "$@"`, or `mpv.exe %*` in a `.bat`). CrustyFin then starts it as it starts MPV: where you left off, with your audio and subtitle choices, and it follows how far you watch, so Jellyfin keeps your place, the title shows in Continue Watching and a film watched to the end counts as watched. Before, a custom executable that CrustyFin didn't recognise by name only got the stream's address, so it always started at the beginning and your place never moved. With the switch off, it still only gets the address, and Settings says what that means. See **External Players** in the README. ([#20](https://github.com/denindavis01/CrustyFin/issues/20))
- **Scripts are told where to start** (desktop): a custom executable CrustyFin doesn't recognise by name gets the resume point in `CRUSTYFIN_START_SECONDS` and an mpv IPC path in `CRUSTYFIN_IPC_SERVER`. A script around any player can start it at the right place, and when it hands the path to mpv (`--input-ipc-server`), CrustyFin follows the playback. ([#20](https://github.com/denindavis01/CrustyFin/issues/20))
- **MPC-BE** (desktop): on Windows, it is found when it is installed, and recognised as a custom executable. It resumes where you left off and syncs progress through its Web Interface, as MPC-HC does.
- **Decode video on the processor** (desktop): **Settings → MPV Engine & Hardware → Hardware video decoding** now offers **Software (CPU)**. On Linux and macOS, the built-in player has each decoded picture copied back from the graphics chip, and with a weak one that can cost more than decoding on the processor. It is never picked for you. mpv as the external player uses the choice too. ([#19](https://github.com/denindavis01/CrustyFin/issues/19))

### Changed
- **Custom executables are recognised by their file name alone** (desktop): CrustyFin starts one as MPV, VLC, PotPlayer or another player it knows only when the file itself has that player's name, not the folder it is in, so a script in a folder named after a player is treated as a script. An mpv renamed to something else, such as `my-mpv.exe`, needs **Takes mpv options** to resume. ([#20](https://github.com/denindavis01/CrustyFin/issues/20))
- **When a file has no track in your sound language** and CrustyFin can't tell the title's original language, the track the file marks as default plays, as Jellyfin itself does. If the file has a better track in that language, that one plays. Before, English was taken to be the original. A default track marked as a dub or a commentary doesn't count, and nothing changes with **Original (Native)** chosen. ([#21](https://github.com/denindavis01/CrustyFin/issues/21))

### Fixed
- **The preferred sound or subtitle language could be reset** (Android): when the language saved for a profile wasn't one the app lists, for example one saved by another version of the app, changing any other playback setting replaced it with the first language in the list. It is now kept, and shown at the end of the list until you choose another. The same goes for **Show subtitles**.
- **Subtitles set to Off stay off in mpv as the external player** (desktop): since 0.9.6, videos played in mpv showed subtitles even with subtitles set to Off. mpv now starts with a track ready but hidden, so `v` shows it at once. Picking a track with `j`, mpv's on-screen controls or its track menu shows the subtitles too.
- **An open page follows new sound and subtitle settings** (desktop): after a change to the preferred audio or subtitle language, or to when subtitles show, a movie's or episode's page that was already open kept the tracks it had picked with the old settings, and played them, until it was opened again. It now picks them anew at once. A track you chose by hand on the page stays chosen. `P` and Space on the page now play the version and tracks it shows, as its Play button does.
- **PotPlayer and SMPlayer resume where you left off** (desktop): they always started at the beginning. SMPlayer needs version 19.5 or later. ([#20](https://github.com/denindavis01/CrustyFin/issues/20))
- **MPC-HC and MPC-BE don't pick up another player's progress** (desktop): with the player's Web Interface off, CrustyFin no longer asks its port for the position, since another MPC player may be the one answering.
- **Video frames in the built-in player** (desktop), for [#19](https://github.com/denindavis01/CrustyFin/issues/19):
  - Each frame was copied once more than needed on its way to the screen: 8 MB a frame at 1080p, 33 MB at 4K on Windows.
  - On Linux, the log no longer gets two lines for every frame.
  - On Linux, a frame's picture is freed only once the graphics card is done with it. It could be freed while still in use, also when the player closed.
  - On Windows, when the player can't draw with Direct3D 11 and **D3D11VA** is the chosen decoding, the graphics card still decodes the video. Before, the processor had to.
- **Dubs saved as their own file play** (desktop): a sound track stored next to the video, such as a dub in an `.mka` file, could be picked on a film's page or by your preferred sound language, but the film then played with the first track inside the video, often English. Jellyfin streams such a file only on its own, so CrustyFin now asks for that stream, in the built-in player and in mpv as an external player, and the server stops it when you stop watching. Jellyfin does this only for accounts allowed to have videos converted. For other accounts, the best track inside the video plays and a message says why.
- **Films with a dub in its own file start** (Android): for accounts the server doesn't allow to have videos converted, such a film stopped with "This device can't play this file". It now plays with the best sound track inside the video.

## [0.9.9] - 2026-12-26

### Added
- **Zoom in the player** (Android): pinch to make the picture larger, to where the black bars are gone, or back. It sticks to the size that fits and to the one that fills the screen. Subtitles stay where they can be read.
- **Settings for the player** (Android), under **Settings → Playback → Player**: turn each gesture on or off, choose how far a step back or forward goes, start videos without black bars, keep the brightness for the next video, and choose for which parts the skip button shows and for how long. Credits can be skipped without asking, like intros. Chapter marks and preview pictures can be turned off.
- **Hold the left or right side of a video** to go to the chapter before or after (Android). Hold the other side soon after to go back to where you were.
- **Choose which address a server is reached at** (Android), when it has two: **Settings → Servers**, then the server. Usually the first that answers is used.
- **Spotlight size** (Android), in **Settings → Home**.

### Changed
- **The spotlight shows titles from the whole library** (Android), picked anew each time the app starts, refreshes or comes back after half an hour. It was built from the newest titles only, so it hardly ever changed. It now slides on by itself every 6.5 seconds, follows your finger, and a line shows when the next one comes.
- **Show pages open faster** (Android): the seasons and episodes no longer wait for the rest of the page, shows on screen are loaded before you open them, and so are the other seasons of the show you are looking at.
- **A server's name and addresses are one tap away in Settings** (Android), and all about subtitles is in one place.
- **Less data from your servers**: lists and pages are now sent compressed when the server can do that, which makes them several times smaller.

### Fixed
- **Films left in their first minutes were forgotten** (Android): Jellyfin drops the place in the first 5 % of a video, which is up to nine minutes of a long film. It is now kept from one minute on.
- **The place in a video was lost when the app was closed while it played** (Android), or when the server couldn't be reached at that moment. The app keeps it, and tells the server when it is there again.
- **Pages no longer mix when you swipe back** (Android): the page behind showed through the one that was leaving.
- **Marking a show or a season as watched** (Android) ticks its episodes at once.
- **Seek previews over the whole video**: for some films and episodes, the pictures above the seek bar stopped after the first minute or two. Jellyfin gives a wrong number of pictures when it finds them already on disk instead of making them itself, and CrustyFin now works out the right one. This also fixes the Android app.
- **Home banner on one line** (desktop): at display scales such as 110%, 120% or 220%, the last label under the title, for example "4K HDR", could slip onto the description. The time above the seek bar could break in two the same way.
- **Whole logo on the pause screen** (desktop): with some descriptions, the top of the film's logo was cut off.

## [0.9.8] - 2026-12-25

### Added
- **CrustyFin for Android and Android TV**: one app for phones, tablets, TVs and TV boxes, for Android 7.1 and later. It has Home, your libraries, search, details and people's pages, profiles, Quick Connect and the Unified Library, in English, French and Brazilian Portuguese, in a layout for touch and one for a TV's remote. Most films play as they are, without the server converting them: Dolby and DTS sound is decoded in the app when the device can't, and raw Blu-ray files (`.m2ts`) open too. The player skips intros, offers the next episode, shows chapters and seek previews, and lets you pick the sound and subtitles. On a phone, swipe sideways to seek, up and down for the brightness (left) or the volume (right), and leave for the home screen to keep watching in a small window. Music, Live TV and external players are only in the desktop app for now. The app hasn't been tried on a real TV yet, only on emulators, so reports are welcome. There is a download for phones, one for older TV boxes, and one that fits every device. After that the app keeps itself up to date: once a day it looks for a new version on GitHub, shows what's new in brief, and updates when you say so. **Settings → Look for new versions** turns that off.
- **Your phone as a remote**: **Play on**, on a movie's or episode's page and in the phone's player, lists the computers and TVs where CrustyFin is open. Pick one and the video starts there. The phone then has its buttons: pause, seek, skip 10 seconds, next episode, volume, sound and subtitles. To switch devices, pick another one, or the phone itself, and the video goes on there from the same place. It works through your Jellyfin server, so both devices need the same account on the same server, but not the same Wi-Fi.
  - **What it needs**: CrustyFin has to be open on the computer or TV already. It works with videos in the built-in player, not with music, Live TV or external players.
  - **It is on by default** on computers and TVs, and a message says so the first time. **Settings → Audio & Subtitles → Remote control** turns it off (on a TV, **Settings → Playback**). Only your own account can control a device, not the server's administrators. While it is on, the server lists your computer under its own name instead of, for example, "Windows Desktop".
- **Brazilian Portuguese**: **Settings → Home & Interface → Interface language** now offers Português (Brasil), as does **Settings → Language** in the Android app. In **Info on hover**, a Portuguese dub reads "Dublado" and the original language with Portuguese subtitles "Legendado"; times read in 24 hours. Translated by [@murandido](https://github.com/murandido). ([#14](https://github.com/denindavis01/CrustyFin/pull/14))
- **Show password**: an eye button in the password box shows what you are typing, when signing in to a profile and during first-time setup. Click it again to hide the password. It is hidden again once you sign in or leave the page.

### Changed
- **Intros and credits are skipped by chapters too**: when the server has no marks for an episode, chapters named like "Intro" or "Credits" stand in for them. Films are left alone.
- **Jellyfin knows the sound and subtitles you picked**: the built-in player now reports the tracks and the volume, as Jellyfin's own apps do. If your account is set to remember track choices, Jellyfin keeps them for that title.
- **Interface language on first start**: until a language is chosen in Settings, CrustyFin follows the system's on platforms that give it in the environment (`LC_ALL`, `LC_MESSAGES` or `LANG`), as Linux does, when it has that language. Otherwise it starts in English. By [@murandido](https://github.com/murandido).
- **More of the interface is translated**: server and connection errors, like and vote counts, dates, artwork types and the "Direct Play" label now follow the interface language, in French too. By [@murandido](https://github.com/murandido).

### Fixed
- **Live TV gives the tuner back** when a channel can't be played or you sign out while watching. Before, it could stay in use on the server.
- **The skip button in French**: "Skip Intro", its message and a few others were still in English.

## [0.9.7] - 2026-12-22

### Added
- **Media controls on macOS and Linux**: what plays in the player, picture-in-picture or the music player now shows in the system's media controls, with its title, artwork and position, as it already did on Windows. On macOS, that is Now Playing in Control Center and on the lock screen; the media keys and AirPods control it. On Linux, CrustyFin speaks MPRIS, so GNOME's and KDE Plasma's media controls, the media keys, KDE Connect and `playerctl` work with it. There, the volume can be set from the media controls too, and clicking CrustyFin brings its window to the front. CrustyFin leaves the controls when nothing plays.
- **Credits on details pages**: under the synopsis, "Directed by", "Written by" and "Cinematography" name the crew, when the server lists them. Producers and casting directors are left out. The row of cards at the bottom, now called **Cast**, shows only the actors and guest stars; someone who plays two parts has one card with both. Jellyfin's usual metadata (TMDb) brings directors and writers but not cinematographers, so that line only shows where a library has them.
- **A page for each person**: click a director's or writer's name, or an actor's card, to see their photo, birth date and place, and biography, then every movie and show they are in or worked on, newest first. With the Unified Library it lists titles from every server, one card per title. Other servers are searched by the person's name. Back and `Esc` return to where you were.
- **Home card size**: a slider in **Settings → Home & Interface**, under **Hero height & card size**, makes the cards in Home's rows smaller, down to 50%, to fit more on screen, or larger, up to 130%. Library tabs keep their own size.
- **Info on hover**: an optional switch in **Settings → Home & Interface**, under **Home cards**, off unless turned on. Rest the pointer on a card in a Home row for about half a second and a panel opens beside it with the synopsis, year, length, rating and quality, and the languages: the audio and subtitle languages it has, and a label such as "Original language", "Original language, French subtitles" (in your subtitle language), "English dub" or "Multi-language". Jellyfin doesn't store a title's original language, so it is told from the title's countries and original title, as the player does to pick an audio track; with neither, the languages are listed without a label. A whole show has no languages to list, only its episodes do. The panel goes on whichever side has room and stays inside the window.
- **Unified Library: combine libraries by kind**: a new choice in **Settings → Audio & Subtitles**, under **Unified Library · Library tabs**. **Same Kind Together** puts every movie library, on every server, in one **Movies** tab and every show library in one **Shows** tab, whatever they are called, so "Films" on one server and "4K Movies" on another are one library. **Same Name Together**, the default, keeps the old way: only libraries of the same kind and name share a tab. Other kinds of library, such as music, still go by name.
- **Unified Library: best quality only**: a new choice under **Unified Library · Copies of a title**. A title on several servers, or in several libraries, was already one card offering every copy as a version. **Best Quality Only** offers only its best copy: the highest resolution, then the highest bitrate when every copy reports one. Copies of the same quality all stay, so another server can play the title when one is offline, and a title in Continue Watching keeps the copy it was being watched on. Watched and favorite changes still reach every copy. **Every Version** is the default.
- **French**: **Settings → Home & Interface → Interface language** switches menus, buttons and messages between English and Français, at once and without a restart. Titles, synopses and names still come from your server as they are. In French, the language label in **Info on hover** uses the usual short forms: **VF** for a French dub, **VOSTFR** for the original language with French subtitles, **VO** and **Multi**; times read in 24 hours ("Fin à 21:40") and lengths as "1 h 30 min". Some technical messages, such as connection errors, stay in English.

### Fixed
- **Next Up on the Shows tab can be hidden**: Next Up's switch in **Settings → Home & Interface** only hid the Home row, so Next Up still showed above the shows on the Shows tab. That row now has its own switch under **Shows tab**.

## [0.9.6] - 2026-12-21

### Added
- **The Mac's own shortcuts**: `Cmd+[` and `Cmd+]` go back and forward, as in Finder and Safari, and `Ctrl+Cmd+F` toggles fullscreen (`F11` usually shows the desktop on a Mac). In text boxes, `Cmd+Left` and `Cmd+Right` go to the start and end, with `Shift` to select, as a Mac keyboard has no Home or End. The existing keys still work.

### Changed
- **Player keys leave the controls hidden**: `F`, `Space`, `J`/`K`/`L` and the other playback keys, and media keys, now do their job without bringing up the player's controls, including while paused from the keyboard. Before, every key brought them up for a few seconds. Moving the pointer or clicking still brings them up. Going fullscreen no longer brings them up either, as the window reported a pointer move while it changed size. Seeks with `J`, `L`, the arrows or `0`–`9` now show a short message instead, such as "+10 s" or "1:00 / 2:30". This applies in picture-in-picture too.

### Fixed
- **The search box shows ⌘K on macOS**, not Ctrl+K.
- **The player's controls stay hidden while the mouse is still**: they no longer come back every few seconds during playback. Windows can tell a window the mouse moved when other windows on screen change, though it didn't, and the player took each of those as a real move. Now only a move of more than a few pixels brings the controls back, so a mouse's jitter doesn't either. ([#1](https://github.com/denindavis01/CrustyFin/issues/1))
- **Subtitles turn on and off without rebuffering**: `V` and the subtitles menu's "Off" now hide the subtitles instead of switching the track off. Switching a track on makes the player read the stream again for it, which paused the video to buffer. A video that starts with subtitles off has a track ready but hidden, so the first time you turn them on is instant too. Choosing a different track still has to read the stream again.
- **Stop in Windows' media controls**: the Stop button, such as KDE Connect's on a phone, now ends playback as the player's own close button does. The player or picture-in-picture closes, or the music stops. Before, it did nothing. ([#13](https://github.com/denindavis01/CrustyFin/issues/13))

## [0.9.5] - 2026-12-21

### Added
- **Keep picture-in-picture on top, or not**: a pin button at the top of the picture-in-picture window, and **Settings → Audio & Subtitles → Picture-in-Picture**, choose whether it stays above other windows. The choice is remembered. Windows and macOS; on Linux the desktop decides, and most offer "Always on Top" in the window menu (Alt+Space).
- **More player keys**: `J` and `L` skip back and forward 10 seconds like the arrow keys (`Shift` for 30), `V` turns subtitles off and back on (to the track you had, else your preferred language), `0`–`9` jump to that tenth of the video, `,` and `.` step one frame back or forward, and `<` and `>` slow down or speed up (0.75× to 2×). A short message over the picture says what changed, such as "Volume 40%", "Subtitles off" or "Speed 1.25×". All of them work in picture-in-picture too, where `F` or `Esc` returns to the full player.
- **Scroll to change the volume** anywhere over the video, in the full player and in picture-in-picture, with a mouse wheel (5% a notch) or a two-finger touchpad scroll. It works while the controls are hidden, and a short message says the new volume. Sideways scrolls are left alone. ([#12](https://github.com/denindavis01/CrustyFin/issues/12))
- **Windows media controls**: CrustyFin now shows up in Windows' media controls with the title, artwork and position of what is playing, in the player, picture-in-picture or the music player. Play/pause, next and previous keys on keyboards and headsets work, as do the media panel in the volume flyout and on the lock screen, and remotes such as KDE Connect on a phone. Next plays the next episode or track. Previous goes back to the start, and for music to the track before when near the start already. Dragging the position seeks. ([#13](https://github.com/denindavis01/CrustyFin/issues/13))
- **Picture-in-picture opens where you left it**, at the size you left it, even after restarting CrustyFin. The size carries over to a video of another shape as about the same area. If that screen is gone or has shrunk, it opens on screen anyway. On Linux with Wayland the desktop places windows, so there only the size comes back.

### Changed
- **Move picture-in-picture by dragging anywhere on it** but its buttons and scrub bar, not only along its top edge. A click on the picture still plays or pauses, and a double-click returns to the full player without leaving it paused or playing.
- **Picture-in-picture keeps the video's shape** when it opens and while you resize it from any edge or corner, so a widescreen film or a 4:3 show fills it without black bars. Windows and macOS. On Windows, snapping it to a side of the screen keeps the shape too, and it can no longer be maximized (its return button goes to the full player). It never grows bigger than its screen, and a video much taller or wider than usual gets black bars inside a window that fits instead. When the video's shape changes during playback, the window keeps its corner of the screen and stays on screen, without taking focus from another app.

### Fixed
- **Double-clicking CrustyFin's own title bar** (GNOME on Wayland) maximizes or restores the window wherever you click on the bar. Before, it only worked on the left side. A press now becomes a window move only once the pointer has moved a few pixels, so a slight movement during a double-click no longer turns it into a drag. ([#5](https://github.com/denindavis01/CrustyFin/issues/5))
- **Esc closes dialogs**: Settings, search and the other dialogs now close with Esc, as their X does. Something open inside one goes first: a click-again confirmation, the image URL box, the theme creator, or a sign-in step, which goes back a step. In Edit Metadata, Esc while typing in a field leaves the field first, so a stray press doesn't throw away your edits. First-time setup, and the profile picker when no one is signed in, have no X and stay open.
- **Player keys stop working**: after a menu closed, or after returning from picture-in-picture, the player's keys could do nothing until you clicked the video. They now always reach the player. Picture-in-picture takes the keys as soon as it opens; before, they went to the library behind it, where Space could start the video over in the main window.
- **10-second skips are exact**: the skip buttons and keys moved to the nearest keyframe, which in some files is many seconds off (a skip of 10 could move 19). They now move exactly 10 (or 30) seconds.
- **Picture-in-picture after the video changes shape**: when a video changed shape during playback, the window took the new shape but the picture and controls stayed laid out for the old one, with black bars, until you clicked it. It now redraws for its new size. The new size is also remembered.
- **Picture-in-picture stays on its screen when the video changes shape**: a big window could grow wider or taller than the screen, hiding its close button. It now shrinks to fit.
- **Picture-in-picture's hidden buttons on macOS**: while its controls were hidden, a click near a top corner of a picture-in-picture window in the background could close it, return to the full player or unpin it, instead of pausing. Hidden buttons now take no clicks.
- **Picture-in-picture no longer grows a pixel or two** each time it reopens or the video changes shape (macOS).
- **Picture-in-picture on macOS** shows its controls while the pointer moves over it, even while another app is active (before, only once you clicked it), and it can show over fullscreen apps when pinned, as the README already said. Clicking it no longer brings CrustyFin's main window forward, and returning to the full player brings CrustyFin in front of the app you were in. ([#6](https://github.com/denindavis01/CrustyFin/issues/6))
- **Paused picture-in-picture of a very wide or tall video** no longer redraws all the time, which used about a third more energy.
- **Player keys behind a dialog**: with Settings open over the player, keys such as Space and the arrows no longer pause or seek the video behind it.
- **Picture-in-picture scrub bar**: letting go of the button outside the window no longer leaves the scrub bar following the pointer.
- **Pointer in the player**: it is an arrow over the video instead of a pointing hand, and it hides when the controls do (on macOS it only changed shape before). Moving the mouse brings both back.
- **Picture-in-picture on macOS**: the window's close/minimize/zoom buttons no longer sit on top of its button for returning to the full player (it has its own close button), and it appears in Mission Control.

## [0.9.4] - 2026-12-20

### Fixed
- **Window titles on Linux**: on Wayland, the main and picture-in-picture windows now give the desktop their titles, so taskbars and window lists show "CrustyFin", or the video's name for picture-in-picture, instead of no title. On X11, titles with characters outside Latin-1, such as the dash in the picture-in-picture title, now show correctly. ([#11](https://github.com/denindavis01/CrustyFin/issues/11))
- **Linux window-list icon**: `install.sh` also installs the icon under the app's ID, so window lists that look icons up that way, such as wf-shell's, can show the CrustyFin icon instead of a generic one. Run `./install.sh` again from the new release to add it. ([#11](https://github.com/denindavis01/CrustyFin/issues/11))
- **Title bar on GNOME (Wayland)**: the title bar and resize edges CrustyFin draws for desktops that draw none now actually appear. CrustyFin assumed GNOME would draw them, and GNOME has no way to say it won't, so the app's own title bar never turned on. It now asks the desktop whether it draws decorations and draws its own when it doesn't. Picture-in-picture's resize edges appear there too. ([#5](https://github.com/denindavis01/CrustyFin/issues/5))
- **External MPV on macOS 12–14**: mpv's macOS builds need macOS 15, so on older macOS CrustyFin no longer tries to start the MPV bundled with the app, and **Settings → MPV Engine & Hardware** no longer installs one that can't run; it explains why instead. CrustyFin uses an mpv you installed another way, for example with MacPorts (`sudo port install mpv`). The in-app player is unaffected.

## [0.9.3] - 2026-12-20

### Changed
- **Much lighter on the CPU and battery**: CrustyFin now redraws only when something on screen changes, and builds less each time. In scripted tests against 0.9.2, its UI thread used about 80% less processor time on Windows. On an M1 MacBook Air its UI thread used about 70% less processor time, and the app as a whole used about 80% less energy, including about 75% less during playback.
  - **Home sitting idle** no longer redraws on every screen refresh (60 or more times a second). It redraws about seven times a second to move the carousel's progress bar, and hardly at all when the carousel is scrolled away or turned off.
  - **During playback**, the window redraws once per video frame instead of once per screen refresh, and the library hidden under the player is no longer redrawn with every frame. Picture-in-picture works the same way.
  - **Home** builds only the sections and cards near the screen. Off-screen cards and sections are replaced by space of the same size, and cards further along a row load their artwork as you scroll near them.
  - **Library pages** sort and filter only when the list or your choices change, not on every scroll frame.
  - **Memory**: in the same Mac tests CrustyFin used up to about a quarter less memory on Home, and about 5% less on library pages and during playback.
  - **Release builds** use whole-program optimization (fat LTO).

### Fixed
- **Home carousel**: when you come back to Home, its progress bar carries on where it was instead of starting over, and the last slide change no longer plays again. The carousel also waits while the player is open.
- **Player timers after closing**: closing the player or picture-in-picture now stops their background timers. Before, each one kept waking the app 20 times a second until you quit.

## [0.9.2] - 2026-12-18

### Added
- **Title bar on GNOME (Wayland)**: GNOME draws no title bar or resize borders for apps that don't draw their own, so CrustyFin now does. Drag it to move the window, double-click it to maximize, right-click it for the window menu, and resize from any edge. Other desktops keep their own title bar. ([#5](https://github.com/denindavis01/CrustyFin/issues/5))
- **Title bar while watching** in **Settings → Audio & Subtitles** (Windows): **Hide With Controls** takes the title bar away whenever the player's controls hide, for watching or streaming in a window. The picture stays where it is, and moving the mouse brings the title bar back. ([#3](https://github.com/denindavis01/CrustyFin/issues/3))
- **Linux AppImage (`CrustyFin-x86_64.AppImage`)**: single-file executable published alongside the `.tar.gz` archive (uses system `mpv` / `libmpv2`, requires `glibc 2.39+`). Launching from an AppImage makes in-app update checks offer the AppImage and mark the download executable. ([#3](https://github.com/denindavis01/CrustyFin/issues/3), [#10](https://github.com/denindavis01/CrustyFin/pull/10))
- **Linux desktop installer (`install.sh`)**: installs `crustyfin`, its icon, and a `.desktop` entry with resolved paths so desktop launchers work reliably, plus `./install.sh --uninstall` to remove them. ([#7](https://github.com/denindavis01/CrustyFin/pull/7))
- **Picture-in-picture buffering overlay**: Picture-in-Picture now shows an animated loading/buffering pill while opening or buffering a stream.

### Changed
- **Picture-in-picture on macOS** now follows you to every desktop (Space) and can sit beside a fullscreen window. Its button for returning to the main player has its own icon instead of the fullscreen one. ([#6](https://github.com/denindavis01/CrustyFin/issues/6))
- **Faster playback start**: the player starts without holding up the window, and a show's next episode comes from one request instead of a search through recommendations and the full episode list. Seek-bar previews and the episode list load once the video is playing.
- **Posters load ahead**: the first posters of Movies and Shows download in the background from Home, so the pages open with their artwork.

### Fixed
- **Subtitles** move above the seek bar while the player's controls show, and back down when they hide. ([#1](https://github.com/denindavis01/CrustyFin/issues/1))
- **Choppy scrolling** in Movies, Shows and collections: only the rows near the screen are built, so scrolling stays smooth however far down the page you go. ([#9](https://github.com/denindavis01/CrustyFin/issues/9))
- **Trackpad scrolling** over a row of cards scrolls the page unless the swipe is mostly sideways. Before, any sideways movement made the row take over.
- **Cmd+Q** quits CrustyFin on macOS from anywhere, including the player and picture-in-picture, and saves the position of what's playing first. The app menu has **Quit CrustyFin**.
- **Picture-in-picture on Linux** can be moved by dragging its top strip, and resized from its edges on GNOME.
- **Linux launch & dock grouping**: release binaries now build on Ubuntu 24.04 (`glibc 2.39+`) with a CI guard against newer `glibc` requirements, and the main and picture-in-picture windows share `com.crustyfin.desktop` so they group cleanly under the `.desktop` launcher. ([#7](https://github.com/denindavis01/CrustyFin/pull/7), [#8](https://github.com/denindavis01/CrustyFin/issues/8))
- **Animated loading screens & spinners**: the inbuilt player's stream opening/buffering spinner (`"Opening stream in MPV..."` / `"Buffering..."`), Live TV loading and channel `"Tuning…"` indicators, Media Info, Edit Images (local, remote search, and downloads), Server Test button, Edit Metadata, Profiles & Servers profile list, and Server Dashboard session loader now animate smoothly instead of sitting static.

## [0.9.1] - 2026-12-17

### Added
- **Unified Library** in **Profiles & Servers** combines libraries for the current primary profile.
  - Choose one saved profile per server, or sign in with a password or Quick Connect. The linked account and connection status appear beside each server. Switching primary profiles loads a separate set of links.
  - If you tried an earlier build with a shared list of servers, choose the linked profiles again. Your saved accounts remain available.
  - Matching titles share a card with selectable **Video Versions**, including separate items on the same server. Conflicting provider IDs stay separate. Playback, subtitles, progress and editing use the selected copy and account.
  - Libraries with the same name and type share a tab. Shows can span servers, including split seasons. Home, search, Live TV, music and playlists use the linked libraries.
  - Each server loads independently. An offline primary server no longer blocks the others. A rejected primary sign-in requires reauthentication. Removing a profile removes its links.
  - CrustyFin checks the Jellyfin instance before reusing a sign-in at a local or remote address. Admin actions require confirmed rights on the target server.
- **Watched and favorite sync** in **Settings → Audio & Subtitles** have separate per-profile switches, both on by default. Turning a switch off limits those changes to the selected server. Copies on the same server still sync. Each version keeps its own resume position. CrustyFin reports partial failures.
- **Quick Connect sign-in**: **Use Quick Connect** on a sign-in page shows a code to approve from a device already signed in, so no password is typed.
- **Seek-bar previews** in the inbuilt player: hovering over or dragging the seek bar shows the frame at that point, above the time, when the server has generated trickplay images for the version playing (Jellyfin 10.9 or later). Times past the frames the server generated show the time only.
- **Remove from Continue Watching / Next Up**: hover a card on either row and press **×**, or right-click a title and choose the matching option. Each removal shows an **Undo** button for a few seconds.
  - Removing a title from **Continue Watching** clears its resume point on the server, so other Jellyfin apps also stop listing it. Playing it again starts from the beginning. Requires Jellyfin 10.9 or later.
  - Removing a show from **Next Up** hides it on this device for the current profile, because Jellyfin can't hide shows from Next Up. The show returns when you watch another episode in any app.

### Changed
- **Profiles & Servers** replaces the profile switcher, its **Manage Servers** mode and the **Settings → Servers** tab. Open it from the server or profile name in the top bar, or from the button at the top of Settings.
  - One page lists the profiles saved on this device (the signed-in one first), your servers and the Unified Library. Switching to a saved profile takes one click. Signing in, adding a server and editing one open as pages with a Back button.
  - Adding a server goes straight to its sign-in page, which says whether signing in switches CrustyFin to that server or adds it to your Unified Library, with a button for the other choice.
  - The server form asks for one address plus an optional other address, in either order; CrustyFin works out which one is the home address.
  - **Sign out** and **Forget** ask for a second click. Adding, editing or removing a server you aren't using no longer reloads Home.
  - Admins open the server dashboard from **Dashboard** on the server's row. The server name in the top bar now opens Profiles & Servers for everyone.
- Episode details and Home banners now separate the show, season and episode with chevrons. Choose the show to open its overview or the season to see its episodes. Music pages link back to their lists and identifiable album artists.
- Use the **×** button to dismiss a dialog. Clicking outside, releasing a text selection outside, pressing Escape or using mouse Back keeps the dialog open. Quick Search now has its own **×** button.
- **Escape** closes a details page or music drill-down but no longer moves between top-level tabs. Mouse Back/Forward, `Alt+Left` / `Alt+Right` and `Backspace` still walk the full history.
- Removed the **View Series** pill from episode details pages; the clickable show name and the **Go to Series** context-menu action remain.
- The inbuilt player's software renderer (always used on macOS and Linux) renders at up to 1080p again and hands each frame over without copying it. The Windows GPU path still renders at up to 4K.
- Going Back to **Live TV** refreshes the guide when it is more than a minute old.
- External players: VLC's HTTP password now comes from the OS random number generator, VLC / MPC-HC polling uses `reqwest` (no proxy, short timeouts), and Linux MPRIS polling reuses one D-Bus connection per playback.

### Fixed
- The top bar no longer flashes **Offline** while switching profiles, and the first-run setup's address field takes typing without a click first.
- **macOS:** music and the inbuilt player work without Homebrew, and no longer fail with "Failed loading libmpv from /Applications/IINA.app/…" when IINA is installed.
  - The Mac app now includes libmpv (mpv 0.36 from [media-kit/libmpv-darwin-build](https://github.com/media-kit/libmpv-darwin-build), macOS 11 or later). When Homebrew's `mpv` is installed, CrustyFin uses that newer libmpv instead. **Settings → MPV Engine & Hardware** can install it.
  - CrustyFin no longer uses IINA's libmpv, which can only load inside IINA.
  - If a libmpv copy won't load, CrustyFin tries the next one it found. If none load, the message names the file, gives the reason and says how to reinstall it.
  - When Homebrew is missing, the libmpv installer links to brew.sh instead of failing with a generic error.
- **Windows:** the zip release includes libmpv, so music and the inbuilt player work on first launch instead of asking you to install the engine. A copy installed from **Settings → MPV Engine & Hardware** still takes priority.
- **Linux:** CrustyFin finds the libmpv that Fedora and openSUSE install in `/usr/lib64`. **Settings → MPV Engine & Hardware** shows how to install libmpv with your package manager. It no longer shows "No compatible official MPV archive found", which appeared even when libmpv was installed.
- The inbuilt player and Picture-in-Picture no longer redraw 20 times a second while paused, buffering or opening a stream.
- The archive, music and episode search boxes follow **Font Size Scaling** immediately instead of after a restart.

### Removed
- Unused custom-player branches for `.app` bundles and bare command names (Settings only accepts executable files).

## [0.9.0] - 2026-12-15

### Fixed
- **Home Next Up Thumbnail Cards**:
  - Updated the Home **Next Up** carousel to render 16:9 landscape thumbnail cards matching **Continue Watching** (preferring episode/backdrop landscape artwork over series poster crops and displaying `Series • SxxExx` metadata).
  - Suppressed progress bar and remaining-time overlays on unstarted cards with `0` playback position.

## [0.8.0] - 2026-12-15

### Added
- **External Player Progress & Completion Sync**:
  - **VLC** (Windows, macOS, Linux): Launches via `--extraintf=http` with an ephemeral loopback port (`127.0.0.1`) and per-launch HTTP Basic Auth password, handles VLC's `stopped` state after playback without overwriting saved progress to `0`, and detects near-end completion.
  - **IINA** (macOS) & **Celluloid** (Linux): Uses `iina-cli --keep-running --mpv-input-ipc-server` and `--mpv-input-ipc-server` (with Linux MPRIS2 fallback).
  - **SMPlayer / Linux MPRIS2**: Monitors `org.mpris.MediaPlayer2.Player` over session D-Bus (`zbus`) matched by child PID.
  - **MPC-HC** & **PotPlayer** (Windows): Polls MPC-HC `/variables.html` (detecting `EnableWebServer` / `WebServerPort` from portable `.ini` or registry) and PotPlayer windows via `WM_USER` `SendMessageTimeoutW`.
  - Routes custom external player binaries by executable name with `ApiKey` query preservation for non-mpv players.
- **Independent Height & Typography Controls** (**Settings → Homepage Layout**):
  - Added two independent height sliders (**Home hero height** and **Details backdrop height**, `45%–100%`) with live preview, reset buttons, and responsive compact scrim/foreground spacing.
  - Added **FONT SIZE SCALING** (`Default 100%`, `Medium 112%`, `Large 125%`, `Extra Large 140%`) scaling typography across views, details, player HUD, and modals without enlarging card grids, navigation height, or layout padding.
- **Navigation & Sort Improvements**:
  - Unified Back/Forward history stack supporting **mouse Back/Forward side buttons**, `Alt+Left` / `Alt+Right`, `Backspace`, TopNav Back, player close/PiP expand on Back, and multi-hop drilldowns (`Episode → Series`).
  - Added explicit **View Series** pill on episode details pages, resting link underline/chevron on series headers, and a **Go to Series** context-menu action on episodes.
  - Replaced click-to-cycle catalog sort buttons on Movies, Shows, and Custom collections with dropdown menus displaying all sort modes.

### Fixed
- **Inbuilt Player Sharpness & Frame Pacing**:
  - Lifted render target clamp from `1920x1080` to `3840x2160` (4K), enabled high-quality `vo=libmpv` scalers (`spline36` / `mitchell`, `dither-depth=auto`, `rgba16f` D3D11 intermediate FBO, SW `lanczos`), removed `BLOCK_FOR_TARGET_TIME` readback stalls and per-frame buffer zero-fills, switched active video redraws to VSync-locked `window.request_animation_frame()`, gated stream stat polling on Info (`I`) panel visibility, and snapped contain bounds to 1:1 physical device pixels across DPI scales.
- **Picture-in-Picture Bottom-Right Placement**:
  - Captures the main window's active display and places PiP cleanly at the bottom-right work area across monitors, DPI scales, Windows DWM invisible borders (`rcWork` + `DWMWA_EXTENDED_FRAME_BOUNDS`), macOS `visibleFrame` + floating level, and Linux (`WindowKind::Normal` to avoid WM dialog centering).

## [0.7.0] - 2026-12-13

### Added
- **Live TV Support**:
  - Added a dedicated **Live TV** view (`catalog_live_tv.rs`) with channel grid cards displaying channel numbers, logos (with text fallback), `LIVE` badges, current programme titles/episodes/time ranges, and live progress bars; refreshes guide data automatically after 60 seconds.
  - Added channel tuning via `/Items/{id}/PlaybackInfo?autoOpenLiveStream=true` with direct stream or server HLS transcode fallback, and included `LiveStreamId` and `PlaySessionId` in playback reports so Jellyfin releases the tuner when playback stops.
- **Skip Intro, Credits & Media Segments**:
  - Fetches skippable segments (`/MediaSegments/{itemId}`) from Jellyfin 10.10+ and plugins such as Intro Skipper (skipped for Live TV).
  - Shows a contextual **Skip Intro / Skip Credits / Skip Recap / Skip Preview / Skip Ad** button (`S` shortcut) inside the inbuilt player.
  - Added **Intros** settings under **Settings → Audio & Subtitles** (**Ask to Skip** / **Skip Automatically**), an **Undo** prompt after automatic intro skips, and an in-player **"Skip intros automatically?"** per-show prompt with per-show overrides editable or removable in Settings.
- **Up Next & Auto-Play Next Episode**:
  - Added an **Up Next** card inside the inbuilt player appearing at the start of end credits (or 25 seconds before the end when no credits segment exists), with a 15-second countdown, **Play now**, and **Cancel / Hide** actions.
  - Added a **Next** button in player controls and an `N` shortcut to advance immediately, rolling cleanly into the next season and skipping missing/unplayable episodes while preserving the chosen media version (e.g., 4K vs. 1080p).
  - Added **Next Episode** setting (**Play Automatically** / **Stop After Episode**) under **Settings → Audio & Subtitles**.
- **External Subtitles**:
  - Added loading of external subtitle files (`.srt`, `.ass`, `.ssa`, `.vtt`, `.sup`) in both the inbuilt player (`sub-add` using authenticated headers) and external `mpv` (`--sub-files-append` + `--sid`).
- **Episode Version Picker & Show Navigation**:
  - Added an **N VERSIONS** badge on multi-version episode cards and a **PLAY VERSION** section in the context menu for any multi-version item.
  - Made the show name clickable on episode details pages to open the show directly on that episode's season.
- **Screen Wake Lock**:
  - Added cross-platform playback wake locks (`wake_lock.rs`) to keep the display awake during inbuilt video playback and keep the system awake during inbuilt audio playback (`SetThreadExecutionState` on Windows, `IOPMAssertionCreateWithName` on macOS, XDG Desktop Portal `Inhibit` / `org.freedesktop.ScreenSaver` via `zbus` on Linux), releasing automatically when paused, stopped, or closed.
- **Crash Diagnostics**:
  - `crash.log` panic reports now capture stack backtraces (`std::backtrace::Backtrace::force_capture()`) with secrets redacted.

### Changed
- **Remote Artwork Picker (`Edit Images → Search Online Art`)**:
  - Sorts results by resolution (largest first) with a **Resolution / Votes** toggle (ties fall back to votes, score, then size; Fanart likes count as votes).
  - Displays each image's rating score and vote/like count.
  - Fetches all remote image results rather than capping at 40, paginating 60 at a time with **Show more**, uses thumbnail URLs for grid previews while applying full-resolution originals, matches preview frames to each artwork type without cropping standard poster cards, drops trailing `•` when language is absent, and displays `Size unknown` instead of `0×0`.

### Fixed
- **External Link Click Crash on Windows**: Moved `ShellExecuteW` onto a background thread in `open_external_url` to prevent re-entrant GPUI `RefCell already borrowed` panics when clicking links such as **GitHub Releases ↗**.
- **Embedded Track Numbering with External Subtitles**: Excluded external tracks when calculating embedded `mpv` audio and subtitle track IDs so external subtitles listed first by Jellyfin no longer shift embedded track selection.
- **Untagged Subtitle Selection in "Always On" Mode**: When subtitle mode is set to **Always On** and no track matches the preferred language, falls back to selecting a non-forced subtitle without a language tag.

## [0.6.0] - 2026-12-09

### Security
- Self-updater fails closed without a `SHA256SUMS.txt` entry, restricts downloads to trusted HTTPS GitHub release hosts, and caps download size.
- Moved Jellyfin access tokens out of image and stream URLs into `Authorization` headers (fixing 401 errors on Jellyfin 10.11+/12 `mpv` streams).
- Staged, PE-validated, and atomically swapped `libmpv` and `mpv` updates; disabled `ytdl`, scripts, and config in inbuilt `libmpv`.
- Hardened the release workflow with read-only default token permissions, SHA-pinned actions, and SHA-256-verified bundled `mpv` (`v0.42.0`).

### Fixed & Improved
- Paginated library queries instead of hard-capping results, added a panic hook, poison-tolerant SQLite access with in-memory cache fallback, connectivity monitoring with an offline badge, and automatic reload of failed images/pages once reconnected.
- Added ellipsis truncation, plain-text rendering of HTML/BBCode overviews, readable error messages, hidden admin-only actions for non-admin users, two-click sign-out, opaque music queue, stable Settings height, and caret placement fixes.

## [0.5.0] - 2026-12-06

### Added
- Theming engine with **System**, **Light**, and **Dark** modes, six built-in presets, custom hex theme editor, contrast/glass sliders, selectable interface fonts, and ambient backdrop color inheritance.
- Inbuilt music mini-player and updated brand logo assets.

## [0.4.0] - 2026-12-04

### Added
- Security hardening, dynamic hardware decoding (`hwdec`), public GitHub release updater, and cross-platform CI builds (Windows, macOS arm64/x64, Linux).

## [0.3.0] - 2026-12-01

### Added
- Inbuilt `libmpv` player, redesigned series layout, Picture-in-Picture mode, and UI polish.

[Unreleased]: https://github.com/denindavis01/CrustyFin/compare/v1.0.2...HEAD
[1.0.2]: https://github.com/denindavis01/CrustyFin/compare/v1.0.1...v1.0.2
[1.0.1]: https://github.com/denindavis01/CrustyFin/compare/v1.0.0...v1.0.1
[1.0.0]: https://github.com/denindavis01/CrustyFin/compare/v0.9.9...v1.0.0
[0.9.9]: https://github.com/denindavis01/CrustyFin/compare/v0.9.8...v0.9.9
[0.9.8]: https://github.com/denindavis01/CrustyFin/compare/v0.9.7...v0.9.8
[0.9.7]: https://github.com/denindavis01/CrustyFin/compare/v0.9.6...v0.9.7
[0.9.6]: https://github.com/denindavis01/CrustyFin/compare/v0.9.5...v0.9.6
[0.9.5]: https://github.com/denindavis01/CrustyFin/compare/v0.9.4...v0.9.5
[0.9.4]: https://github.com/denindavis01/CrustyFin/compare/v0.9.3...v0.9.4
[0.9.3]: https://github.com/denindavis01/CrustyFin/compare/v0.9.2...v0.9.3
[0.9.2]: https://github.com/denindavis01/CrustyFin/compare/v0.9.1...v0.9.2
[0.9.1]: https://github.com/denindavis01/CrustyFin/compare/v0.9.0...v0.9.1
[0.9.0]: https://github.com/denindavis01/CrustyFin/compare/v0.8.0...v0.9.0
[0.8.0]: https://github.com/denindavis01/CrustyFin/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/denindavis01/CrustyFin/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/denindavis01/CrustyFin/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/denindavis01/CrustyFin/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/denindavis01/CrustyFin/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/denindavis01/CrustyFin/compare/v0.2.1...v0.3.0

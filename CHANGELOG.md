# Changelog

Every version of noobify, newest first. The app's What's new window and each GitHub
release are made from this file, so they always say the same thing.

Each version has a one-line summary, then its changes under **New**, **Improved**,
**Changed** and **Fixed**. An entry is `- **Name**: one or two sentences.`

## 0.6.0-beta.5

Everything in 0.5.9, on the 0.6 beta: themes you can shape, move with the music and share, an overlay that stays on top, a redesigned listening party with a chat, and panels that fold away.

### New
- **Living Theme Studio**: Settings → Appearance puts any theme over its own background, your desktop, Clear Glass or your own picture, GIF or video. Corners, spacing, borders and fonts are yours to pick, and stay as you switch themes.
- **Themes to keep and share**: Save a look under a name, send it as one file or as a picture for a chat, and take only the parts you like from someone else's. A theme from anyone is checked before you see it, and nothing is kept until you say yes.
- **Wallpaper Engine, with your theme**: Sharing a theme over your desktop or Clear Glass links the Wallpaper Engine wallpaper you have on, and you can take it off. Whoever opens it gets a button that applies that wallpaper, or its Steam Workshop page if they don't have it.
- **A note with your theme**: Leave up to 140 letters for whoever gets it.
- **Colors and glass that move with the music**: Accents can breathe or go round the spectrum, your own backdrop can follow the kick and the beat, and Party mode does it all at once. Reduce motion rests all of it.
- **Mini player overlay**: The mini player is now a small window of its own that stays on top while noobify is open, minimized or in the tray. Pick from five layouts and five surfaces, and let clicks go through it to your game.
- **One panel for listening parties**: Who is here, the queue and the chat share one panel, and nothing in it moves as you switch. Someone asking to join shows on both tabs.
- **Party chat**: Write to the party and attach the song playing. A message shows beside whoever says it, and the chat is gone when the party ends. The host can mute someone or clear it.
- **Visualizers in the player bar**: Liquid Horizon, Pulse and VU Matrix join Wave and Bars, and all of them keep clear of the words.
- **Play on a linked phone**: Settings → Connections → Phone can play your music on a linked phone and be steered from it. It is ready for noobify's iPhone app, which is still in development.
- **Switch versions**: Settings → Updates lists the versions you can run, stable or experimental. Each is checked against noobify's own signature, and the one you pick stays.
- **Crash reports, if you want**: After a crash you can send the developer a report. You see what is in it first, and nothing is sent without your yes.

### Improved
- **Match wallpaper colors**: It now changes only the accents and a faint tint, and works behind Clear Glass too. Your glass, brightness and the colors you picked stay exactly as they were.
- **Panels that fold**: The library and the queue fold to a narrow strip and open again where you left them. In a small window they make room by themselves.
- **When YouTube limits you**: Songs and lists are limited apart, so pages keep opening while songs wait. One card says what the limit is, when it ends and what you can do.
- **No remix by surprise**: While YouTube is limited, a remix or a sped-up copy is offered by its own name and never plays in the song's place unasked.
- **Updates**: noobify looks for a new version more often without downloading the list again, retries what failed, and installs what is ready when you close it.
- **First start and tour**: You pick a look first, then where your music comes from, and the tour is four short stops.

### Changed
- **Themes offered**: The list is now Clear, Midnight, Dark, Light, Sakura, Ember and Abyss. If you wore Dusk, Moss or Nord you keep it, and it is with your saved themes.
- **Ending a party**: End party and Leave party are in the party's ⋯ menu.

### Fixed
- **Long lists**: Scrolling far past the end of a list no longer closes noobify.
- **Closing buttons**: The queue's tabs are never over its fold and close buttons.

## 0.6.0-beta.3

The new Liquid Horizon visualizer, playlists shared as one file, songs you click first, better song matching, a window that fits any size, and playback that carries on when a service goes down.

### New
- **Liquid Horizon**: A new visualizer look, the song as flowing silk that rises with each kick, in Now Playing and Theater Mode. Changing look, song or theme now glides instead of jumping.
- **Playlists as one file**: **Send as one file** in Share packs a playlist with your own MP3, FLAC and M4A files into a `.noobify` file. A friend drops it on the window, or double-clicks it on Windows.
- **Your own songs in shared links**: Switch on **Name them in the link** and a playlist link also carries your own files' titles, artists and lengths, never the files. Whoever opens it can have noobify look for them, and picks which suggestions to use.
- **Smart Play-First**: noobify no longer fetches your whole library by itself. It gets ready only what you're likely to play next, so a song you click comes first. **Settings → Playback → Getting songs ready** also has Strict Play-Only (nothing before you play it) and Background Trickle (a few songs an hour).

### Changed
- **Saved and Liked Songs**: They are kept once you've played them, and no longer download by themselves. Use **Download** on a playlist or Liked Songs to have all of it offline; pages you already downloaded stay downloaded.

### Improved
- **Song matching**: Songs are matched to the artist's own upload or official release more often, rather than a fan's copy, a live take or another edition.
- **Any window size**: The player bar, top bar, page headers and side panels make room in one steady order, down to a small 360 by 480 window, and long titles get more space on wide ones.
- **Continuous Playback Resilience**: YouTube and SoundCloud now track health independently, broken tracks are quarantined for the session, and if both services go down the player seamlessly continues with your local and banked songs while probing recovery in the background.
- **Retry & Skip Controls**: Manually started songs that fail show the real reason alongside Retry and Skip, and automatically move on after a repeat failure instead of stalling playback.
- **Quicker Starts & Imports**: On a slow connection a clicked song starts up to a second sooner, more while others download, and one noobify got ready starts almost at once. Matching a large imported playlist writes far less to your drive.
- **Video & Download Diagnostics**: Music video failures now report which stage stopped them and write full error details to the log.

### Fixed
- **Songs that never started**: A song whose decoder stopped partway no longer leaves playback waiting, and M4A songs no longer fail for starting too early.
- **Theme backdrops**: Backdrop pictures fade in and out when you change theme, instead of appearing or vanishing at once.
- **YouTube Error Messages & Failover**: Age-gated, private, removed, geo-blocked, and members-only YouTube uploads no longer tell you to sign in to YouTube from the account menu, and automatically fall through to playable uploads cleanly.
- **SoundCloud Stream Recovery**: SoundCloud tracks that hit a missing initial fragment automatically retry once with a fresh stream playlist.
- **Windows Audio Device Stability**: Sound device queries now stay on one persistent thread and populate the Audio popover in the background, fixing intermittent Windows test and device-query crashes.

## 0.6.0-beta.1

Shareable Stats Cards and Party Recaps, Taste Match with Blend Queue in parties, end-to-end encrypted Phone Sync, keyboard & focus polish across all 11 themes, and sharper Search and Artist rankings.

### New
- **Shareable Stats Cards & Party Recaps**: Turn your listening stats (week, year, or all-time) or a Party Recap into an unlisted shareable web card, or save a poster in post, wide, or story format across seven skins.
- **Taste Match & Blend Queue**: Open a friend's stats card in a listening party to see how much of your taste overlaps and queue a blended mix together.
- **End-to-End Encrypted Phone Sync**: Pair a phone from **Settings → Phone** with a QR or pairing code so your library syncs end-to-end encrypted without ever uploading your local audio files.

### Improved
- **Keyboard Navigation, Focus & Scrolling**: Consistent focus rings across every control, keyboard support for segmented controls, smooth touchpad scrolling, saved scroll positions per page, and reduced-motion support.
- **Control States & Contrast**: Controls stay steady on hover, press, and focus with readable contrast across all eleven themes.
- **Theater Mode Visuals**: The audio visualizer stays live behind the entire Theater window with its own lyric wash for better readability.

### Fixed
- **Search & Artist Pages**: Famous songs now outrank lesser-known artists sharing the same name, empty artists without releases are no longer promoted as top results, and artists without listed best-known songs fall back to their newest release cleanly.

## 0.5.9

Themes you can shape, move with the music and share, an overlay that stays on top, a redesigned listening party with a chat, and panels that fold away.

### New
- **Living Theme Studio**: Settings → Appearance puts any theme over its own background, your desktop, Clear Glass or your own picture, GIF or video. Corners, spacing, borders and fonts are yours to pick, and stay as you switch themes.
- **Themes to keep and share**: Save a look under a name, send it as one file or as a picture for a chat, and take only the parts you like from someone else's. A theme from anyone is checked before you see it, and nothing is kept until you say yes.
- **Wallpaper Engine, with your theme**: Sharing a theme over your desktop or Clear Glass links the Wallpaper Engine wallpaper you have on, and you can take it off. Whoever opens it gets a button that applies that wallpaper, or its Steam Workshop page if they don't have it.
- **A note with your theme**: Leave up to 140 letters for whoever gets it.
- **Colors and glass that move with the music**: Accents can breathe or go round the spectrum, your own backdrop can follow the kick and the beat, and Party mode does it all at once. Reduce motion rests all of it.
- **Mini player overlay**: The mini player is now a small window of its own that stays on top while noobify is open, minimized or in the tray. Pick from five layouts and five surfaces, and let clicks go through it to your game.
- **One panel for listening parties**: Who is here, the queue and the chat share one panel, and nothing in it moves as you switch. Someone asking to join shows on both tabs.
- **Party chat**: Write to the party and attach the song playing. A message shows beside whoever says it, and the chat is gone when the party ends. The host can mute someone or clear it.
- **Visualizers in the player bar**: Liquid Horizon, Pulse and VU Matrix join Wave and Bars, and all of them keep clear of the words.
- **Play on a linked phone**: Settings → Connections → Phone can play your music on a linked phone and be steered from it. It is ready for noobify's iPhone app, which is still in development.
- **Switch versions**: Settings → Updates lists the versions you can run, stable or experimental. Each is checked against noobify's own signature, and the one you pick stays.
- **Crash reports, if you want**: After a crash you can send the developer a report. You see what is in it first, and nothing is sent without your yes.

### Improved
- **Match wallpaper colors**: It now changes only the accents and a faint tint, and works behind Clear Glass too. Your glass, brightness and the colors you picked stay exactly as they were.
- **Panels that fold**: The library and the queue fold to a narrow strip and open again where you left them. In a small window they make room by themselves.
- **When YouTube limits you**: Songs and lists are limited apart, so pages keep opening while songs wait. One card says what the limit is, when it ends and what you can do.
- **No remix by surprise**: While YouTube is limited, a remix or a sped-up copy is offered by its own name and never plays in the song's place unasked.
- **Updates**: noobify looks for a new version more often without downloading the list again, retries what failed, and installs what is ready when you close it.
- **First start and tour**: You pick a look first, then where your music comes from, and the tour is four short stops.

### Changed
- **Themes offered**: The list is now Clear, Midnight, Dark, Light, Sakura, Ember and Abyss. If you wore Dusk, Moss or Nord you keep it, and it is with your saved themes.
- **Ending a party**: End party and Leave party are in the party's ⋯ menu.

### Fixed
- **Long lists**: Scrolling far past the end of a list no longer closes noobify.
- **Closing buttons**: The queue's tabs are never over its fold and close buttons.

## 0.5.8.1

Fixes for 0.5.8.

## 0.5.8

Updates signed by noobify, another version of a song heard sooner, and playlists and saved songs brought over from Spotify's own export.

### New
- **Spotify's export, whole**: Importing the data Spotify sends you now brings your playlists and saved songs along with your listening history, from the `.zip`, its unpacked folder or a single file of it.

### Improved
- **Signed updates**: From this version on, noobify takes an update only when it is signed with noobify's own key and comes from noobify's own downloads.
- **Choose a version**: Another version of a song starts sooner, and the player bar says it is coming while the old one plays on. Explicit and clean versions are told apart in the list.
- **Song matching**: The artist's own official audio or video, at the record's length, comes before other copies. With music videos off, a song plays its studio record before its official video.
- **When YouTube says no**: noobify stops trying a way in that YouTube keeps refusing and goes straight to the one that works, so songs start with less waiting.
- **Safer listening parties**: Songs and links sent by others in a party are checked piece by piece before noobify uses them, and pictures too large to be covers are turned down before they are opened.
- **Lighter Home**: With nothing played yet, Home asks YouTube for far less.

### Changed
- **Skyline theme**: It is gone. If you wore it, noobify opens in Clear on Windows 11 and in Midnight elsewhere; every other theme stays as it was.
- **Companion apps**: An app on your PC that shows what noobify is playing now has to read a key only your account can open. One that isn't updated for this shows nothing until it is.

### Fixed
- **Versions chosen quickly**: Picking one version after another always ends on the last one picked.
- **Pasted Spotify links**: Without Spotify connected, a pasted link offers to connect or to import a file instead of a "Try again" that never worked.
- **Skipped downloads**: A song let go of just as its download began no longer goes on downloading in the background.

## 0.5.7

The new Liquid Horizon visualizer, playlists shared as one file, stats cards and party recaps to share, a window that fits any size, and playback that carries on when a service goes down.

### New
- **Liquid Horizon**: A new visualizer look, the song as flowing silk that rises with each kick, in Theater Mode and a redesigned Video Mode. Changing look, song or theme now glides instead of jumping.
- **Playlists as one file**: **Send as one file** in Share packs a playlist with your own MP3, FLAC and M4A files into a `.noobify` file. A friend drops it on the window, or double-clicks it on Windows.
- **Your own songs in shared links**: Switch on **Name them in the link** and a playlist link also carries your own files' titles, artists and lengths, never the files. Whoever opens it can have noobify look for them, and picks which suggestions to use.
- **Shareable Stats Cards & Party Recaps**: Turn your listening stats (week, year, or all-time) or a Party Recap into an unlisted shareable web card, or save a poster in post, wide, or story format across seven skins.
- **Taste Match & Blend Queue**: Open a friend's stats card in a listening party to see how much of your taste overlaps and queue a blended mix together.
- **End-to-End Encrypted Phone Sync**: **Settings → Connections → Phone** links a phone with a QR or pairing code, so your playlists and liked songs sync end-to-end encrypted and your audio files are never uploaded. It is ready for noobify's iPhone app, which is still in development.
- **Sort by two columns**: Shift+click a second column header in a song list, or pick **Then by** in its Sort menu, for orders like Album by Artist.

### Improved
- **Continuous Playback Resilience**: YouTube and SoundCloud now track health independently, broken tracks are quarantined for the session, and if both services go down the player seamlessly continues with your local and banked songs while probing recovery in the background.
- **Retry & Skip Controls**: Manually started songs that fail show the real reason alongside Retry and Skip, and automatically move on after a repeat failure instead of stalling playback.
- **Getting songs ready**: Smart Play-First and Background Trickle, new in 0.5.6 beside Strict Play-Only, now also hold off while YouTube is having trouble, so the song you click still comes first.
- **Any window size**: The player bar, top bar, page headers and side panels make room in one steady order, down to a small 360 by 480 window, and long titles get more space on wide ones.
- **Where a song is from**: The YouTube, SoundCloud, Spotify and Local badges line up in a column of their own, each with its own icon.
- **Keyboard Navigation, Focus & Scrolling**: Consistent focus rings across every control, keyboard support for segmented controls, smooth touchpad scrolling, saved scroll positions per page, and reduced-motion support.
- **Control States & Contrast**: Controls stay steady on hover, press, and focus with readable contrast across all eleven themes.
- **Theater Mode Visuals**: The audio visualizer stays live behind the entire Theater window with its own lyric wash for better readability.
- **Video & Download Diagnostics**: Music video failures now report which stage stopped them and write full error details to the log.

### Fixed
- **Search & Artist Pages**: Famous songs now outrank lesser-known artists sharing the same name, empty artists without releases are no longer promoted as top results, and artists without listed best-known songs fall back to their newest release cleanly.
- **Theme backdrops**: Backdrop pictures fade in and out when you change theme, instead of appearing or vanishing at once.
- **SoundCloud Stream Recovery**: SoundCloud tracks that hit a missing initial fragment automatically retry once with a fresh stream playlist.

## 0.5.6

A stability update: songs you click come first after a large import, YouTube's hourly limit lasts longer, and songs are matched to their official release more often.

### Improved
- **Large libraries**: noobify no longer fetches your whole library by itself. It gets ready only what you're likely to play next, so a song you click comes first, also right after a big Spotify import.
- **Getting songs ready**: **Settings → Playback → Getting songs ready** picks between Smart Play-First (the default), Strict Play-Only (nothing before you play it) and Background Trickle (a few songs an hour).
- **Quicker starts & imports**: A clicked song starts as soon as enough of it has arrived, and matching a large imported playlist writes far less to your drive.
- **Song matching**: Songs are matched to the artist's own upload or official release more often, rather than a fan's copy or another edition.

### Changed
- **Saved and Liked Songs**: They are kept once you've played them, and no longer download by themselves. Use **Download** on a playlist or Liked Songs to have all of it offline; pages you already downloaded stay downloaded.

### Fixed
- **Songs that never started**: A song whose decoder stopped partway no longer leaves playback waiting.
- **YouTube videos that are gone**: Age-gated, private, removed, blocked and members-only uploads give way to one that plays, are asked for only once, and no longer tell you to sign in from the account menu.
- **Audio popover**: The list of sound devices loads in the background, so a slow sound driver can't freeze the window.

## 0.5.5

Crates with real covers, Auto (DJ) and Playlist Mix, unified song menus across every page, 11 themes with a color customizer, native macOS and Linux builds, and steadier listening parties.

### New
- **Crates**: Formerly The Dig, Crates has a new storefront, compact filters, unique record sleeves, and real four-cover collages preloaded for the shelf in view as you browse.
- **Auto (DJ), Crossfade style & Flow shuffle**: Pick **Fade**, **Bass Swap**, **Overlap**, **Rise**, or **Auto (DJ)** in **Settings → Playback → Crossfade style** for beat-locked tempo glides and sample-exact transitions; **Flow shuffle** orders your shuffled queue for smooth tempo and key continuity.
- **Playlist Mix**: Give any playlist custom DJ transitions from its Mix bar with an inline seam editor, local **Preview**, shareable Mix links, and synced **Listening party Mix** blends.
- **Four new mood themes & Theme colors**: **Dusk**, **Sakura**, **Moss**, and **Nord** bring the lineup to 11 themes, alongside **Theme colors** in Settings to pick any accent or customize every color slot with contrast checks and shareable theme codes.
- **Native macOS and Linux builds**: Native builds for Apple Silicon Macs (unsigned preview) and x86_64 Linux are now published alongside Windows, using each system's keyring, media controls, fonts, and wording.
- **Word-aligned lyrics**: Lyrics line up word by word in the language sung.

### Improved
- **Song menus everywhere & library UX**: Every song row, card, queue item, search result, stats row, and the player bar now share one heart button and `⋯` / right-click menu; plus multi-disc album groupings, recent searches with one-click clear, explicit badges, Quick Grid play buttons, **Add to queue** / **Play next** for whole playlists and albums, saving albums to your library without Spotify, and offline artist pages.
- **Account menu & Profile card**: Click your picture in the Account menu to change it directly, or your name to jump straight into **Edit profile** in Settings' **Account** chapter, with an aligned Profile card and uniform controls.
- **Listening Stats & Party Recap**: Cleaner layouts, readable contrast, grouped figures, and **Copy PNG** on Party Recap; skips under 30 seconds are now left out of recap counts, chapters, peaks, and past-party totals.
- **Resumable playlist folder exports**: Interrupted portable playlist exports offer one-click **Continue export**, skip songs already on disk, and resume in place without nesting folders.
- **Refreshed tour & shortcut sheet**: The 11-step onboarding tour covers 0.5.5's features and lights only what is on screen, and the shortcut sheet lists Settings search, Escape, video double-click, volume scroll wheel, and only the global hotkeys supported on your system.

### Changed
- **Unified Spotify playback**: Legacy direct Spotify streaming has been removed; Spotify songs now play through the same engine as everything else so they load faster and work with Crossfade, Auto (DJ), Playlist Mix, Flow shuffle, EQ, the song bank, and Listening Party Mixes.
- **Default theme off Windows 11**: Fresh installs on systems without Windows 11's frosted glass start in **Skyline** instead of **Clear**.

### Fixed
- **Listening party sync & host handover**: A dropped host now triggers the grace timer and hands the party to the next member cleanly; guests wait for the room's song before firing an Auto (DJ) blend and are no longer put out of a party by a pause the party itself made.
- **Auto (DJ) & Mix reliability**: Fixed beat-lock and tempo-glide edge cases, audio device switches during armed blends, short-track trims, and Repeat All single-song blends.
- **Repeated "Playlist ·" subtitles**: Playing from **Jump back in** no longer stacks extra `Playlist ·` prefixes onto headers or play history.

## 0.5.4-beta.5

Resumable playlist folder exports that never nest folders or re-download existing songs, plus a fix for repeating "Playlist ·" subtitles.

### Improved
- **One-click Continue export**: If a playlist folder export is cancelled or your PC turns off mid-export, reopening that playlist now shows a **Continue export** button that picks up right where you left off and shows how many songs are already exported and skipped.
- **No nested export folders**: Picking an existing exported playlist folder directly (instead of its parent folder) now resumes in place and skips already-exported songs instead of creating a nested folder inside it.

### Fixed
- **Repeated "Playlist ·" subtitle**: Opening a playlist, album, or radio from **Jump back in** and playing from it no longer stacks extra `Playlist ·` prefixes onto the header or play history (existing histories self-heal automatically).

## 0.5.4-beta.4

Spotify songs load faster and work with Crossfade, Mix and Auto (DJ), with better song matching and a newer yt-dlp.

### Improved
- **Better song matches**: When no search result really fits a song, the fallback guess is no longer kept as its match for 30 days, so the next play looks again.
- **Clean stays clean**: A song Spotify marks as clean now plays its clean record, and an explicit one still plays the explicit record.

### Changed
- **Spotify songs play like everything else**: Streaming Spotify Premium directly through librespot is deprecated and now off for everyone, including after updating. Spotify songs load faster and work with Crossfade, playlist **Mix**, **Auto (DJ)**, **Flow shuffle**, EQ and loudness, the song bank and listening party Mixes.

### Fixed
- **Newer yt-dlp**: noobify now comes with yt-dlp 2026.12.06, which fixes solving YouTube's JavaScript "n" challenge (yt-dlp #18123).

## 0.5.4-beta.3

Auto (DJ) transitions with beat-locked tempo glide, sample-exact handover, and Flow shuffle.

### New
- **Auto (DJ)**: Pick **Auto (DJ)** in **Settings -> Playback -> Crossfade style** or in any playlist's **Mix** bar to automatically analyze cached intro/outro edges (BPM, beat grid, bass, key, and silence trim) and choose the best transition style and beat-aligned timing per pair — pre-banking only **Up Next #1** ahead of time, while custom seams always win.
- **Beat-locked tempo glide**: When two songs are within 6% BPM (including half/double-time), a smooth zero-allocation cubic tempo glide keeps kicks locked together across the entire blend and lands cleanly at native speed. Larger BPM jumps use filter-wash **Rise**, **Fade**, or **No blend** without stretching vocals.
- **Flow shuffle**: Shuffling with **Auto (DJ)** enabled now orders your upcoming queue for smooth BPM and Camelot key continuity using cached tracks, without touching your playlist's saved order (toggleable in **Settings -> Playback**).

### Improved
- **Sample-exact deck handover**: Armed transitions now start on the exact audio frame instead of a wall-clock timer, eliminating timer jitter on beat-matched blends.
- **Shareable Auto Mix**: Shared playlist links now carry `"auto"` Mix settings cleanly (alongside `noobify-relay` validation) and Listening Parties broadcast the resolved transition so all guests hear Auto (DJ) blends in sync.

## 0.5.4-beta.2

Better Mix transitions, global Crossfade style in Settings, shareable Mix playlists, and shuffle/duration fixes.

### New
- **Global Crossfade style**: Choose **Fade**, **Bass Swap**, **Overlap**, or **Rise** right under Crossfade in **Settings -> Playback**, used across queues, Repeat One, and Listening Parties whenever a playlist's own Mix doesn't override it.
- **Shareable Mix playlists**: Sharing a Mix-enabled playlist now includes its transitions in the link so friends hear your Mix immediately on play and keep it when saving to their library.

### Improved
- **Upgraded Mix DSP**: Replaced the static Rise filter with a true logarithmic resonant filter sweep and outgoing wash-out, eliminated a 220 Hz phase dip in Bass Swap, added smooth S-curve easing to Fade, and eased mid-range crowding in Overlap.
- **Cleaner Mix bar**: Removed the redundant Hard Cut choice from the playlist Mix bar and relabeled per-seam cuts to **No blend**.

### Fixed
- **Track end timing**: Reconciled playbar, seeking, and seam Preview with the real cached audio length so songs no longer play past the end of the progress bar when metadata is shorter than the file.
- **Shuffled Mix & live re-plan**: Shuffled and Smart Shuffle playlists now keep their Mix bar default between songs, and toggling Shuffle, Repeat, or editing Up Next immediately re-plans the upcoming transition.

## 0.5.4-beta.1

Playlist Mix (experimental): DJ-style transitions between a playlist's songs, heard in sync by everyone at a listening party.

### New
- **Playlist Mix (experimental)**: Give any playlist DJ transitions from its new Mix bar, choosing for each seam between two songs one of five real-time blends (**Fade**, **Bass Swap**, **Overlap**, **Rise** or **Hard Cut**) in an inline seam editor. **Preview** plays a seam on its own lane from songs already on your computer, using no YouTube checks and leaving your queue alone, and every Mix is saved in `transitions.json`.
- **Listening party Mix**: The host sends a short cue for each transition, so guests warm up the next song early and hear the host's crossfades and Mix blends on the beat, together. Guests on 0.5.3 or earlier still play along as before.

### Improved
- **Seam editor polish**: The inline seam editor no longer overflows the playlist, and the seam pills between songs are spaced evenly.

### Fixed
- **Feedback drawer**: Cancelling a report or hitting an error now leaves the Feedback drawer in a clean state, ready to try again.
- **Reliability**: Wider offline test coverage for the listening-party relay and noobify.xyz.

## 0.5.3

Crossfade: songs blend smoothly into the next, and Repeat One blends a song into itself.

### New
- **Crossfade**: Settings → Playback → Crossfade (Off to 12 s) fades each song out as the next fades in, at an even loudness all the way through, and the slider takes effect on the song playing. Songs of an album played in order stay gapless, and listening parties, music videos and songs that are short or not fully loaded yet play one after the other as before.
- **Repeat One crossfade**: With Crossfade on and Repeat One, a song blends smoothly back into its own start, straight from the audio already on your computer with nothing fetched again.

## 0.5.2

Move your offline songs and cache to another drive, with clearer names for where songs are stored and where exported files go.

### New
- **Move offline & cache storage**: Settings → Library → Offline & cache storage → Move… puts your offline songs and cache on another drive. noobify checks there is enough free space first, copies and verifies every file before removing the original, and brings over any song that was in use a little later.

### Improved
- **Disconnected drives**: If the drive holding your offline songs is unplugged, downloads wait and noobify says why. It never quietly starts filling C: instead.
- **Clearer storage names**: Settings → Library now lists Offline & cache storage and Exported song files (MP3/WAV) separately, and the Download free-space warning names the drive it is about.

### Fixed
- **Export folder**: Changing your export folder in Settings now applies to playlist exports too, clearing any older folder remembered for them, and saving a single song somewhere else no longer changes your Settings default.

## 0.5.1

Send feedback from inside noobify, music video lyrics that stay lit through the whole song, and steadier video alignment.

### New
- **Send feedback**: A form in Settings → Updates, and a Report link on real error notices, sends a bug report or idea straight from noobify. Technical details are optional, scrubbed of anything personal and shown word for word before you send, and Copy report works offline.

### Improved
- **Music videos and lyrics in sync**: Timed lyrics stay lit through verses whose mix differs slightly from the studio track, while true skits, intros and stretches past the song's end still step aside. Music videos lined up before re-check once in the background when played.
- **Update checks**: noobify names its version when it checks for an update, so releases can be counted in aggregate. No IP address, ID or tracking is stored.

### Fixed
- **Music video alignment**: Videos no longer jump to false two-bar loop scenes, and lyrics no longer blink off on timing adjustments under two seconds.

## 0.5.0

The first stable 0.5.0, everything since 0.4.5 in one: listening parties that outlive their host with invite links, reactions and recaps, a redesigned Settings, Search and Home, smart shuffle and radio from anything, offline mode and music folders, music videos and lyrics in sync, and a player that keeps playing when YouTube or Spotify hold back.

### New
- **Listening parties, grown up**: A party outlives its host (the member there longest takes over), invite links let friends straight in or ask you first, pasting a party link into Search joins it, and an invite opens a page on noobify.xyz showing what's playing. Updating noobify mid-party brings you back into the same party.
- **Reactions and party recaps**: Hearts and emoji float up for everyone, and leaving a party shows a recap told in chapters: who came, the DJ who picked the most, the anthem, the peak, songs saved and every song played with its reactions, with **Copy** and **Save PNG**.
- **Smart shuffle**: The shuffle button goes off, shuffle, smart shuffle. Suggestions like the playlist are mixed in every few songs, marked with a sparkle in Next up, leaving out songs you recently skipped.
- **Radio from anything**: Start a radio from any song, album, playlist, Liked Songs or crate. It plays songs like the list's, never the list's own, and keeps going as you scroll.
- **Offline mode and music folders**: Songs on your PC and downloaded songs keep playing when the internet goes (or with **Work offline** on), and folders you pick or drop onto noobify are kept in step, each with a playlist of its own.
- **A new first screen and tour**: Sign in with Spotify, continue without it, or use noobify offline, then a skippable tour over the real window that shows radio and the handy things worth knowing.
- **Share and move playlists**: Share a playlist as an unlisted link that lasts an hour to 30 days, export one as a folder of MP3, original or WAV files with an `.m3u8`, and import Apple Music, CSV, M3U, exported folders or your Spotify streaming history. What you import stays on your PC.
- **Music video audio**: A setting in Settings → Playback (**Auto**, **Always studio** or **Always video**) for every song without its own Sync choice. On Auto, a Spotify Premium song under a music video that lines up cleanly plays the record you have saved, so an explicit song stays explicit under a clean video.
- **Player-bar Audio popover**: Switch output devices (falling back to System default if one is unplugged), tune the 10-band EQ and set audio delay right beside Volume.
- **Downloads panel**: See what's downloading now, what's next and what couldn't be fetched, with Pause, Try again and Remove, and a ring showing how many of a list's songs are on this PC.
- **Follow any artist, one page each**: YouTube channels and SoundCloud profiles can be followed, with Artist radio and pages of their own, and an artist with accounts on several services gets one page, joined only on hard evidence.
- **Make it yours**: Interface size (Default, Large, Larger), the Clear theme, sortable and filterable song lists, compact lists, pinning to Your Library, renaming playlists in place, Save Crates, and Windows taskbar hover controls.
- **Go back to an older version**: From Settings, starting with 0.5.0.
- **Licence and credits**: noobify is licensed under the GPL-3.0, with its credits and attributions in the README.

### Improved
- **Settings, redesigned**: One scrolling page with a chapter rail, live search across every setting, card sections and segmented controls.
- **Search and Home**: Search leads with a Top Result card beside a blended Top 8 from Spotify, YouTube and SoundCloud, shows results as each source answers, finds the artist you meant from a close spelling, and brings up artists' cards. Home gains a Quick Grid and an **On repeat** shelf, and its rows ask YouTube a fraction as often.
- **Recommendations that learn**: For You, smart shuffle, Autoplay, Radio and the Dig learn from your listens, skips and removals on your PC, leave out slowed, sped-up and nightcore edits, and blend in fitting YouTube and SoundCloud uploads. **Not interested** is in every song menu.
- **Music videos and lyrics in sync**: The right video for the song, lined up to the millisecond and starting with the song. Lyrics follow cuts and scenes, switching between the song's and the video's sound carries on without a break, and the **Sync** popover sets each song's source and timing, with **Wrong video?** and **Wrong lyrics?** to put things right.
- **Clean vs. explicit versions**: Matching recognises explicit records from Spotify and Deezer's marks, puts clean, censored and radio-edit videos behind the real one, and looks for a song's audio on regular YouTube and SoundCloud. Songs matched before heal on their own.
- **Shuffle and repeat**: Shuffle keeps one artist from playing twice in a row and brings back songs you haven't heard in a while, repeat all loops only the playlist, and both are remembered between starts.
- **Now Playing and the visualiser**: The visualiser glows behind every page and grows into Now Playing, follows speaker and headphone switches, works for Spotify songs, and defaults to Aurora. Lyrics are sized to your font and window, and narrow windows get a queue drawer and a full-screen video HUD.
- **Gentler on YouTube**: noobify paces itself across the whole app, reuses answers it already has, keeps a few of each hour's checks for the song you're playing, and holds its hourly limits across restarts.
- **Updates and downloads**: Downloads and updates come from noobify's own downloads, every release has its notes at noobify.xyz/releases, noobify checks for an update on every launch, and a banner offers **Restart to update** when one is ready.
- **Large Spotify libraries on first start**: While a big library is still syncing, the song you click plays first and promptly, and songs Spotify streams to your Premium account are never fetched from YouTube ahead of time.
- **Memory**: Everyday memory stays under 100 MB, a music video's decoding memory is given back when you stop watching, and Settings shows the same memory figure as Task Manager.
- **One look everywhere**: One song menu on every song, popovers and dialogs that look alike and close with a click outside or Escape, status toasts above the player bar, and long titles shown in full on hover.

### Changed
- **Shortcuts**: Shortcuts that work from any app are now Ctrl+Alt+F6 (play/pause), F7/F9 (previous/next) and F10/F11 (volume), so they no longer clash with Windows Magnifier, VS Code or AltGr keyboards. Keys you already picked stay.
- **Your Discord status while hosting**: Friends see the Listen along and Join party buttons, which open the party's page; your invite link still lets people straight in.
- **Spotify**: noobify asks Spotify for reading and playing only.
- **Drag to queue**: Songs are added to the queue from the song menu or a right-click, no longer by dragging.
- **New look for new listeners**: Fresh setups start on the Clear theme with the visualiser on and **Normal (-14 LUFS)** volume levelling. Your own choices stay as they are.

### Fixed
- **YouTube limits**: While YouTube is holding noobify back, nothing more is asked of it, a song you click plays from SoundCloud, Spotify or your own files on the first try, and playback recovers quickly once the limit lifts.
- **Songs that loaded forever**: Every download and web request gives up in time and says why, dead SoundCloud streams fail fast, failed auto-played songs move on with a notice, and a stuck song is tried again later.
- **Spotify playback**: Songs no longer play silently after you change speakers, a song Spotify refuses plays from your saved copy or YouTube at once, and if Spotify keeps refusing, noobify leaves it alone a few minutes before trying again.
- **Downloaded songs kept**: Spotify songs you downloaded, liked or kept on this PC stay in the song bank, and clearing covers keeps your saved and Liked Songs.
- **Music videos on slow connections**: A video still downloading is no longer marked failed after a few seconds, and one that couldn't be looked up in a busy moment is looked up again later.
- **Privacy and safety in parties**: A song from the host's own files never reveals where it is on their PC, nobody in a party can make your noobify fetch an address of theirs, no web page can control noobify, and each listener's token is bound to them.
- **Nothing you make is lost**: Not to two saves at once, a busy file, an unreadable library, or a download in progress.
- **Lyrics, stats and search**: Synced lyrics stay in time with what you hear, artists with a comma in their name are one artist in your stats, and Earth no longer brings up Earth, Wind & Fire.

## 0.5.0-beta.20

Overhauled Settings, recommendations, music-video/lyrics sync, and app-wide popovers, moved audio matching completely off YouTube Music, and added a player-bar Audio/EQ popover, narrow-window queue drawer, and full-screen video HUD.

### New
- **Redesigned Settings**: One continuous scrolling page with a chapter rail, sticky live search across every setting, card sections, segmented controls, and a single **Library → Import** row.
- **Player-bar Audio popover**: Switch output devices (with automatic fallback to System default if unplugged), toggle or tune the 10-band EQ, and adjust audio delay right beside Volume.
- **Continuous local taste model & YT/SoundCloud blender**: For You, Smart Shuffle/Autoplay, and Radio/Dig now learn continuously from listens, skips, and **Remove from queue** locally, filter slowed/reverb/sped-up/nightcore/8D edits, blend relevant YouTube and SoundCloud uploads with zero extra YouTube checks, and let you review or forgive cooled-down songs in Settings (**Show / Forgive**).
- **Narrow-window queue drawer & full-screen video HUD**: Queue slides out cleanly as a drawer on compact windows, and full-screen music videos now show an auto-hiding HUD with title card and play/pause.
- **Truncated title hover tooltips**: Long song, artist, and playlist names reveal their full text cleanly on hover.

### Improved
- **Music-video & lyrics sync**: Audio switches to a music video's own sound only while the window is focused on Now Playing (after a short dwell with a live frame), lyrics follow a unified waveform-first sync clock across intros, scenes, cuts, and outros, and the redesigned **Sync** popover adds a 3-way **Auto / Song / Video** source switcher, keyboard+hold steppers, and working **Wrong video?** / **Wrong lyrics?** recovery.
- **Unified popovers, modals & Party Recap**: All centered dialogs now share consistent modal chrome and dimmed backdrops, app-wide status toasts float cleanly above the player bar on every page, playlist pickers gain case-insensitive search without closing on clicks inside, and Party Recap adapts cleanly to narrow windows with **Copy** and **Save PNG**.
- **Default look & loudness**: App-wide visualiser is enabled by default for fresh setups, and **Normal (-14 LUFS)** volume levelling is peak-safe.

### Changed
- **Regular YouTube + SoundCloud audio matching**: Audio lookup and **Choose a version** now match directly against regular YouTube uploads and SoundCloud (completely off YouTube Music), scoring authoritative artists cleanly across diacritics and symbols, ranking explicit studio originals over clean/radio edits and covers, and deduplicating **Choose a version**.

### Fixed
- **Listening Stats**: Ranked artists and albums open their pages reliably without stale-click races, **On repeat** plays its song, opening a day scrolls into view, duplicate listens play from the clicked entry, and year-chip deltas compare against the prior year.
- **Popups, overlays & cache safety**: Fixed 6 `Esc` double-action bugs, stale cross-page **Share** popovers, **Wrong lyrics?** returning cached disk lyrics, **Clear covers** preserving saved/Liked Songs snapshots, **Not interested** holding everywhere (while sparing liked songs and saved crates), and per-monitor DPI validation for pinned windows.

## 0.5.0-beta.19

Rebuilt Search and Home with a cross-source blend, added Apple Music/CSV/M3U & Spotify history imports, Windows taskbar hover controls, Like/Save Crates, and major SoundCloud & playback reliability fixes.

### New
- **Taskbar hover controls**: Hovering Noobify on the Windows taskbar now shows Previous, Play/Pause, and Next controls that stay in sync with playback.
- **Apple Music, CSV, M3U & Spotify history imports**: Import Apple Music `Library.xml`, Apple Privacy exports, CSV/M3U playlists, or Spotify streaming history exports directly via Settings or drag-and-drop (all kept locally on your PC).
- **Save Crates**: Heart crates while digging to pin them to a **Saved crates** shelf at the top of Your crates.

### Improved
- **Search & Home overhaul**: Search now leads with a redesigned Top Result card beside a relevance-blended Top 8 Songs list across Spotify/Catalogue, YouTube, and SoundCloud, followed by separate **From YouTube** and **From SoundCloud** rows with source-filtered **Show all** and instant two-paint loading. Home gains a `2×3` Quick Grid and an **On repeat** (`4w / 6m / All`) shelf.
- **Not interested everywhere**: Available in every non-liked song menu (including the player bar with automatic skip when currently playing, Now Playing, Search rows/tiles, Crates, and Queue), plus a quick hover dismiss button on Dig, Radio, and Crate rows.
- **Cleaner artist results**: Blank stub artists with no picture under 25 fans (and pictured micro-stubs under 5 fans) are filtered out so the real artist shows up first.

### Fixed
- **SoundCloud playback & limits**: Dead SoundCloud streams now fail fast (~15 s instead of ~66 s) with accurate SoundCloud messages, transient timeouts no longer hide playable SoundCloud tracks permanently, and SoundCloud rate limits no longer lock out YouTube playback.
- **Playback reliability**: A failed preload of the next Spotify song no longer skips or restarts the current song; undecodable files no longer spin on Repeat one; when Spotify is unreachable, banked songs play from your PC and un-banked tracks fall back to YouTube; failed auto-played songs in Queue, Radio, Dig, or Autoplay now advance with a notice (stopping after 3 failures in a row); and clicking a song deep in Up Next scrolls the queue back to the top.
- **Working browser links**: Clicking external web links (like the Spotify Privacy page) now reliably opens your default browser on Windows.

## 0.5.0-beta.18

Automatic update checks now run on every launch and show a clear in-app banner when a newer version is ready.

### Improved
- **Update prompt banner**: When a newer update is downloaded or available, a dismissible banner appears at the top of the app with a one-click **Restart to update** or **Update** button and **Later**, which hides it for the current session while the top-bar notice stays.

### Fixed
- **Startup update check**: Noobify now checks for a newer release once on every launch, and retries cleanly if you start offline, instead of waiting 24 hours since the last check.

## 0.5.0-beta.17

Search results show up straight away and find the artist you meant, and synced lyrics stay in time with what you hear.

### Improved
- **Search**: Results from Spotify and YouTube show as soon as they arrive instead of waiting on SoundCloud, whose songs and artist join the same search when they come in.
- **Search ranking**: A close spelling now finds the artist you meant, so "sexy redd" brings up Sexyy Red ahead of an uploader who happens to be called "Sexy Redd".

### Fixed
- **Synced lyrics**: Lyrics are timed against the song as you hear it, and lyrics filed under the wrong length are skipped instead of drifting out of time.

## 0.5.0-beta.16

Music video lyrics now follow mid-song cuts, updates come straight from noobify's own downloads, and release notes have their own page at noobify.xyz/releases.

### Improved
- **Music video lyrics**: When a music video cuts or skips part of a song, lyrics now follow the cut across both halves, and lines that can't be placed stay dimmed with a quick pointer to Sync > Song audio.
- **Updates and downloads**: Downloads, in-app updates, and older versions now load straight from noobify's own downloads (downloads.noobify.xyz) with a dedicated release-notes page at noobify.xyz/releases.

### Fixed
- **Listening party**: Parties whose host doesn't specify a control lock now default cleanly to letting everyone steer, while hosts who turn off "Everyone can control" stay host-only.

## 0.5.0-beta.15

Audio and the visualiser now follow speaker and headphone switches seamlessly, Aurora is the default look, and playlist sharing is fixed.

### Improved
- **Visualiser**: It keeps moving when you change speakers or headphones, and now works for Spotify songs. It follows only noobify's own sound, not other apps, and shows on PCs where it was hidden because the sound device couldn't be listened to.
- **Transitions and layout**: Opening Now Playing eases cleanly over the page without flashing, and compact windows no longer clip or overlap controls.

### Changed
- **Default look**: Aurora is now the default visualiser look for fresh setups and the Default preset.

### Fixed
- **Spotify**: Songs no longer play silently after you change speakers or headphones; sound moves to the new device.
- **Sharing**: Sharing a playlist works again, and when it fails it says why.

## 0.5.0-beta.14

Share a playlist by link or as a folder, switch between a song and its video without a break, and a smarter shuffle.

### New
- **Share links**: Share a playlist from its page as an unlisted link that lasts an hour, 24 hours (the default), 7 days or 30 days, and delete it from the app at any time. A link opens in noobify, or can be pasted into Search, and saves to your library. Local files never leave your PC.
- **Export and import playlists**: Export a playlist as a folder of MP3 (320k), original or WAV files with a `playlist.m3u8` and a `noobify-playlist.json`. An export can be cancelled and picks up where it stopped, and local files are copied without re-encoding. Drop a folder, an `.m3u8` or the manifest onto noobify to import it.
- **Song and video sound**: Switching between a song's audio and its music video's own audio carries on without a break, and the lyrics follow the video's clock. The new Sync pill beside Video and Lyrics sets the lyrics timing for each song, and the video's sound and timing.

### Improved
- **Smart shuffle**: Suggestions arrive as soon as you turn it on and are mixed into the next 28 songs every two or three tracks. Copies of a song from different services and songs by the same artist are kept apart, fresh and fitting tracks come first, and it draws on a rotation of your artists while leaving out songs you recently skipped.
- **Albums**: A single that names its album, like "(from ...)", opens the full album from both its Album link and Find album.
- **Engine, Home and Search**: Spotify's pages are read alongside playback, and Search's All tab shows SoundCloud's songs too. Local and SoundCloud tracks never wait on YouTube's pace, the Dig's taste lookups wait until Home is shown, unchecked playlists stay visible, and More like starts from your newest liked YouTube video.

### Changed
- **Spotify**: noobify asks Spotify for reading and playing only.
- **Work offline**: It holds every network request, kept connections too, and pauses your Discord status.

### Fixed
- **Listening party**: Each listener's token is bound to them, and a blocked listener can't come back with a late hello or an old invite link, since blocking makes a new invite. The Discord widget's token is checked, and listeners reliably rejoin the same party after leaving, a change of host or an update.
- **Crashes and lost data**: A download in progress is never deleted, an unreadable library no longer costs you covers, and a wallpaper video that fails no longer restarts ffmpeg without end. Fixed crashes when hiding secrets and ordering caption words, pages loading ahead sharing an id, Ctrl+/ not opening the shortcuts, Play not retrying a song that failed, and lyrics drifting from the upload they were timed to.

## 0.5.0-beta.13

Home asks YouTube far less, so it stays quick and leaves room for your radio and videos.

### Improved
- **Home**: Its rows ask YouTube a fraction as often. What it found is kept for a day, it looks into one crate and one scene at a time, and it's refreshed at most every half hour while you're on it, not every few minutes in the background. Covers fill in as they're found, and the rows further down load as you scroll near them.
- **Crates**: The crates page looks up covers only for the cards you can see, and a crate with no cover isn't asked about again for a week.

### Changed
- **The Dig**: It gets ready when you point at it or open it, not at every start.

## 0.5.0-beta.12

Play offline, a new first screen with your music folders, the visualiser opened out behind every page, and a tour that shows you radio.

### New
- **Offline mode**: When the internet goes, songs on this PC and downloaded songs keep playing, and the rest are greyed and passed over. Autoplay carries on from your own music, search shows what's on this PC, and Last.fm scrobbles wait and are sent later. Back online, everything picks up again in turn.
- **Work offline**: A switch in Settings, under Playback, to stay offline on purpose, even with the internet on.
- **A new first screen**: One card with three ways in: sign in with Spotify, continue without it, or use noobify offline. It offers your music folders to bring in, and works with no internet at all.
- **Music folders**: Folders you pick, or drop onto noobify, are kept in step: new songs in them appear by themselves. Each folder also gets a playlist of its own. Manage them in Settings, under Music folders.
- **Radio in the tour**: The tour shows how to start a radio from anything, and lets you try one on your Liked Songs.
- **Good to know**: A last tour step with the handy things: choosing another version of a song, Not interested, your shortcuts and smart shuffle.

### Improved
- **Visualiser across the app**: The visualiser behind your pages is now Now Playing's own, opened out across the window. Going to and from Now Playing, it stays on screen and visibly grows or settles, instead of vanishing.
- **Party recap when you're alone**: A party you host gets a recap even if nobody joined, of what played.
- **Radio from an empty list**: A list with no songs to start from says so plainly, instead of an error, and doesn't offer a radio.
- **Download button**: A list that isn't downloaded now just says Download, instead of counting songs that were only played or fetched ahead. A list of your own music files says On this PC.

### Changed
- **Shortcuts that work from any app**: They're now Ctrl+Alt+F6 (play/pause), F7/F9 (previous/next) and F10/F11 (volume), so they no longer clash with Windows Magnifier, VS Code or AltGr keyboards. Pick your own in Settings, under Shortcuts. Keys you already picked stay.
- **Going back to an older version**: Starts with 0.5.0, the first stable version, as the ones before it weren't. Until then, Settings doesn't offer older versions, and turning Experimental updates off keeps the version you have until 0.5.0 is out.
- **Your Discord status while hosting a party**: Friends see the Listen along and Join party buttons again, as they do outside a party. Discord's own Join button is gone: it did nothing for a friend without noobify. The button opens the party's page, where you're asked about them; your invite link still lets people straight in.
- **Search's filters**: All, YouTube, SoundCloud and Spotify are now buttons above the songs, each with how many it found, so they're easy to spot.

### Fixed
- **Radio from a YouTube playlist**: A radio started from a list of YouTube uploads (or SoundCloud tracks) now plays mostly the same kind, instead of mixing in records early. A mixed list gets a mix in the same proportion.
- **Tyler, The Creator**: Artists with a comma in their name are one artist in your stats, not cut short. Stats already kept are mended.
- **Signed out of Spotify**: Spotify songs in your library play again from their saved copy or YouTube, instead of saying Spotify isn't connected.
- **Searching "kanye"**: Finds Kanye West first.
- **Liked Songs' radio**: Right after bringing in Spotify, Liked Songs' radio and play button include your Spotify liked songs.
- **Lyrics and covers**: A lookup that couldn't get an answer is tried again later, instead of being remembered as "none".

## 0.5.0-beta.11

A new party recap told in chapters, artists that are one page wherever they post, and parties that survive an update.

### New
- **Party recap, redesigned**: The recap now tells the night in chapters, each with its sound, songs and reactions, and marks the peak. It shows how long each person was there, top artists and styles, the most loved song, songs played twice, and what people saved. Recaps from before this version show what they kept.
- **Likes in a party**: When someone saves a song as it plays in a party, the others see it, and it counts in the recap. It goes only to that party and nothing of it is kept on the server.
- **Back in after an update**: Updating noobify during a party no longer drops you. You're back in the same party when it restarts, if that's within three minutes. A host with listeners hands the party on and rejoins as a listener.
- **Follow any artist**: YouTube channels and SoundCloud profiles can be followed and get Artist radio, are listed in your library's Artists, and open their own page from there.
- **One artist, one page**: An artist with accounts on several services gets one page, followed as one and listed once in your library. Accounts are only joined on hard evidence (the same songs, MusicBrainz), never because the names match. If noobify gets one wrong, "Not the same artist" in the page's menu splits them again.

### Improved
- **Visualiser**: The visualiser behind every page is its own soft glow again, and on Now Playing the same one shows stronger behind the cover and lyrics, kept readable.
- **Memory in Settings**: The memory figure is now what Task Manager shows for noobify.
- **Autoplay**: Autoplay only waits on the services it needs, so songs from your own library and records come in faster.
- **From your party to a friend's**: Hosting with people in your party and going into another one now asks first, and names who will host yours. Your party carries on with them while you join the other. You also count as one person in a party, even if you hand it on and come back.

### Fixed
- **Repeat in a party**: A guest's repeat button (and Ctrl+R) is greyed out, since the host controls repeat.
- **YouTube checks**: The few checks kept for the song you're playing now hold across a restart, so restarting doesn't use more of YouTube's hourly limit.
- **Unfollowing**: Removing a followed artist from your library now unfollows them, instead of bringing them back at the next start.

## 0.5.0-beta.10

Smart shuffle, a better shuffle, and repeat that works the way you'd expect.

### New
- **Smart shuffle**: The shuffle button now goes off, shuffle, smart shuffle. Smart shuffle mixes songs like the playlist into your shuffle, about one every three or four songs, marked with a sparkle in Next up so you can see them coming. Like one to keep it in Liked Songs, or remove it from the queue.

### Improved
- **Shuffle**: Shuffle keeps the same artist from playing twice in a row where it can, plays songs you often skip later, and brings up songs you haven't heard in a while sooner. Every song still plays once per pass.
- **Repeat**: Repeat all loops only the playlist. Songs you added to the queue, autoplay's picks and smart shuffle's suggestions play once. Previous on the first song goes back to the playlist's last.
- **Shuffle and repeat are remembered**: noobify starts with shuffle and repeat as you left them.
- **New look for new listeners**: noobify now starts on the Clear theme. Your theme stays as it is.
- **Welcome tour**: Listeners updating from 0.5.0-beta.8 or earlier get the welcome tour once. You can skip it at any step.
- **Party recap**: Copy image no longer makes the card jump, and the card's frame fits it with the scroll bar inside.
- **Memory**: noobify no longer slowly grows in memory over a long session.

## 0.5.0-beta.9

Party recaps as cards, artists in search, a queue that never runs dry, and noobify going easier on YouTube.

### New
- **Party recap card**: The recap is now a full card like your listening stats: who came, the DJ who picked the most, the party's anthem, its best moments and every song played, with the reactions each one got.
- **Artists in search**: Searching an artist's name brings up their card at the top, the way searching an album brings up the album, wherever their music comes from.

### Improved
- **Autoplay**: Next up always shows about ten songs picked for you, with one more added as each starts, instead of ten draining away before the next ten appear. It asks YouTube no more often than before.
- **Visualiser**: The visualiser behind every page is now the same one as Now Playing's, in the same colours and shape, so moving between them is seamless.
- **Song titles**: Titles have more room in the player bar on wider windows. When one still doesn't fit, upload labels like "(Official Music Video)" go first, and it ends at a whole word.
- **Download buttons**: Every playlist's Download button shows where its songs stand, as Liked Songs' does.
- **Closing popups**: Choose a version, What's new, Downloads and the download question close with a click outside or Escape, and that click doesn't also press what's underneath. Edit details only closes this way before you've changed anything.
- **Music video timing**: The timing strip says "auto" when it's as noobify lined it up. Hold − or + to keep nudging, or Shift-click for bigger steps. Nudges are kept in your profile and go no further than 3 seconds.
- **Player bar**: The controls on the right sit centred on the bar, and the seek bar fits neatly between both sides.
- **End party**: Ending a party with others in it asks first.
- **Reactions in recaps**: A reaction counts for the song its sender was hearing when they sent it, so everyone's recap agrees.
- **Gentler on YouTube**: Some of each hour's YouTube checks are kept for the song you're playing, so its music video still loads after a lot of browsing, and answers noobify already has are reused instead of asked again. The hourly limits now hold across restarts. Home, crates, radio and search show the same songs as before.

### Fixed
- **Missing music videos**: A music video that couldn't be looked up during a busy moment, such as a party or a long radio session, is now looked up again later instead of being treated as having none for the rest of the session.
- **Reactions just after joining**: Reactions sent right as you joined a party or as a song began are no longer left out of the recap.
- **Dig**: The Dig kept from your last session opens with its tabs and filters as you left them.

## 0.5.0-beta.8

A cleaner party panel, reactions that float up properly for everyone, and pages for YouTube channels.

### New
- **Channel pages**: Clicking the name of a YouTube channel that uploaded a song opens that channel's page, with its picture, banner and latest uploads to play and queue, instead of "No page was found".

### Improved
- **Party panel**: Party settings, Leave party and End party are in the ⋯ menu at the top of the panel. Party settings opens inside the panel, laid out like Settings.
- **Invite link setting**: "Link joins straight in" is now "Who your invite link lets in": Anyone with the link, or Ask me first. "Reset link" is now "Make a new link".
- **Reactions**: One button on the player bar opens the reactions, with a Show reactions switch. They rise up the right edge whether or not the party panel is open, spread out instead of piling up, and at most 12 show at once. Settings has "Show reactions in parties".

### Fixed
- **Host's reactions**: Reactions shown from the host no longer stay stuck at the top of the party panel.
- **Stats settings**: "What your stats show" no longer squeezes its title into a column of single letters in wide windows.

## 0.5.0-beta.7

Invite links that let friends straight in, reactions, party recaps and stats, and noobify's own website.

### New
- **Invite links let friends straight in**: A friend with your party's invite link joins with one click, without you accepting. In the party panel, turn off "Link joins straight in" to be asked first, or use "Reset link" so older links have to ask.
- **Join on Discord**: While you host a party, Discord shows its own Join button on your status, and you can invite friends to your party from Discord.
- **Party page**: An invite link opens a page on noobify.xyz showing what the party is playing right now, and opens noobify for anyone who has it.
- **Paste to join**: Pasting a party link into search joins that party.
- **Reactions**: Hearts and emoji that float up for everyone in the party. Turn them off with "Show reactions" in the party panel.
- **Party recap**: When you leave a party, a recap shows how long it ran, who picked the most and each person's picks, with the party's mix to save as a playlist. Your last few are kept under "Past parties".
- **Listening stats**: Right-click someone in your party to see their listening stats, asked from their own noobify. Yours are shared unless you turn off "Share my stats in parties" in Settings.
- **noobify.xyz**: noobify has its own website, and new users download it there. Your Discord status links to it.

### Improved
- **Joining a party**: When a friend can't join, they're told why: the party ended, the link is from an older party, your noobify can't be reached, or the party is full.
- **Background downloads**: Songs for your PC download at a steady pace, one about every minute and a half, so YouTube is far less likely to limit noobify. The download window says how long the rest will take.
- **YouTube limits**: "Try now" wherever a limit is shown, with what YouTube said and when. Songs from SoundCloud keep downloading meanwhile, and someone listening along always gets a try.
- **Choose a version**: The song you have keeps playing, and stays on your PC, until the version you chose has fully downloaded.
- **Downloads at a glance**: A ring and "495 of 506 on this PC" show where your downloads stand.

### Fixed
- **Parties**: Picking a song never removes anyone from the party, files play from each person's own copy, and adding several songs at once to the queue keeps them yours.
- **Invites made early**: An invite link or Discord status shared before your party's first song plays works straight away.
- **New playlists**: Each playlist you make gets its own id, so two can never be mixed up.
- **Undoing a deleted playlist**: Brings back which playlist takes songs dropped from others.
- **"Still limited"**: Shown once instead of twice on Liked Songs.

## 0.5.0-beta.6

An urgent fix: downloaded Spotify songs are kept again.

### Fixed
- **Downloaded songs kept**: Spotify songs you downloaded, liked or kept on this PC were being cleared from the song bank two days after they downloaded, then downloaded again. They now stay.

## 0.5.0-beta.5

Join requests you can't miss, a better Choose a version, and dropped files that land where you drop them.

### New
- **Join requests**: When someone asks to join your party and the party panel isn't showing, a card says so and the taskbar button flashes.

### Improved
- **Choose a version**: Lists the song's versions from everywhere search looks, matched to the real release, and leaves out YouTube while it's limiting noobify.
- **Listen along links**: Clicking Listen along on a friend's link joins their party straight away, without another prompt.
- **Dropped files**: A file dropped on Liked Songs or one of your playlists lands there as the newest entry, and the target lights up while you hover over it.
- **Recently played**: Your library moves a list up only when a song starts playing from it, not when you open it.
- **Long waits**: A long limit is told in hours instead of hundreds of minutes.

### Fixed
- **Player bar**: The buttons on the right no longer overlap at narrow sizes.
- **Song title menu**: The right-click menu and the full-name card on the player bar's title open where they fit, instead of off the window.
- **Now Playing**: The album under the cover is centred from the first frame, and the cover keeps its size when the tempo arrives.

## 0.5.0-beta.4

Fixes for listen-along links and the seek bar.

### Fixed
- **Listen along links that did nothing**: With the party panel open, clicking Listen along on a friend's link now asks whether to join, instead of doing nothing.
- **Seek bar handle over chapter marks**: The round handle on the seek bar is drawn on top of a video's chapter marks, instead of being cut through by them.

## 0.5.0-beta.3

Parties that change songs together, radio from anything, endless radio, a gentler way with YouTube, and noobify made more your own.

### New
- **Radio from anything**: Start a radio from any song, album, playlist, Liked Songs or crate, from its ⋯ menu or a right-click. It plays songs like the list's, never the list's own songs.
- **Endless radio**: A radio page keeps going as you scroll, with the next batch fed to the queue too.
- **Song links**: Share in the song menu copies a link that opens the song for anyone, with a button to listen along.
- **Go back to an older version** from Settings. Updates wait there until you choose.
- **Interface size**: Default, Large or Larger, with everything drawn bigger together.
- **A Clear theme**: Whatever is behind noobify, through lightly frosted glass.
- **A first-run tour**: Seven quick steps over the real window, each one skippable.
- **Sort and filter song lists** by their column headers, a small sort menu or a row of chips. Each page remembers its sort. Your Library sorts by recently played, recently added, A–Z or creator.
- **Compact song lists**: Each song on one line with a small cover.
- **The visualiser behind every page**, faint, in the look you chose. It keeps its colours readable on every theme.

### Improved
- **Party song changes start everyone together**: Whoever picks a song sees it at once, and everyone starts within about two seconds of each other. Party controls are now on for everyone by default.
- **Party rooms close** as soon as the last person leaves or the host ends the party, and never open again. The host can put someone out of the party.
- **Jump back in shows what you set out to play**: an album, playlist, radio or artist you played from is one card, and songs played on their own show as themselves.
- **Music videos start with the song**, loading during its first buffer and in step from the first picture, so there's no hitch a few seconds in.
- **YouTube is asked for less**: noobify paces itself across the whole app, so normal listening is never slowed. Endless scrolling and many For You refreshes in a row go a little slower, with a note that says so once.
- **One song menu everywhere**: The same menu, heart and icons on every song.
- **Text sits in the middle of its line** in every font, and icons are centred by their shape.
- **A cut-off title in the player bar** shows in full almost at once.
- **Sign-ins are kept safe by Windows** in their own file, never in settings or logs.

### Changed
- **Drag to queue**: Songs are no longer dragged onto the queue. Add them with the song menu or a right-click.
- **Library icon**: The top bar's library button has a new icon.

### Fixed
- **YouTube limits that kept getting longer**: While YouTube is limiting noobify, nothing at all is asked of it until one quiet check says it's over. Songs it holds back play from Spotify, SoundCloud or your own files in the meantime.
- **Artists with names inside other names**: Earth no longer brings up Earth, Wind & Fire.
- **The "changing songs quickly" note** appeared after only opening pages. It now comes only when songs really are changed quickly, and says plainly what happens.
- **For You's "Find a different batch"** sometimes brought back the same batch.
- **The visualiser on Light** looked like a faint pink smudge. It's now a clear terracotta.
- **A playlist's cover** taken from a song stays when the song is removed.

## 0.5.0-beta.2

Songs that never get stuck, downloads you can see and pause, music videos in time, and a safer listening party.

### New
- **Downloads panel**: The Download button shows what's coming in now, what's next and any songs that couldn't be downloaded, with Pause, Try again and Remove. It never undoes a download by itself.
- **Pin to Your Library**: Pin playlists, albums and artists to the top of the All tab under Liked Songs, and drag them into the order you like.
- **Rename your playlists where they are**: Double-click a playlist's name, use the pencil, or right-click it in Your Library and pick Rename.
- **Music videos in time**: The right video for the song, lined up to the millisecond. A video that isn't the record's edit plays with its own sound, and its timing can be set per song.
- **A new listen-along page**: A shared link shows the song's own cover and one button to listen along, and offers noobify to anyone who doesn't have it.

### Improved
- **Library panel**: Its own bigger fold button beside Your Library, and the folded rail opens by dragging its edge out. The top bar's library button is now a shelf of books.
- **Closing the party view goes back to the queue** it was opened over, instead of hiding the whole panel.
- **Liked songs download at once**: A song you like is fetched straight away when Liked Songs is kept offline.
- **Listening parties hold together** through a stalled Discord, a dropped connection or a busy room.

### Fixed
- **Songs that loaded forever**: Every download and web request now gives up in time and says why, and a stuck song is tried again later.
- **The last songs of a download that never finished**.
- **Nothing you make is lost** to two saves at once or a busy file.
- **Privacy in parties**: A song from the host's own files no longer reveals where it is on their PC; members see only its name. No one in a party can make your noobify fetch an address of theirs, and no web page can control noobify.

## 0.5.0-beta.1

The first experimental 0.5.0: a listening party that keeps going when its host leaves.

### New
- **Parties outlive their host**: When the host leaves, closes noobify or loses their connection for more than a moment, the member who has been in longest becomes the host. The music, the queue and the invite link carry on. End party still ends it for everyone.
- **What each member is up to**: Under each name in the party: playing, getting the song ready, playing from SoundCloud while YouTube is limiting them, or can't play this one.

### Improved
- **Songs start on time when listening along**: Your noobify gets the party's next songs ready before they're due, from SoundCloud while YouTube is limiting this PC.

### Fixed
- **Getting songs ready while YouTube is limiting**: The next songs in any queue are readied from SoundCloud then, instead of not at all.

## 0.4.5.1

A tidier player bar, a proper New playlist window, and the library's own button.

### Fixed
- **Player bar on smaller windows**: The Lyrics button no longer sits over the song's length, and the buttons that shrink to an icon are round with the icon centred.
- **Showing and hiding your library**: Its button beside the logo is always there and does both. The x on the library itself is gone.
- **New playlist window**: Sits in the middle of the window, over it dimmed, with a clear name field and Create and Cancel buttons.

## 0.4.5

Listening parties: one shared queue, everyone in it, and who added what. Albums turn up however you type them, and experimental updates for anyone who wants new things early.

### New
- **Listening party**: The party button beside Queue opens the party panel. Start a party, invite friends with a link, and see who's in it: the host first with a crown, then everyone in the order they joined, up to 10. The host accepts who joins and can end the party.
- **One queue for the party**: Everyone can add songs to the party's queue, and each song shows who added it. The host reorders, removes and skips, or turns on "Let everyone control" to share that.
- **Your picture**: Settings > Your picture sets the mark in the top-right corner, which friends in a party also see beside your name. It stays on your PC except to show your party.
- **Experimental updates**: Settings > Experimental updates gets early versions with new features before everyone else, marked "experimental". Turn it off any time to go back to the newest stable version, keeping your library and settings.

### Improved
- **Finding albums**: Searching an album's name finds it even with a typo or the artist's name mixed in ("iceamn", "drake iceman"), with its songs first and the album and its artist at the top of their shelves.
- **Search's All tab**: Shows the first 20 songs, with a link to show them all, so the albums and artists below are in reach.

### Fixed
- **The queue when listening along**: A friend listening along saw an empty queue. They now see what's coming up in the party.
- **Library gone in Theater**: Opening your library on Now Playing with Theater on made it vanish. Theater now only puts it away while a video is showing, and the library icon at the top left shows it beside the video.
- **Dragging the library's edge**: Dragging it narrower left a black bar and the library wouldn't fold. It now follows the edge all the way and folds to its covers.
- **Tab counts in search**: The numbers sit level with their names.
- **For You**: Capitalized as the name it is.

## 0.4.3.1

Music videos and timed lyrics are back.

### Fixed
- **Music videos not showing, lyrics not keeping time**: In 0.4.3, noobify could think it was asking YouTube too much just from loading Home, and held back music videos and the captions that time the lyrics. Now only songs being started count towards YouTube's limit, so videos and timed lyrics stay on.
- **"Skipping fast" with nothing skipped**: The note showed after a search or two. It now shows only when you start songs one after another quickly.

## 0.4.3

The songs you queue play next, listening along stays in step, and noobify handles YouTube's limits gently. The fixes from 0.4.0 to 0.4.2 in one steady version.

### Fixed
- **Your queue plays next**: A song you add now plays right after the one playing, in the order you added it, from any button anywhere. Before, with a playlist or a page's songs going, it waited until the end of all of them. The playlist carries on after your songs, and the player's own picks make way and come back once everything has played.
- **Listening along stays in step**: A friend's new song no longer jumps to its end or keeps restarting there. Jumps land in the song they were made in, quick jumps in a row no longer pile up, and the two PCs keep time even when their clocks differ.
- **Listening along when a song can't play**: If a song can't play on your PC, you stay with your friend, see why, and pick up at their next song instead of being dropped.
- **Jumping in a song**: Dragging the seek bar as the song changes no longer jumps in the next song.
- **Queue panel stuck at half the window**: On some monitors the queue couldn't be made narrower. It can always be resized now.
- **"Sign-in needs renewing" when YouTube was only limiting noobify**: It now says YouTube is limiting noobify for now.

### Improved
- **Rate-limit mode**: When YouTube limits noobify, the player bar says when a song is playing from SoundCloud instead, a song that can't play says when it will work again, and the limit is remembered across restarts. Once YouTube answers again, songs go back to YouTube's own uploads.
- **Gentler on YouTube**: noobify keeps count of what it asks YouTube. Skipping fast waits a moment before asking for each song, extras like videos and lyrics wait when it's asking a lot, and a note tells you when you're near YouTube's limit.

### Changed
- **Your Library stays**: On Now Playing it folds to its row of covers instead of going away; only Theater and full screen put it away. Its new x closes it altogether, as the queue's does, and the library icon at the top left brings it back.

## 0.4.2

Songs that YouTube won't play no longer get stuck loading, and the queue's songs can be clicked again.

### Fixed
- **Songs stuck loading while YouTube refuses**: When YouTube refuses your PC ("confirm you're not a bot"), a song plays from another upload on SoundCloud. If that swap happened as you pressed play, the song could spin for good with no sound. It now starts as soon as its first seconds arrive. If a song still loads for more than a minute, please tell us which one.
- **Clicking a song in the queue**: Pressing a queued song's cover, its remove button or Not interested picked the song up to drag it instead. Now a song is only dragged once you move the mouse while holding it.

### Changed
- **Not interested**: The same circle-slash icon in For you as in the queue.
- **Recent**: Each section's Clear is a word beside its arrow when you hover, and the arrows line up with the panel's close button.
- **Your name in the top bar**: Stays put when you resize the queue panel. The queue's narrowest width, which is also its first, lines up under it.

## 0.4.1

A fix for memory that grew while long mixes played, and moved music files are found again wherever they went on the same drive.

### Fixed
- **Memory growing during mixes**: While a mix or a full album played (anything over 15 minutes), noobify asked for its lyrics again every second. On NVIDIA graphics cards that slowly took memory, past 3 GB after a night of mixes. It now asks once. If noobify's memory in Settings still climbs past 1 GB, please let us know what was playing and your graphics card.

### Improved
- **Moved files are found again, anywhere on the drive**: noobify now remembers each local file the way Windows itself tracks it, so a file that was moved or renamed anywhere on the same drive is found at once, with nothing searched. It also works on a USB drive that comes back under another letter. When one song is found or located by hand, the rest of its old folder is looked for in the new one, so a moved album comes back whole, even from another drive. Missing files are checked again every minute, so plugging a drive back in brings its songs back. Songs on USB sticks formatted FAT32 or exFAT don't have this, and are found by searching as before. If a song stays dimmed after you moved it, please report where it was and where it went.

## 0.4.0

Your own music files join the library, music videos show while they load and fill the screen, the library folds to a rail of covers, and YouTube gets asked for far less.

### New
- **Local files**: Drag MP3, WAV, FLAC, M4A, OGG, Opus, WMA or AIFF files (or a whole folder) from Explorer onto a playlist in your library, or onto the open playlist. Dropped anywhere else, they go to a playlist called Local files. They play straight from where they are: nothing is copied and nothing is asked of YouTube. Each is marked Local in grey. Title, artist, album and cover come from the file's tags, or from its name ("Artist - Title.mp3"). A file with no cover gets one by its artist and title. If a drop lands in the wrong playlist, please tell us your display scaling, since that's what places the drop.
- **Edit local songs**: Right-click a local song to edit its title, artist and album, change or remove its cover, show it in its folder, or play it from another file. Your edits and covers stay in noobify; the file itself is never changed.
- **Moved files are found again**: A local file that was moved or renamed is found again by itself if it's near where it was, next to your other local songs, or in Music, Downloads or the Desktop. One that can't be found is dimmed until you right-click it and pick Locate file. If one you know is there stays dimmed, please report it.
- **Theater**: Beside Video on Now Playing. The video takes about two-thirds of the width, with the title and artist under it. A handle between the video and the lyrics gives the video more or less room, and it's remembered.
- **Full screen music videos**: A button in the video's corner.
- **Fold the library**: The library icon folds it into a narrow rail of covers, with names on hover, and back. Dragging its edge in too far folds it too, and a window too narrow for the library shows it folded.
- **Pin**: A pin in the top bar keeps the window over other windows and holds its place and size. Right-click it to pin only one of those.
- **Search tabs**: All, YouTube, SoundCloud and the records, each with its count. SoundCloud is no longer just a shelf at the bottom.
- **Downloads are kept**: Download on a playlist keeps its songs on your PC until you click it again. Big downloads (50+ songs or 300+ MB) say how much they'll take and ask first.
- **Refresh**: Liked Songs and Spotify playlists have a refresh button that reads the whole list again from Spotify.
- **Discord buttons**: Your status has Listen along and Listen on Spotify, YouTube or SoundCloud buttons for friends.

### Improved
- **Music videos show while they load**: The picture starts a few seconds in instead of after the whole video arrived. It's fetched as sharp as it's drawn, from 360 to 1440 lines, and decoded on the graphics card: about 75 MB where it took 180. The next video is fetched for the size the last one was showing, so after full screen they're fetched smaller again. If a video stays black or out of step with the song, turn videos off in Settings and let us know which song it was.
- **YouTube refuses noobify less**: Far fewer requests. Saved songs aren't checked at every start, lyrics and searches are kept on disk, and SoundCloud fills in the next songs while YouTube refuses. Shuffle and Next play what's already on your PC until it answers again.
- **Covers are as sharp as they're drawn**: Each cover is fetched at the size it's shown, so a small one is never stretched over a big tile. Covers on disk show at once when you come back to a page. The covers folder stays under a twentieth of the song bank, and lyrics go after 6 months unplayed.
- **Artist pages**: Filled in from the open catalogue when Spotify's entry is bare, with the same line under every name.
- **Side panel**: The song playing is one compact row. Drag to reorder the queue, undo Clear, right-click a song for its menu, and fold sections of Recent. The panel keeps its width.
- **Top bar**: Your account sits right over the queue, whatever width the queue is. Home still shows four columns in the default window.
- **Text**: Sits centred by its letters, so labels look level in their buttons. On light themes letters are no longer jagged.
- **Liked Songs**: In the order you liked them, whether in noobify or on Spotify.
- **Lyrics**: Spotify's timed lyrics stay timed for songs from a radio or a cover, and lyrics open at the top.
- **Playlist links**: Deleted or private videos are left out and counted, not shown as empty rows. Missing Spotify songs are asked for again while the page is open. Phone share links (spotify.link) open.
- **Errors in plain words**: Messages say what happened and what to do. The raw error is behind Details, so please copy it into any bug report.
- **Installing**: The installer has a welcome page and lets you choose a folder and whether to add a desktop shortcut. The release page leads with the download and explains the Windows SmartScreen warning.

### Changed
- One search field style everywhere, and a playlist's header has its actions on the left and its details on the right.
- On Now Playing, tempo and key share the album's line, and "Watch the video in your browser" is now Open on YouTube.
- Every + in noobify is drawn the same way.

### Fixed
- Dragging songs in the queue no longer turns rows black and blank.
- Dragging the library's edge too far no longer leaves a bright line floating over the page.
- In a narrow window, a playlist's filter and song count no longer draw over its buttons.
- In Stats, "See all" no longer runs into "day streak".
- Popups no longer have the player bar's border drawn over them.
- After a long skip back through a shuffled queue while YouTube refused, playback could stop and the shuffle lose its place.
- A song filled in by SoundCloud while YouTube refused could be kept as that song's match for good.

## 0.3.9.8

Save a song to as many playlists as you like from the heart, give your playlists covers, and Spotify playlists are kept in noobify instead of read again at every start.

### New
- **Save to**: Click the heart to save a song to Liked Songs. Click it again to choose where else it goes: every playlist is listed with a tick by the ones it's already in, and you can tick or untick as many as you like. There's a search box and a New playlist button too. Changes are saved as you click. It also opens from the heart on a saved song's row, a right-click on the heart, or "Add to playlists…" in a song's menu.
- **Playlist covers**: A playlist shows its first song's cover unless it has one of its own. To use your own picture, click the cover at the top of the playlist (or ··· → Change cover…) and pick a JPEG, PNG, GIF or WebP. ··· → Use the first song's cover (or Use Spotify's cover) puts the original back.

### Improved
- **Spotify playlists are kept in noobify**: Once read, a playlist's songs are kept on your PC and show straight away. noobify only asks Spotify what changed since, and only for playlists that did change. Before, every start read every playlist again.
- Labels and placeholders across noobify start with a capital letter: Playlist, Album, Title, Time, Filter, Nothing playing, See all and more.

### Fixed
- Adding a song back to a Spotify playlist it had been removed from could list it twice.
- After you changed a playlist's cover or name, the sidebar could show the old one for a moment when noobify started.

## 0.3.9.7

Listening along works both ways and is easier to find, YouTube refuses noobify less often and lets go sooner, and you can keep your visualiser one colour.

### New
- **Ask to listen along**: Click the song on a friend's Discord status, then "Ask to listen along". Your friend gets a request in noobify with your Discord name and can accept or decline. Discord's own invites and Ask to Join still work too.
- **Everyone in the party controls**: Anyone listening along can play, pause, skip, go back, jump in the song, pick another or add to the queue, and it happens for everyone.
- **End the party**: While friends listen along, the player bar says "Party · 2". Click it to end the party for everyone.
- **Pick one colour**: Settings → Visualiser colours: each song's, one vibe you pick (it stays put), or the theme's.

### Improved
- **YouTube refusing noobify**: noobify asks YouTube for less (music videos, captions and the songs ahead all hold off while YouTube refuses, and two songs are fetched ahead instead of four). After a refusal it tries again in 2 minutes instead of 10, waiting longer only if YouTube still refuses, and says when it will try again.

### Fixed
- **Listening along stopped after a few songs**: When your copy of a song ended a moment before your friend's next one arrived, noobify thought you'd paused and quietly left the party. It now waits for the next song.

Both you and your friend need 0.3.9.7 to listen along together.

## 0.3.9.6

Free Spotify accounts work again, noobify can't get stuck closing itself on start, and a clear word when Windows blocks an update.

### Fixed
- **Free Spotify accounts**: Connecting a free Spotify account closed noobify straight away, and again on every start after that. Free accounts now work: your playlists, liked songs and artists show up, and the songs play from YouTube.
- **Closing on start**: If a noobify got stuck in the background, every new start quietly closed itself. Now noobify asks whether to close the stuck one and opens normally.
- **Blocked updates**: When Windows' Smart App Control is on, it blocks new noobify versions until they're signed, even if you run the installer yourself. noobify now says so plainly, skips downloading an update it can't install, and keeps working as it is. Before, it sent you off to download the installer, which got blocked too.

## 0.3.9.5

Playlists and liked songs that open whole and fast, a sign-in that survives restarts and updates, and a player bar that keeps still.

### New
- **Local files**: Local files in your Spotify playlists now show up and play, matched on YouTube by their names. The playlist says how many there are, and how many podcast episodes it can't show.
- **Songs Spotify won't describe**: A song Spotify won't give details for, even after a few tries, stays in its place greyed out, with an × to take it out and a link to try again. Before, it quietly went missing.

### Improved
- **Playlists and liked songs**: Every song noobify looks up is kept, so a playlist opens with all it knows at once and only new songs are asked of Spotify. After you sign in, your playlists and liked songs are filled in quietly in the background, and the sidebar says how far along it is.
- **Long playlists**: Playlists of any length load a batch at a time (there was a 600-song limit), saying "3,200 of 20,000" with a progress bar. Pressing Play before it's done carries on into the songs still arriving.
- **Opening pages**: Big playlists no longer freeze the window when opened, a refresh that fails says you're seeing last time's copy, and a page that comes back emptier (Home while offline) no longer replaces the good copy.
- **Song bank**: It now keeps 10 GB by default (it was 3 GB), unless you picked a size yourself, and it makes room when your drive is nearly full.
- **Song menu**: The right-click menu is ordered by what you do: listening, keeping, going to, then fixing.

### Fixed
- **Signed out after a restart or update**: noobify now opens signed in straight away from what it saved. If Spotify can't be reached it says "Reconnecting to Spotify…" and catches up by itself, instead of saying the sign-in expired. It only asks you to sign in again if Spotify itself ended the sign-in, and an update can no longer close noobify while it is saving a new one.
- **Player bar**: The Lyrics and Queue buttons no longer shift or stretch when a song starts. The lit border now fades in over the bar instead of pushing everything inside it.
- **Lyrics**: The lyrics line up with the top of the cover again, and only lines cut off at the edge fade.
- **Stuck loading**: A request to Spotify that never answers now ends with an error and a way to try again, instead of a spinner that never stops.

## 0.3.9.1

Shuffle that stays put, skipping that never jams the player, and smoother buttons in the player bar.

### Improved
- **Shuffle**: Turning shuffle on deals one order and sticks to it. Next, Back and the queue panel all follow the same order, so going back and forth no longer reshuffles anything, as in Spotify. Play next still comes right after the song playing, and songs added later are shuffled in among what's left.
- **Player bar**: The Lyrics and Queue buttons press in evenly when clicked, the round controls ease in and out, and play and pause turn into each other.

### Fixed
- **Skipping fast**: Pressing next and back quickly could leave the player stuck loading. Every song skipped past started a download that kept going, until YouTube refused the computer for a while. Now only the song you land on is fetched, and downloads nobody wants any more stop.

## 0.3.9

Desktop follows Wallpaper Engine, video wallpapers can move behind noobify, songs have their menu everywhere, and SoundCloud mixes get chapters.

### New
- **Wallpaper Engine**: With the Desktop theme and Wallpaper Engine running, noobify takes its colours and backdrop from the wallpaper Wallpaper Engine shows on its monitor, instead of the Windows one.
- **Moving video wallpapers**: Turn it on under Theme and a Wallpaper Engine video wallpaper plays behind noobify too, blurred like the still one. It keeps its own time, so opening noobify or changing songs picks up where the video would be by now, and its loop never jumps. It rests while noobify is out of sight, in the mini player or on battery.
- **Wallpaper moves with the music**: Another switch under Theme: the Desktop wallpaper brightens a little on each kick and bass note.
- **Chapters for SoundCloud mixes**: A SoundCloud mix whose description lists its tracklist with times now has chapters, like YouTube mixes.

### Improved
- **Add to a playlist from anywhere**: Right-click the playing song on Now Playing (its cover, video or title) or in the player bar for the same menu songs have in lists. Now Playing has the heart too, and after saving a song, a second click on the heart adds it to a playlist.
- **Wallpapers fill the screen**: Desktop's wallpaper now fills the screen the way Windows does, cut to shape instead of stretched, and a new wallpaper fades in over the old one.
- **Sound**: Songs that need converting to your speakers' sample rate are converted more carefully.

### Fixed
- **Song menu**: A song's right-click menu listed Save to your library twice.

## 0.3.8.1

Better sound, a volume bar that goes quieter and louder like Spotify's, and Liked Songs that say when they're loading.

### Improved
- **Sound**: Songs are no longer squeezed flatter by the volume levelling on their first play. Each one is turned up or down as a whole and otherwise left as it was mastered. Songs Spotify plays itself now come at 320 kbps instead of 160.
- **Louder at the top**: Even out volume now levels songs to Spotify's "Loud" setting instead of "Normal", so full volume is as loud as Spotify's.
- **Volume bar**: The low end is no longer almost silent, and scrolling over the bar turns it up or down. The up and down arrow keys set the volume, without Ctrl.

### Fixed
- **Liked Songs**: After updating, a short list from before could pass for the whole thing with no sign more was coming. The full list now replaces it as it arrives, with the count of songs loaded so far.

## 0.3.8

Paste any playlist link, Play on noobify from Discord, a clearer first start, and Liked Songs that show up quickly.

### New
- **Paste a playlist link**: A Spotify, YouTube or SoundCloud playlist link in the search box opens it as a normal playlist page as soon as it's pasted. Play it, save the whole thing with Save to library, or add songs one by one. Spotify album, artist and song links work too.
- **Play on noobify**: Clicking the song's title on someone's Discord status plays it in your noobify, opening noobify first if it's closed. Friends without noobify get a page that offers it.

### Improved
- **First start**: The sign-in choices sit on a solid card, so a busy wallpaper can't make them hard to read, and new installs start on the Skyline theme.
- **Liked Songs**: The newest fifty show within a second or two of opening, even with thousands liked, and the page says how many are in while the rest arrive. It's read once right after connecting Spotify, instead of again by every page.
- **The Dig digs deeper**: It leans firmly toward smaller artists and songs you haven't heard, For you included. A well-known artist shows up with one of their lesser-known songs instead of the hit, and type beats, slowed edits and parodies stay out.
- **Lyrics**: Lines fade out at the top and bottom of the lyrics panel instead of being cut off.
- **Updates**: If Windows stops an update from installing, noobify reopens as it was, and says what happened and how to finish it by hand.
- **Setup**: Closes every open noobify before installing, wherever it runs from, so running it over an open copy no longer means doing it twice.
- **Discord**: Your status only shows while a song plays, as Spotify's does, instead of "Playing noobify" whenever it's open.

### Fixed
- **Spotify sign-in**: Going back to noobify without finishing the sign-in no longer leaves it waiting forever. There's a Cancel button, and it gives up after five minutes.
- **Spotify links in search**: Pasting one no longer ends in a "rate limit" error.
- **Search box**: The text cursor starts after the magnifying glass instead of under it.
- **Lyrics timing**: Lyrics fetched ahead for the next song follow the line being sung again.

## 0.3.7

Listening along that really follows your friend, lyrics that are already there, and music videos for more songs.

### New
- **Listen along for real**: Clicking Join on a friend's Discord status now follows them song after song. Their pauses and jumps happen in your noobify too, and you show in their Discord party with everyone else listening (2/10, 3/10…). Play something of your own, pause, or click Along in the player bar to stop. You both need 0.3.7.

### Improved
- **Lyrics at once**: A song's lyrics are fetched while it plays, and the next song's before it starts, so opening them shows them straight away.
- **Music videos for more songs**: A song's video now shows even when it has an intro, a skit or a different verse. You still hear the record, the video plays in time with it, and the cover shows over the parts the video doesn't share with the song.

### Fixed
- **Covers**: A song without a cover, such as one joined from a friend, has its cover looked up. The previous song's picture no longer stays up for the next one.

## 0.3.6.1

Fixes for 0.3.6.

## 0.3.6

Windows' media panel, a far quicker search, and songs that start sooner.

### New
- **Windows' media panel**: The song, its cover and play, pause and skip show in Windows' volume and media panel and on the lock screen, as they do for a browser or Spotify. The keyboard's media keys go through it too. Turn it off in Settings under Shortcuts.

### Improved
- **Quicker search**: SoundCloud's results arrive in under a second instead of 6 to 10, and albums and artists no longer wait for them. Songs only SoundCloud subscribers can hear are still left out. Search, the Dig and finding a song to play are all quicker for it.
- **Songs start sooner**: Resting the pointer on a song for a moment starts fetching it, so clicking it plays in well under a second instead of two or three. Songs you only pass over aren't fetched.
- **SoundCloud on Discord**: A song playing from SoundCloud links to its SoundCloud page on your Discord status, not to a YouTube search.
- **Settings say less**: Each setting's description fits in a line or two, and uses the room beside its buttons.

### Fixed
- **See every shortcut**: The link in Settings under Shortcuts opens the list again.

## 0.3.5

A clearer Settings page, colours that run the whole rainbow and move with the song, and pages that are ready before you click.

### Improved
- **Keyboard shortcuts**: One key for where you go most: H for Home, D for Dig, N for Now Playing, / to search. Volume, shuffle, repeat, saving a song and the queue have keys too. Hovering a control shows its keys, and Ctrl+/ lists them all.
- **Control music from anywhere**: Ctrl+Alt+Space plays or pauses, Ctrl+Alt+← and → skip, and Ctrl+Alt+↑ and ↓ turn noobify up and down, from any app and most games. Turn it off in Settings under Shortcuts; changes there take effect at once.
- **Performance settings**: A new Performance section in Settings shows how much memory noobify is using and marks what costs the most: music videos (high), the Now Playing visualiser (medium). Each has a lighter choice, such as videos only while noobify is focused, and Lightest sets them all at once. Everything keeps working with any of them.
- **Music videos on**: A song's official video now shows in Now Playing by default, in place of the cover. Turn it off, or keep it to when noobify is focused, in Settings under Performance.
- **Keeps moving in the background**: Visualisers and music videos carry on while you're in another window and noobify is still in view. They rest when it's minimized, or whenever you're elsewhere if you choose Pause.
- **Less memory**: noobify uses about half the memory it did. Fonts for other scripts are no longer copied into memory, and each cover is kept once, at the size it's drawn, which also makes small covers sharper.
- **Visualiser colours**: 26 moods instead of 18, with far more red, pink, purple and blue, and none fading to white. Colours now shift into a second mood for choruses, drops and builds, and drift back for verses.
- **For you opens at once**: Its songs are found in the background while you listen, so the tab no longer starts from scratch.
- **Your corner of the title bar**: Without Spotify it shows your name and a round mark instead of "YouTube". Its menu says whether Spotify is connected and marks Listening stats and Settings. You can change the name in Settings.
- **Songs from YouTube know their album**: A song playing from an upload finds its record, so it shows the album, and the artist's name opens their page.
- **The logo goes Home**: Clicking noobify's logo or name in the title bar takes you Home.
- **Skyline theme**: A city at night by catzz.work, with colours picked up from it, for anyone who wants that look without setting it as their wallpaper.
- **A song bank that looks after itself**: Saved, liked and often played songs always stay. Songs fetched ahead but never played clear out after two days, and songs not played in three months go too. When it's full, the songs you've gone longest without make room, and long mixes go a little sooner. You can choose instead to keep only saved songs when it's full. Clear now keeps your saved and liked songs.
- **Helpers close with noobify**: yt-dlp, ffmpeg and Deno now always close when noobify does, even after a crash or End task, rather than carrying on in the background on their own.
- **The Dig opens at once**: Once Home has loaded, the Dig is made ready in the background, and the one made ready is kept for next time, so the first Dig after starting noobify opens at once too. Opening a page that is still being made ready takes over that load rather than starting it again.
- **What you asked for comes first**: The song you pick and the page you open always load first. Work done ahead (the next songs, pages under your pointer, Home and For you made again) waits its turn behind them, and songs are fetched into the bank one at a time.
- **Pages ready before you click**: Home updates in the background as you listen. Artist and album pages start loading while your pointer rests on them. Search starts looking while you type. The next Dig shuffle is ready when you come back.
- **Settings, rewritten**: Grouped into Playback, Recommendations, Now Playing, Appearance, Connections, Storage and Updates, each setting saying plainly what it does. Keys and tokens are under Advanced at the end. Nothing is cut off in a narrow window.
- **Discord status**: On by default. Settings says whether Discord is connected and how to show it to friends.
- **Opening the side panel**: A labelled Queue button in the player bar opens and closes it, and the panel has a close button in place of the small arrow.
- **For you and Recent**: For you says which song its picks are like and has one Add all to queue button. Recent's day and hour headings take less room.

### Changed
- **Mixes and sets**: Home has one shelf of mixes and sets from the artists you play, in place of two that repeated each other. Every one is a real mix or DJ set, not a long video about something else.
- **Saving a song**: Choose WAV or MP3. The untouched original stream is no longer offered.
- **The mood's name** no longer sits above the lyrics.
- **The Visualiser setting** now picks the player bar's own: a wave, bars or none. Now Playing keeps its own visualiser, switched there.
- **The equaliser** moved to Settings, as a list of sounds with Custom for its bands. Its button left the player bar.
- **Bahnschrift** replaces Consolas in the font choices: it's clearer on every theme. If you used Consolas, you're moved to JetBrains Mono.
- **Removed**: Cover behind the app, and the switch for crates on Home.

### Fixed
- **Now Playing at rest**: The lyrics no longer kept the window redrawing at full speed when nothing was moving.
- **The Desktop theme with a plain colour desktop**: It no longer shows an old wallpaper Windows kept a copy of; it follows the wallpaper that is actually set.
- **Pages open at the top**: A page, a Show all list, or the side panel's For you, Recent and Queue no longer open scrolled down to where the last one was.
- **Now Playing lines up**: The lyrics start level with the top of the cover, and the Lyrics, Video and look switches always sit top right just above them, while lyrics load too, restyled as outlined pills.
- **You can see what's clickable**: The pointer turns into a hand over everything that can be clicked (covers, cards, rows, links, buttons), and a cover lightens a touch under it.
- **Sharper song rows**: The + beside a song is drawn on whole pixels, so its four arms are even at any display scale. The YouTube, SoundCloud, Spotify and Release tags are larger, outlined, and as wide as their names.
- **Playlists that are gone**: A playlist its owner deleted or made private now says so, with a button to remove it from your library, instead of "Permission denied … 403". A playlist with no name shows as "Untitled playlist".
- **Blocked updates**: When Windows blocks an update, noobify opens that version's GitHub page and starts again as it was. Settings explains how to install it from there.

## 0.3.2

Your Discord status now stands level with Spotify's, and friends can listen along.

### New
- **Listen along on Discord**: Friends see Join on your noobify status. It opens noobify for them and plays your song from the moment you're at.

### Improved
- **Discord status like Spotify's**: The member list says the song you're playing, not just noobify. Your status shows the artists under the song with noobify's logo on the cover, and the song and artist link to them.

### Fixed
- **Blocked updates explained**: When Windows' Smart App Control blocks an update, noobify says so plainly instead of calling it a crash.

## 0.3.1

A true black theme, your song on Discord, and better search and recommendations.

### New
- **Midnight, all black**: A new theme with pure black panels and a soft blue accent, for a really dark room. The cover never tints it.
- **Discord status**: Settings → Discord status shows the song you're listening to on your Discord profile while Discord is open. It's off until you turn it on.

### Improved
- **Search finds the song**: The song you mean now comes first far more often, ahead of covers, piano and sped-up versions, and bands that share its name. When the song isn't in the record catalogue at all, YouTube's best match leads instead of a cover.
- **Recommendations follow what you really play**: Your taste is built from songs you listened to, not every song you started. One stray or skipped song no longer counts, and an artist only shapes it once you've played them a few times.
- **Cleaner recommendations**: Similar songs and the songs added when the queue ends leave out mashups, karaoke, sped-up, slowed and AI covers, and regional uploads, unless your own listening shows you like them. Artists and songs you marked Not interested stay out of Similar on YouTube too.
- **The Dig learns from skips**: If you keep skipping songs from one kind of music in the Dig, it stops offering that kind.
- **Smaller and quicker**: noobify itself is about a sixth smaller.

### Changed
- **Themes renamed and reordered**: Desktop (was Wallpaper, still the default), Dark (was Midnight), Midnight (new), Light (was Paper) and Ember. You keep the theme you had. Dark and Midnight no longer glow green in the corner.
- **The Dig starts on For you**: It keeps to the kinds of music you play and the ones next to them. Shuffle still digs anywhere in the world.

### Fixed
- **Settings tidy-up**: The song bank says "1 song" and counts in MB under a gigabyte, noobify's own files sits under Storage, and the songs-it-adds choice sits under Keep playing when the queue ends.

## 0.3.0

Your library becomes your own, artists get real pages, and the dig gets a home of its own.

### New
- **Your own playlists**: Playlists you make are kept on this computer and can hold songs from anywhere, with or without Spotify.
- **Artist pages**: A big picture, popular songs, albums, singles and EPs, guest appearances, radio and similar artists.
- **Dig by Discogs**: Records drawn from Discogs by genre, style, country, years and how few people own them.
- **The record under its video**: A song's page plays its official music video while the sound stays the record's, uncensored, whenever the two can be lined up.
- **New visualisers**: Stage, a club's wall of light, and Aurora, soft waves of light with sparks on the kicks. Classic is unchanged.
- **Song vibes**: Each song gets a palette that fits it, one of eighteen with a feeling of their own, from velvet and smoke to neon, glacier and crimson. It's picked from the cover, the key and tempo, the artist's kind of music and how hard the song plays, and it brightens as the song lifts into a chorus or drop. Settings → Colours follow each song turns it off.
- **Undo**: Removing a song, a playlist or a like can be taken back from the message that follows.
- **Back and forward**: The mouse's side buttons, or Alt with the arrow keys, move through where you have been. Escape leaves Settings, Stats and the big player.

### Improved
- **Clickable artists**: An artist's name opens their page wherever it shows. This includes songs playing from someone's YouTube or SoundCloud upload, which now name the record's real artists.
- **The dig has its own tab**: It sits beside Home, with a tab bar for each way in: Dig, Your crates, Right now, By sound and By place.
- **Dig opens at once**: The crate tabs show straight away and fill in their covers as they arrive, and the first songs of a dig appear without waiting for the slowest crate.
- **Lyrics your way**: Settings chooses how lyrics are highlighted: line by line, or word by word where the timing of the words is known.
- **Lyrics beside the cover**: The sung line sits level with the middle of the cover, with or without a visualiser.
- **Simpler Spotify sign-in**: One button, and no second browser tab.

### Changed
- **Spotify is never changed**: Removing a Spotify playlist, taking a song out of one or unliking a song only changes noobify, never your Spotify account.
- **One Liked Songs**: Every liked song is in one list, wherever it plays from. The separate Saved list is gone.
- **No more Spotify app playback**: The "Play without the Spotify app" switch is gone. When Spotify won't stream a song to noobify, it always plays from YouTube or SoundCloud instead.
- **Your theme leads**: The playing song's cover now shows faintly behind Now Playing only, and the buttons and highlights keep your theme's colours. Settings → Cover behind the app brings back the cover everywhere, or turns it off.
- **Two visualisers retired**: Bars and Halo are gone. If you used either one, you now get Stage.

### Fixed
- **What's new from Settings**: The Show button opens this window again, wherever you are in the app.
- **Top bar outline**: The bottom edge under the logo is no longer cut off.

## 0.2.1

A quick fix for Spotify sign-in.

### Fixed
- **Spotify sign-in**: Playing a song no longer opens a browser tab asking for approval.

## 0.2.0

The dig arrives, stats are reworked, and noobify updates itself.

### New
- **Dig**: An endless shuffle through the crates.
- **Updates**: New versions download and install themselves.

### Improved
- **Listening stats**: The stats page is reworked.
- **Better matches**: Songs are matched using every credited artist, and the original record is preferred over a cleaned-up version.

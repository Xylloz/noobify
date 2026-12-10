<p align="center">
  <a href="https://noobify.xyz"><img src="site/public/favicon.svg" alt="noobify" width="96" height="96"></a>
</p>

<h1 align="center">noobify</h1>

<p align="center">
  <b>All your music. One fast, native player.</b><br>
  A lightweight, open-source music player for Windows (plus native macOS arm64 preview and
  Linux x86_64 builds), written in Rust. Your own files, YouTube, SoundCloud and your
  Spotify library in one place: offline, with timed lyrics, music videos, Auto (DJ)
  crossfade and Discord listening parties. No ads, no account, no tracking.
</p>

<p align="center">
  <a href="https://noobify.xyz/releases"><img src="https://img.shields.io/badge/version-v0.5.5-orange" alt="Version 0.5.5"></a>
  <a href="https://noobify.xyz/download"><img src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D6" alt="Windows 10 and 11"></a>
  <img src="https://img.shields.io/badge/Rust-2024%20edition-B7410E?logo=rust" alt="Rust, 2024 edition">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-blue" alt="License: GPL-3.0"></a>
  <a href="#memory-measured"><img src="https://img.shields.io/badge/idle%20RAM-~51%20MB-2ea44f" alt="About 51 MB of RAM when idle"></a>
  <a href="https://noobify.xyz"><img src="https://img.shields.io/badge/website-noobify.xyz-8A2BE2" alt="Website: noobify.xyz"></a>
</p>

<p align="center">
  <a href="https://noobify.xyz/download"><b>Download for Windows</b></a> ·
  <a href="https://noobify.xyz">Website</a> ·
  <a href="https://noobify.xyz/releases">Releases</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

<p align="center">
  <img src="site/public/img/hero-skyline-1024.png" alt="noobify's Now Playing page in the Skyline theme: the music video beside its timed lyrics, the visualizer under them and the queue on the right" width="880">
</p>

## Get it

**Windows (primary):** **[Download the installer](https://noobify.xyz/download)** (always the
newest `Noobify-<version>-setup.exe`, with a portable `Noobify-<version>.zip` beside it on
[noobify.xyz/releases](https://noobify.xyz/releases)). It runs on Windows 10 or 11, 64-bit,
installs without admin rights, and updates itself from then on, each update checked before
it's installed.

If Windows says "Windows protected your PC", click **More info**, then **Run anyway**:
noobify isn't code signed yet.

**macOS & Linux:** Native builds for Apple Silicon Macs (`Noobify-<version>-macos-arm64.zip`,
unsigned preview) and Linux x86_64 (`noobify-<version>-linux-x86_64.tar.gz`, glibc 2.39+) are
published alongside Windows on
[GitHub Releases](https://github.com/Xylloz/noobify-releases/releases). Every version, and
what changed in it, is on [noobify.xyz/releases](https://noobify.xyz/releases) and in
[CHANGELOG.md](CHANGELOG.md).

## Why noobify

We got tired of choosing between listening on YouTube, which was never built for music,
and the Spotify desktop app, which is a whole browser engine for one catalog. Our music
was split across apps and tabs. So we made our own: one native program that draws its own
window, with no browser engine inside, and plays all of it in one place.

### Memory, measured

Measured on Windows 11 in Task Manager (private working set, `WorkingSetPrivate`), late
2026. The same figures are on [noobify.xyz](https://noobify.xyz/#memory).

| What | Processes | RAM |
| --- | --- | --- |
| **noobify**, idle | 1 | **~51 MB** |
| **noobify**, playing music | 1 | **under 100 MB** (~51–95 MB) |
| **noobify**, after 5 hours running | 1 | **~75 MB** |
| **noobify**, playing a 1080p music video | 1 | ~280–300 MB, only while you watch |
| **noobify**, after five 1080p music videos in a row | 1 | back to **~61 MB** |
| Chrome, a blank tab | 14 | ~150 MB |
| Chrome, a paused YouTube watch page | 13 | ~544 MB |
| Spotify Desktop, idle on its homepage | 7 | ~656 MB |

Idle, noobify takes under 8% of what Spotify Desktop took sitting on its homepage. A
music video's decoding memory is held only while you watch it, and given back when you
stop. Settings shows noobify's own memory, the same figure Task Manager gives, so you can
check it yourself.

Speed: pages open on the next frame (~14 ms), a 2,400-song library loads in ~30 ms, and
your own files and saved songs start the moment you press play.

## Features

<table>
  <tr>
    <td width="50%"><img src="site/public/img/library-1024.png" alt="The library in noobify"></td>
    <td width="50%"><img src="site/public/img/party-1024.png" alt="A listening party in noobify"></td>
  </tr>
  <tr>
    <td align="center"><sub><b>One library</b> for every source</sub></td>
    <td align="center"><sub><b>Listening parties</b> with friends</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="site/public/img/dig-1024.png" alt="Crates in noobify"></td>
    <td width="50%"><img src="site/public/img/stats-1024.png" alt="Listening stats in noobify"></td>
  </tr>
  <tr>
    <td align="center"><sub><b>Crates</b>: music you'd never have found</sub></td>
    <td align="center"><sub><b>Listening stats</b>, counted on your PC</sub></td>
  </tr>
</table>

### One library for every source

- **Your own music files**: drag files or a whole folder onto any playlist. They play
  straight from your PC, with their tags and covers, and noobify finds them again if you
  move them.
- **YouTube**, including everything that only exists there: sped-up edits, live sets,
  bootleg remixes, covers. Search finds the record you mean first; if a song plays the
  wrong upload, pick another and it remembers.
- **SoundCloud**: tracks sit in the same library and queue as everything else, your
  SoundCloud likes and playlists show up in your library, and search has a SoundCloud tab.
- **Spotify**: sign in and your playlists, liked songs and albums come straight over, even
  playlists with thousands of songs. noobify only reads your account and never changes
  anything in it. Spotify is optional.

A Spotify playlist, a YouTube-only remix, a SoundCloud upload and an MP3 off your drive can
sit in the same playlist and play one after another. Your queue and your stats don't care
where a song came from.

### Offline mode

Your own files always play. Songs you've played from YouTube or SoundCloud are kept on your
disk, and the ones you like or save stay for good; download a playlist to be sure all of it
is there. With no internet, noobify plays what's on your PC and skips the rest until it's
back. **Work offline** in Settings keeps it off the internet whenever you choose, and **Use
it offline** on the first screen sets noobify up for your own music folders alone.

### Timed lyrics and music videos

Lyrics follow the song, word by word when the timing's there. The official music video
plays beside them, lined up with the record. The **Music video audio** setting (**Auto**,
**Always studio** or **Always video**) decides what you hear under a video: on Auto, a
song under a music video that lines up cleanly plays the studio record, so an explicit
song stays explicit under a clean video.

### Discord: listening parties and your status

- **Listening parties**: send a link and listen in sync with your friends. One shared
  queue, live reactions, and a recap card when the night ends. Friends need only noobify:
  no noobify account required.
- **Your Discord status**: with Discord open, your profile shows the song you're playing,
  and while you host a party it has a button to join it.
- One switch in Settings turns all of it off.

### No ads, no account, no tracking

There's no noobify account, and there never will be. No ads, no tracking or third-party
analytics, in the app or on the website. See [License and privacy](#license-and-privacy).

### Also in there

- **Crates**: over 150 scene crates by sound, place and era with real covers, plus Discogs
  records sorted by how few people own them. For You suggests songs from what you actually
  play.
- **Crossfade, Auto (DJ), Playlist Mix & Flow shuffle**: blend songs with Fade, Bass Swap,
  Overlap, Rise or beat-locked Auto (DJ) transitions, customize individual seams per
  playlist with local Preview, share Mix links, and order shuffled queues by tempo and key.
- **Storage, import & export**: move your offline song bank and cache to another drive from
  **Settings → Library**, export playlists to resumable portable folders (MP3, original
  audio or WAV with `.m3u8`), and import Apple Music, CSV, M3U, exported folders or your
  Spotify streaming history.
- **Listening stats**: time listened, top artists and songs, every play and streaks, all
  counted locally.
- Paste any Spotify, YouTube or SoundCloud playlist link to open it.
- Chapters for long mixes, and downloads as MP3 or WAV.
- **11 themes & Theme colors**: Desktop (follows your wallpaper, including Wallpaper Engine
  and video wallpapers), Dark, Midnight, Light, Ember, Skyline, Clear (Windows 11), Dusk,
  Sakura, Moss and Nord — plus a Theme colors customizer with contrast checks and shareable
  codes, and built-in visualisers.
- Last.fm scrobbling, global hotkeys, media keys and system media controls (Windows SMTC,
  macOS Now Playing, Linux MPRIS).

## Build from source

noobify is written in Rust with [egui](https://github.com/emilk/egui).

You need Windows and Rust stable (2024 edition):

```
git clone https://github.com/Xylloz/noobify
cd noobify
cargo build --release
```

noobify plays YouTube and SoundCloud through yt-dlp, ffmpeg and Deno. A release ships
them in `tools\` next to `noobify.exe`. Your own build uses winget's copies instead:

```
winget install yt-dlp.yt-dlp
winget install Gyan.FFmpeg
winget install DenoLand.Deno
```

Add `--offscreen` to keep a test window off your desktop and unfocused.

To build what's handed to other people, run `./package.sh` in WSL or Git Bash: it builds
with the `dist` profile and makes `dist/Noobify-<version>.zip` (portable) and, when
[Inno Setup 6](https://jrsoftware.org/isinfo.php) is installed
(`winget install JRSoftware.InnoSetup`), `dist/Noobify-<version>-setup.exe`. Either way it
comes with yt-dlp, ffmpeg and Deno, so nothing else has to be installed to run it.
`./package.sh --check` only says which Inno Setup and tools a build would use.

### Demo mode

Run with `--demo` to try noobify with sample songs and no accounts.

## Checks

```
./check.sh
```

This checks for warnings, runs the tests, and makes sure this version's release notes and
update manifest can be built. It takes a minute or two locally, compared with about
twenty on GitHub's runners, so it runs locally rather than in CI.

To run it before every push:

```
git config core.hooksPath .githooks
```

## Layout

| Where | What |
| --- | --- |
| `src/main.rs` | The app: state, sign-in, and the loop that ties everything together |
| `src/views.rs` | Everything that paints: pages, tiles, widgets |
| `src/settings.rs` | The Settings page |
| `src/player.rs`, `output.rs`, `eq.rs` | Playback, sound output, the equaliser |
| `src/youtube.rs`, `procs.rs`, `bank.rs` | yt-dlp and ffmpeg, helper processes, the song bank |
| `src/api.rs`, `auth.rs`, `session.rs`, `shelf.rs` | Spotify: Web API, sign-in, the Spotify session, the library |
| `src/library.rs` | Your own playlists and likes |
| `src/catalog.rs`, `details.rs` | Which record a song is, plus its tempo and key |
| `src/dig.rs`, `discogs.rs` | Crates and Discogs digging |
| `src/lyrics.rs`, `captions.rs` | Lyrics from LRCLIB, timed against YouTube captions |
| `src/video.rs` | Music videos lined up with the record |
| `src/viz.rs`, `scenes.rs`, `vibe.rs`, `theme.rs` | Visualisers, song colours, themes |
| `src/wallpaper.rs` | Wallpaper Engine, and video wallpapers behind the Desktop theme |
| `src/discord.rs`, `along.rs`, `link.rs` | Discord status, listening along, `noobify://` links |
| `src/panel.rs`, `keys.rs` | Windows' media panel, keyboard shortcuts |
| `src/update.rs`, `news.rs` | Updates, and What's new |
| `src/feedback.rs` | The in-app feedback form |
| `src/stats.rs`, `lastfm.rs` | Listening stats, Last.fm |
| `src/mem.rs`, `jobs.rs` | Memory tracking (`--trace`), background job scheduling |
| `relay/` | The listen-along relay and the "Play on noobify" page (Cloudflare Worker) |
| `site/` | noobify.xyz: the website's pages, and the Worker that hands the relay its paths |
| `assets/` | Fonts and the Skyline picture |

## The relay

Listening along runs through a Cloudflare Worker, with one Durable Object per room. It
passes the host's song, pauses and skips to up to nine friends, and stores nothing but the
host's key.

It also serves the "Play on noobify" page that opens when someone clicks a song's title on
Discord.

```
cd relay
npx wrangler dev                      # local, on :8787
node test.mjs http://127.0.0.1:8787   # a host and two listeners against it
```

To point a build at a local relay, set `NOOBIFY_RELAY=http://127.0.0.1:8787`.

## Contributing

Issues and pull requests are welcome. Please run `./check.sh` first.

Title commits `Area: what changed`, in plain words, like the ones in `git log`. If people
will notice the change, add a line for it in `CHANGELOG.md` under the next version.

## License and privacy

**Privacy.** noobify has no account, no ads, no tracking or third-party analytics: nothing
reports what you play. Your library, playlists, likes, listening stats and settings are
plain files in `%APPDATA%\noobify` on your PC; uninstall and delete that folder and it's
all gone. noobify talks to YouTube, Spotify, SoundCloud and the other services it uses
straight from your PC, and to noobify's downloads to check for updates. The one service we
run is the small relay for listening parties, which passes the song and who's in the party;
the room is wiped when it ends. Update checks are counted once per address per day by
version using a salted hash stored only until the daily 9 AM Eastern rollover (when the
hashes and salt are deleted); no raw IPs, device IDs, or cross-day history are ever
stored. The in-app feedback form is opt-in: what you write is
sent only when you click Send. [noobify.xyz/privacy](https://noobify.xyz/privacy)
lists everything it talks to.

**Trademarks.** Noobify is an independent open-source project and is not affiliated with, endorsed by, or sponsored by Spotify AB, Google LLC / YouTube, SoundCloud, Deezer, or Discord Inc.
All trademarks belong to their respective owners.

**License.**

[GNU General Public License, version 3](LICENSE) (GPL-3.0-only). Copyright © 2026 xylloz.
noobify ships with yt-dlp (Unlicense), ffmpeg (GPL) and Deno (MIT), each
under its own license. The Skyline theme's picture (`assets/skyline.jpg`) is artwork by
[catzz.work](https://catzz.work). It's credited to the artist and isn't covered by noobify's
license. The listening party's reaction emoji (`assets/twemoji`) are from
[Twemoji](https://github.com/jdecked/twemoji), © Twitter, Inc and other contributors,
licensed under [CC-BY 4.0](https://creativecommons.org/licenses/by/4.0/).

Also by others, each under its own license:

- The font built into noobify.exe, [JetBrainsMono Nerd Font](https://www.nerdfonts.com), is
  [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono), © The JetBrains Mono Project
  Authors, under the [SIL Open Font License 1.1](assets/JetBrainsMono-OFL.txt).
- The Spotify session uses [librespot](https://github.com/librespot-org/librespot)
  (`librespot-core` and its sister crates, MIT) for the library, playlists, lyrics and
  sign-in; it plays no sound. `vendor/librespot-core` is a copy with one change, described in `vendor/librespot-core/NOOBIFY.md`.
- The website's pages fall back to Selawik, © Microsoft
  Corporation, under the SIL Open Font License 1.1, where Segoe UI isn't installed.

The installer's `LICENSES.txt` lists what ships with noobify.

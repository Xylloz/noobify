<p align="center">
  <a href="https://noobify.xyz"><img src="site/public/favicon.svg" alt="noobify" width="96" height="96"></a>
</p>

<h1 align="center">noobify</h1>

<p align="center">
  <b>All your music. One fast, native player.</b><br>
  A lightweight, open-source music player for Windows, written in Rust. Your own files,
  YouTube, SoundCloud and your Spotify library in one place: offline, with timed lyrics,
  music videos and Discord listening parties. No ads, no account, no tracking.
</p>

<p align="center">
  <a href="https://noobify.xyz/releases"><img src="https://img.shields.io/badge/version-v0.5.0-orange" alt="Version 0.5.0"></a>
  <a href="https://noobify.xyz/download"><img src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D6" alt="Windows 10 and 11"></a>
  <img src="https://img.shields.io/badge/Rust-2024%20edition-B7410E?logo=rust" alt="Rust, 2024 edition">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-blue" alt="License: GPL-3.0"></a>
  <a href="#memory-measured"><img src="https://img.shields.io/badge/idle%20RAM-~51%20MB-2ea44f" alt="About 51 MB of RAM when idle"></a>
  <a href="https://noobify.xyz"><img src="https://img.shields.io/badge/website-noobify.xyz-8A2BE2" alt="Website: noobify.xyz"></a>
  <!-- Discord: once noobify's server exists, drop its invite badge here, for example
  <a href="https://discord.gg/INVITE"><img src="https://img.shields.io/discord/SERVER_ID?logo=discord&label=Discord" alt="Discord"></a> -->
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

**[Download the installer](https://noobify.xyz/download)** (always the newest
`Noobify-<version>-setup.exe`) and open it. It runs on Windows 10 or 11, 64-bit, installs
without admin rights, and updates itself from then on, each update checked before it's
installed.

If Windows says "Windows protected your PC", click **More info**, then **Run anyway**:
noobify isn't code signed yet. Every version, and what changed in it, is on
[noobify.xyz/releases](https://noobify.xyz/releases) and in [CHANGELOG.md](CHANGELOG.md).

## Why noobify

We got tired of choosing between listening on YouTube, which was never built for music,
and the Spotify desktop app, which is heavy and keeps the good stuff behind Premium. So
we made our own: one native program that draws its own window, with no browser engine
inside.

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
    <td width="50%"><img src="site/public/img/dig-1024.png" alt="The Dig in noobify"></td>
    <td width="50%"><img src="site/public/img/stats-1024.png" alt="Listening stats in noobify"></td>
  </tr>
  <tr>
    <td align="center"><sub><b>The Dig</b>: music you'd never have found</sub></td>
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
  playlists with thousands of songs. A Spotify account on the free plan plays whatever
  you pick, in any order. noobify only reads your account and never changes anything in
  it. Spotify is optional.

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
Spotify Premium song under a music video that lines up cleanly plays the record you have
saved, so an explicit song stays explicit under a clean video.

### Discord: listening parties and your status

- **Listening parties**: send a link and listen in sync with your friends. One shared
  queue, live reactions, and a recap card when the night ends. Friends need only noobify:
  no accounts, no Premium.
- **Your Discord status**: with Discord open, your profile shows the song you're playing,
  and while you host a party it has a button to join it.
- One switch in Settings turns all of it off.

### No ads, no account, no tracking

There's no noobify account, and there never will be. No ads, trackers or analytics, in the
app or on the website. See [License and privacy](#license-and-privacy).

### Also in there

- The Dig: crates by sound, place and era, plus Discogs records sorted by how few people
  own them. For you suggests songs from what you actually play.
- Listening stats: time listened, top artists and songs, every play and streaks. Import
  your Spotify history to start with years of it.
- Paste any Spotify, YouTube or SoundCloud playlist link to open it.
- Chapters for long mixes, and downloads as MP3 or WAV.
- Themes and visualisers. The Desktop theme follows your wallpaper, Wallpaper Engine and
  video wallpapers included.
- Last.fm scrobbling, a global play/pause hotkey, media keys and Windows' media panel.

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

### Demo mode and screenshots

`--demo` runs with example songs and no accounts. These flags go well with it:

| Flag | What it does |
| --- | --- |
| `--now` | Opens Now Playing |
| `--page liked\|album\|artist` | Opens that page |
| `--stats [span] --stats-all` | Opens listening stats |
| `--stats-open N` | Opens stats with a section expanded |
| `--theme N` | 0 Desktop, 1 Dark, 2 Midnight, 3 Light, 4 Ember, 5 Skyline |
| `--size WxH` | Sets the window size |
| `--no-queue` | Hides the queue panel |
| `--no-lyrics` | Hides the lyrics on Now Playing |

Set `NOOBIFY_DEMO_ART` to a folder of covers (`01.jpg`, `02.jpg` and so on) and the demo
uses them, with a visualiser that moves without sound. If the folder also has a `set.json`
(real songs, covers, artist photos and lyrics), the demo uses those instead of its own
songs. That's how demo screenshots are made.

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

## Releasing

1. Bump `version` in `Cargo.toml`.
2. Write its section of `CHANGELOG.md`: a one-line summary, then **New**, **Improved**,
   **Changed** and **Fixed**. The app's What's new window and the update offer both come
   from this.
3. Commit, then run `./release.sh --publish`, in WSL or Git Bash.

`release.sh` takes it from there, on your own machine, in a couple of minutes:

- runs the tests
- builds with the `dist` profile and packages the zip and the installer (`package.sh`:
  Inno Setup 6, [`installer.iss`](installer.iss), and the tools it keeps between builds)
- uploads to noobify's downloads (a Cloudflare R2 bucket served at
  `https://downloads.noobify.xyz`, with `wrangler`): the version's files first, then
  `releases.json` and `latest.json`, which installed copies read
- tags the commit

`./release.sh --publish --also-github` also mirrors the release to
[noobify-releases](https://github.com/Xylloz/noobify-releases) with `gh`, where copies up
to 0.5.0-beta.15 look for updates.

Pushing a version tag still runs [`.github/workflows/release.yml`](.github/workflows/release.yml),
which builds on GitHub and publishes to GitHub's releases alone. Code signing through
SignPath is wired in there. It turns on once the project's SignPath variables are set. See
[`CODE_SIGNING_POLICY.md`](CODE_SIGNING_POLICY.md).

For a hotfix, add a fourth number: `version = "0.3.6+1"`, tagged `v0.3.6.1`. `release.sh`
explains the details.

## Layout

| Where | What |
| --- | --- |
| `src/main.rs` | The app: state, sign-in, and the loop that ties everything together |
| `src/views.rs` | Everything that paints: pages, tiles, widgets |
| `src/settings.rs` | The Settings page |
| `src/player.rs`, `output.rs`, `eq.rs` | Playback, sound output, the equaliser |
| `src/youtube.rs`, `procs.rs`, `bank.rs` | yt-dlp and ffmpeg, helper processes, the song bank |
| `src/api.rs`, `auth.rs`, `session.rs`, `shelf.rs` | Spotify: Web API, sign-in, the playback session, the library |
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
| `src/stats.rs`, `lastfm.rs` | Listening stats, Last.fm |
| `src/mem.rs`, `jobs.rs` | Memory tracking (`--trace`), background job scheduling |
| `relay/` | The listen-along relay and the "Play on noobify" page (Cloudflare Worker) |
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
npx wrangler deploy
```

To point a build at a local relay, set `NOOBIFY_RELAY=http://127.0.0.1:8787`.

## Contributing

Issues and pull requests are welcome. Please run `./check.sh` first.

Title commits `Area: what changed`, in plain words, like the ones in `git log`. If people
will notice the change, add a line for it in `CHANGELOG.md` under the next version.

## License and privacy

**Privacy.** noobify has no account, no ads, no analytics and no telemetry: nothing
reports what you play. Your library, playlists, likes, listening stats and settings are
plain files in `%APPDATA%\noobify` on your PC; uninstall and delete that folder and it's
all gone. noobify talks to YouTube, Spotify, SoundCloud and the other services it uses
straight from your PC, and to noobify's downloads to check for updates. The one service we
run is the small relay for listening parties, which passes the song and who's in the party;
the room is wiped when it ends. Update checks are deduplicated in memory with a
daily-rotating salt to count approximate daily users per version; no IPs, device IDs, or
cross-day history are ever stored. The in-app feedback form is opt-in: what you write is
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
- Spotify playback uses [librespot](https://github.com/librespot-org/librespot)
  (`librespot-core` and its sister crates, MIT); `vendor/librespot-core` is a copy with one
  change, described in `vendor/librespot-core/NOOBIFY.md`.
- The website's pages fall back to Selawik, © Microsoft
  Corporation, under the SIL Open Font License 1.1, where Segoe UI isn't installed.

The installer's `LICENSES.txt` lists what ships with noobify.

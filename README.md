# noobify

A music player for Windows with your YouTube, Spotify and SoundCloud music all in one place.
One library, one queue, one search, for all of it.

We got tired of choosing between listening on YouTube, which was never built for music,
and the Spotify desktop app, which is heavy and keeps the good stuff behind Premium. So
we made our own.

Written in Rust with [egui](https://github.com/emilk/egui). Free, under the GNU GPL, version 3.

<p align="center">
  <img src="https://raw.githubusercontent.com/Xylloz/noobify-releases/main/brand/now-playing.png" alt="Now Playing with synced lyrics, in the Skyline theme" width="880">
</p>

<table>
  <tr>
    <td width="50%"><img src="https://raw.githubusercontent.com/Xylloz/noobify-releases/main/brand/home.png" alt="Home, in the Midnight theme"></td>
    <td width="50%"><img src="https://raw.githubusercontent.com/Xylloz/noobify-releases/main/brand/stage.png" alt="The Stage visualiser, in the Ember theme"></td>
  </tr>
  <tr>
    <td align="center"><sub><b>Home</b> · Midnight</sub></td>
    <td align="center"><sub><b>Stage visualiser</b> · Ember</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="https://raw.githubusercontent.com/Xylloz/noobify-releases/main/brand/stats.png" alt="Listening stats"></td>
    <td width="50%"><img src="https://raw.githubusercontent.com/Xylloz/noobify-releases/main/brand/liked.png" alt="Liked Songs, in the Ember theme"></td>
  </tr>
  <tr>
    <td align="center"><sub><b>Listening stats</b> · Midnight</sub></td>
    <td align="center"><sub><b>Liked Songs</b> · Ember</sub></td>
  </tr>
</table>

## Get it

**[Download the installer](https://noobify.xyz/download)** (always the
newest `Noobify-<version>-setup.exe`) and open it. If Windows says "Windows protected your
PC", click **More info**, then **Run anyway**: noobify isn't code signed yet. Installed
copies update themselves.

The [releases page](https://github.com/Xylloz/noobify-releases) has the full tour for
people installing it. What changed in each version is in [CHANGELOG.md](CHANGELOG.md).

## Why noobify

**Over listening on YouTube**

- Just the music. No ads, no tab to keep open, and it keeps playing while you do other
  things.
- A real queue, playlists and a library, instead of whatever autoplay picks next.
- Search finds the record you mean first. And everything that only exists on YouTube is
  right there too: sped-up edits, live sets, bootleg remixes, covers. Search for it and
  it plays like any other song. If a song plays the wrong upload, pick another and it
  remembers.
- Synced lyrics, word by word when the timing's there, and the official music video lined
  up with the record when you feel like watching.

**Over the Spotify app**

- Your playlists, liked songs and albums come straight over, even playlists with
  thousands of songs. Local files in them show up too, played from YouTube's copy of
  the same song.
- A free account plays whatever you pick, in any order.
- About half the memory of the Spotify desktop app. It only reads your account and never
  changes anything in it.
- Listen along with friends on Discord for free. Nobody needs Premium.

**Over SoundCloud**

- SoundCloud tracks sit in the same library and queue as everything else, and your
  SoundCloud likes and playlists show up in your library.
- Search has a SoundCloud tab, so the underground stuff is one click away.

**All in one place.** A Spotify playlist, a YouTube-only remix, a SoundCloud upload and an
MP3 off your hard drive can sit in the same playlist and play one after another. Drag your
own music files (or a whole folder) onto any playlist: they play straight from your PC,
with their tags and covers, and noobify finds them again if you move them. Your library, your queue and your
stats don't care where a song came from.

**Fast, and no servers of ours.** noobify is a native app, not a website in a window. It
talks to YouTube, Spotify and SoundCloud straight from your PC: no noobify account, and
nothing of yours stored anywhere but your PC. The only thing we run is the small relay
that makes listen-along work. Songs you play are kept on your PC, so replays start
instantly, and searches and lyrics are kept too, so it asks those services far less often.
If YouTube asks it to slow down anyway, noobify keeps playing what's already on your PC and
fills in from SoundCloud until it's back.

## Also in there

- The Dig: crates by sound, place and era, plus Discogs records sorted by how few people
  own them. For you suggests songs from what you actually play.
- Listening stats: time listened, top artists and songs, every play and streaks. Import
  your Spotify history to start with years of it.
- Your song on your Discord status, with buttons for friends to listen along.
- Paste any Spotify, YouTube or SoundCloud playlist link to open it.
- Your own playlists, kept on your PC, with songs from anywhere.
- Chapters for long mixes, and downloads as MP3 or WAV.
- Themes and visualisers. The Desktop theme follows your wallpaper, Wallpaper Engine and
  video wallpapers included.
- Last.fm scrobbling, a global play/pause hotkey, media keys and Windows' media panel.
- Updates itself. Downloads are verified, and it never asks for admin rights.

## Building

You need Windows and Rust stable (2024 edition):

```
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
songs. That's how the screenshots above are made.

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

## License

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

# noobify

A music player for Windows. YouTube and SoundCloud in one place, plus your Spotify
library if you want it.

We wanted a proper music player for YouTube, without the clunkiness of listening on
YouTube or the weight of the Spotify desktop app. So we made one.

It has search, crates to dig through, suggestions from what you actually play, synced
lyrics, music videos, visualisers and downloads. Your song shows on your Discord status,
and friends can listen along.

Written in Rust with [egui](https://github.com/emilk/egui). Free and MIT licensed.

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

**[Download the installer](https://relay.example.invalid/download)** (always the
newest `Noobify-<version>-setup.exe`) and open it. If Windows says "Windows protected your
PC", click **More info**, then **Run anyway**: noobify isn't code signed yet. Installed
copies update themselves.

The [releases page](https://github.com/Xylloz/noobify-releases) has the full tour for
people installing it. What changed in each version is in [CHANGELOG.md](CHANGELOG.md).

## What makes it different

- **It plays the real song.** Sped-up edits, lyric videos, live versions and covers are
  skipped in favour of the actual record. If it picks wrong, choose another upload and it
  remembers.
- **Your Spotify, YouTube and SoundCloud music, all in one place.** One library and one
  queue for all three. Spotify playlists with thousands of songs open fine, local files
  in them included. It only reads your Spotify account.
- **Free listen-along on Discord.** Your song shows on your status, and friends can join
  and hear the same thing at the same moment. Nobody needs Premium.
- **Lyrics and videos in sync.** Synced lyrics from LRCLIB, word by word when the timing's
  there, and the official music video lined up with the record.
- **Music you haven't heard.** The Dig has crates by sound, place and era, plus Discogs
  records sorted by how few people own them. For you suggests from what you actually play.
- **Stats whenever you want.** Time listened, top artists and songs, every play and
  streaks. Import your Spotify history to start with years of it.
- **Native and light.** Rust and egui, not a browser. Songs you've played are kept on your
  PC, so replays start instantly.

## Everything else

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
   **Changed** and **Fixed**. The app's What's new window, the GitHub release and the
   update offer all come from this.
3. Commit, then tag and push: `git tag v0.3.8 && git push origin v0.3.8`.

[`.github/workflows/release.yml`](.github/workflows/release.yml) takes it from there:

- runs the tests
- builds with the `dist` profile and fetches the tools
- packages the zip and the installer (Inno Setup 6, [`installer.iss`](installer.iss))
- publishes to [noobify-releases](https://github.com/Xylloz/noobify-releases) with
  `release.sh`, uploading `latest.json` last

Code signing through SignPath is already wired in. It turns on once the project's SignPath
variables are set. See [`CODE_SIGNING_POLICY.md`](CODE_SIGNING_POLICY.md).

You can also run `package.sh` and `release.sh` by hand, in WSL or Git Bash.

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

[MIT](LICENSE). noobify ships with yt-dlp (Unlicense), ffmpeg (GPL) and Deno (MIT), each
under its own license. The Skyline theme's picture (`assets/skyline.jpg`) is artwork by
[catzz.work](https://catzz.work). It's credited to the artist and isn't covered by the MIT
license.

# noobify

A music player for Windows: YouTube and SoundCloud in one place, with your Spotify
library if you want it. Search, crates to dig through, recommendations from what you
really play, synced lyrics, music videos, visualisers, downloads, and your song on your
Discord status, with friends able to listen along.

Written in Rust with [egui](https://github.com/emilk/egui). Free, MIT.

**[Download it](https://github.com/Xylloz/noobify-releases/releases/latest)**: run
`Noobify-<version>-setup.exe`. Installed copies update themselves. What's in each
version is in [CHANGELOG.md](CHANGELOG.md).

## Building

On Windows, with Rust stable (2024 edition):

```
cargo build --release
```

noobify plays YouTube and SoundCloud through yt-dlp, ffmpeg and Deno. A release carries
them in `tools\` next to `noobify.exe`; a build of your own finds winget's copies:

```
winget install yt-dlp.yt-dlp
winget install Gyan.FFmpeg
winget install DenoLand.Deno
```

Run with `--offscreen` to keep a test window off the desktop and unfocused.

## Checks

```
./check.sh
```

No warnings, the tests, and that this version's release notes and update manifest can
be made. It takes a minute or two here, against twenty on GitHub's runners, so it runs
on this machine rather than in CI. To run it before every push:

```
git config core.hooksPath .githooks
```

## Releasing

1. Raise `version` in `Cargo.toml`.
2. Write its section of `CHANGELOG.md`: a one-line summary, then **New**, **Improved**,
   **Changed** and **Fixed**. The app's What's new window, the GitHub release and the
   update offer all come from it.
3. Commit, then tag and push: `git tag v0.3.8 && git push origin v0.3.8`.

[`.github/workflows/release.yml`](.github/workflows/release.yml) then tests, builds with
the `dist` profile, fetches the tools, packages the zip and the installer (Inno Setup 6,
[`installer.iss`](installer.iss)), and publishes to
[noobify-releases](https://github.com/Xylloz/noobify-releases) with `release.sh`, uploading
`latest.json` last. Signing through SignPath is wired in and runs once the project's
SignPath variables are set; see [`CODE_SIGNING_POLICY.md`](CODE_SIGNING_POLICY.md).

`package.sh` and `release.sh` also run by hand, in WSL or Git Bash. A hotfix is a
fourth number (`version = "0.3.6+1"`, tagged `v0.3.6.1`); `release.sh` explains.

## Layout

| Where | What |
| --- | --- |
| `src/main.rs` | The app: state, sign-in, and the loop that ties the rest together |
| `src/views.rs` | Everything that paints: pages, tiles, widgets |
| `src/settings.rs` | The Settings page |
| `src/player.rs`, `output.rs`, `eq.rs` | Playback, sound output, the equaliser |
| `src/youtube.rs`, `procs.rs`, `bank.rs` | yt-dlp and ffmpeg, the helper processes, the song bank |
| `src/api.rs`, `auth.rs`, `session.rs`, `shelf.rs` | Spotify: Web API, sign-in, the playback session, the library |
| `src/library.rs` | Your own playlists and likes |
| `src/catalog.rs`, `details.rs` | Which record a song is, its tempo and key |
| `src/dig.rs`, `discogs.rs` | Crates and digging by Discogs |
| `src/lyrics.rs`, `captions.rs` | Lyrics from LRCLIB, timed against YouTube captions |
| `src/video.rs` | Music videos lined up with the record |
| `src/viz.rs`, `scenes.rs`, `vibe.rs`, `theme.rs` | Visualisers, song colours, themes |
| `src/discord.rs`, `along.rs`, `link.rs` | Discord status, listening along, `noobify://` links |
| `src/panel.rs`, `keys.rs` | Windows' media panel, keyboard shortcuts |
| `src/update.rs`, `news.rs` | Updates, and What's new |
| `src/stats.rs`, `lastfm.rs` | Listening stats, Last.fm |
| `src/mem.rs`, `jobs.rs` | Where memory goes (`--trace`), what runs when |
| `relay/` | The listen-along relay and "Play on noobify" page (Cloudflare Worker) |
| `assets/` | Fonts and the Skyline picture |
| `docs/` | Notes and plans |

## The relay

Listening along goes through a Cloudflare Worker with one Durable Object per room. It
passes the host's song, pauses and jumps to up to nine friends, and keeps nothing but
the host's key. It also serves the "Play on noobify" page that a song's title on Discord
opens.

```
cd relay
npx wrangler dev                      # local, on :8787
node test.mjs http://127.0.0.1:8787   # a host and two listeners against it
npx wrangler deploy
```

Point a build at a local relay with `NOOBIFY_RELAY=http://127.0.0.1:8787`.

## Contributing

Issues and pull requests are welcome. Run `./check.sh` first. Commits are titled
`Area: what changed`, plainly, like the ones in `git log`. A change people will notice
gets a line in `CHANGELOG.md` under the next version.

## License

[MIT](LICENSE). noobify comes with yt-dlp (Unlicense), ffmpeg (GPL) and Deno (MIT),
each under its own license. The Skyline theme's picture (`assets/skyline.jpg`) is
artwork by [catzz.work](https://catzz.work), credited to the artist and not covered by
the MIT license.

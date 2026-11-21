# Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by
[SignPath Foundation](https://signpath.org).

## What is signed

Each release's `noobify.exe` and its installer, `Noobify-<version>-setup.exe`. They are
built from this repository's source by GitHub Actions
([`.github/workflows/release.yml`](.github/workflows/release.yml)) when a version tag
is pushed, and signed by SignPath in the same run. Nothing built anywhere else is
signed.

The programs noobify comes with (yt-dlp, ffmpeg, Deno) are other projects' work and
are not signed with this certificate. They are shipped as their own projects release
them; see `LICENSES.txt` in each release.

## Team

- Committers and reviewers: [Xylloz](https://github.com/Xylloz)
- Approvers: [Xylloz](https://github.com/Xylloz)

Every signing request is approved by hand.

## Privacy

noobify is a music player, and it talks to other services only to do what its user
asks of it:

- **Music, videos and search**: YouTube and YouTube Music, SoundCloud, Deezer (song
  information and covers), Discogs and MusicBrainz (record information), LRCLIB
  (lyrics).
- **Accounts the user connects**: Spotify, SoundCloud, Last.fm (scrobbling) and
  Discogs, only once signed in to from Settings.
- **Discord status**: on unless switched off in Settings; it talks only to the Discord
  app running on the same computer (nothing goes over the network from noobify), which
  shows the playing song on the user's profile if the user lets Discord share activity.
- **Updates**: once a day, noobify reads a small file from this project's GitHub
  releases to see whether a newer version is out.

What it sends is what each request needs: a search, a song's name, the account's
sign-in. Settings, history and saved songs stay on the user's computer, in
`%APPDATA%\noobify`. noobify has no servers of its own and collects nothing.

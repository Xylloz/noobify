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
- **Discord status**: on unless switched off in Settings; it talks to the Discord app
  running on the same computer, which shows the playing song on the user's profile if
  the user lets Discord share activity.
- **Listening along**: while the Discord status is on and a song plays, noobify keeps a
  room open on this project's relay (a Cloudflare Worker, source in `relay/`), so
  friends who click Join on Discord can follow along. The relay passes on the song
  playing, where it is and whether it's paused, to at most nine listeners. It is told no
  names or accounts and keeps only the room's key. Clicking a song's title on someone's
  Discord status opens a page on the same relay that hands the song to noobify.
- **Updates**: once a day, noobify reads a small file from this project's GitHub
  releases to see whether a newer version is out.

What it sends is what each request needs: a search, a song's name, the account's
sign-in. Settings, history and saved songs stay on the user's computer, in
`%APPDATA%\noobify`. The relay above is noobify's only server, and it collects nothing.

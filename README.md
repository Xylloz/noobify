# noobify

A music player for Windows: YouTube and SoundCloud in one place, with your Spotify
library if you want it. Search, crates to dig through, recommendations
from what you really play, lyrics, music videos, visualisers, downloads, and your song
on your Discord status.

**[Download the latest release](https://github.com/Xylloz/noobify-releases/releases/latest)**:
run `Noobify-<version>-setup.exe`. Installed copies update themselves.

## Building

Rust (stable, 2024 edition) on Windows:

```
cargo build --release
```

`package.sh` makes the portable zip and the installer (Inno Setup 6), and
`release.sh` a release; both run in WSL or Git Bash. Releases are built and signed
by GitHub Actions; see [`CODE_SIGNING_POLICY.md`](CODE_SIGNING_POLICY.md).

## License

[MIT](LICENSE). noobify comes with yt-dlp (Unlicense), ffmpeg (GPL) and Deno (MIT),
each under its own license. The Skyline theme's picture (`assets/skyline.jpg`) is
artwork by [catzz.work](https://catzz.work), credited to the artist and not covered
by the MIT license.

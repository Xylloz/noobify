# noobify

A Windows music player: Rust 2024, egui/eframe 0.37. Built from WSL with `cargo.exe`.

## Build and test
- Always pass `--target-dir` (e.g. `target/side8`). e2e builds: `--features e2e --target-dir target/e2e`.
- `cargo.exe test -q --target-dir <dir>`; the party test: `node scripts/party-e2e.mjs` (needs the e2e build).
- Release: bump Cargo.toml, add a CHANGELOG section, commit, `./release.sh --publish`, `git push origin next v<tag>` (the pre-push hook runs the suite and the party test).
- Don't run `cargo fmt`. Commits end with the Co-Authored-By trailer.

## Never disturb the user
- No visible windows, consoles or focus stealing. Launch noobify only with `--offscreen`, from `--features dev`/`e2e` builds, never from inside %TEMP%.
- Test profiles: APPDATA/LOCALAPPDATA under a fresh temp dir, deleted after. The real profile (%APPDATA%\noobify) is read-only to us.
- Never touch the user's running noobify or port 47886. Never use the deployed relay in tests: set `NOOBIFY_RELAY` to a local `wrangler dev`.
- Don't hammer YouTube/Spotify/SoundCloud; offscreen runs are sealed unless `--net`.
- Never commit tokens, `dist/`, `dist.rar` or `docs/`. User data stays local.
- Switches and `NOOBIFY_*` env reads go through `crate::args`; dev-only switches need `--features dev`.

## Rules that must hold (ask before changing any)
- **The music filter** ("is this video music at all", `youtube::filed_as_music`/`among`) decides which songs Home, crates, playlists, radio and search show. It behaves as in 0.5.0-beta.8: only a video YouTube said isn't music is left out; unchecked or out-of-checks means shown (since beta.9 also for the part of a batch the checks left can't reach). Saving requests never changes which songs appear.
- **YouTube player checks**: 60 per rolling hour, saved across restarts (`limits::Hourly`). The last 20 (`CHECKS_KEPT_FOR_SONGS`) are only for the song playing now: its own upload and, for a record, its video candidates, at most a few per song per hour. Everything else (the music filter, search-row kinds, `video::ahead`) stops at 20 left.
- **Music video lookups** answer video / no video / couldn't tell. Only the first two are remembered; "couldn't tell" is retried later, never while YouTube is holding noobify back.

## Working with the user
- Fix root causes, not symptoms. Say plainly what wasn't verified.
- When a request could mean two things (which "videos", which "checks"), ask before acting. Name what a change must not change, and flag any change to what users see that wasn't asked for.
- Agents' merges get reviewed, especially deletions, keys, `along.rs` and the relay.

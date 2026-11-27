# noobify

A Windows music player: Rust 2024, egui/eframe 0.37. Built from WSL with `cargo.exe`.

Agents' rules are in `AGENTS-RULES.md` in the repo, never in a scratch folder. A brief names that file. An agent that can't open it stops and says so.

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

## Briefs, claims and size
- A brief to an agent quotes the user's own words for the request, then says what must not change. No paraphrase in place of the quote.
- Before stating how noobify, or a vendor (YouTube, Spotify, Discord, Steam, Windows), behaves: read the code or the vendor's page, in this session. Otherwise say "unverified".
- "Done", "pushed", "released" only after the command's output shows it.
- Before a change, say how big it is (files, rough lines) and what it removes. If it's bigger than the request sounded, ask first.
- Removing or simplifying an option, a screen or a permission is a change users see: ask.
- A topic marked "plan only" (the phone app) isn't built, scaffolded or branched until the user says to.

## Data, network and the PC
- Demo data (clips, screenshots, seeds) is mostly well-known public songs. Your library may be a minority mixed in. Never your library alone, your playlists, history or followed artists.
- Nothing on the site or in a clip says or hints that it's a demo.
- `--net` runs: the cap is `--net-budget` (30 per service by default), enforced in `limits::gate`, not by the agent counting. Before any `--net` run, do the same run sealed and count what noobify itself would ask.
- Stop at the first refusal or "Sign in to confirm you're not a bot". Don't retry.
- No pings, counters, "I'm running" calls or usage numbers leave the PC, however anonymous. Counts come only from what a download already tells GitHub.
- WSL: `-j 4` on every `cargo.exe` build and test. One build or one noobify run at a time across all agents. No scans of thousands of files on /mnt/c (never `find` over `target/`). On "Input/output error": stop and report.
- Under `cfg(test)`, `config::dir()` is the test run's own folder. A new path helper goes through it; none reads `APPDATA` itself.
- Any cleanup that deletes files (song bank, covers, caches) has a test that liked, saved and downloaded songs survive it. Reviewed before merge.

## Oversight
- A fix that adds a special case, a retry or a longer timeout is a band-aid until shown otherwise: say what the cause is, in one sentence, before writing it.
- The main agent reads every agent's diff before reporting it as done, and says which parts it didn't read.

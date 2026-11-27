# Rules for every agent working on noobify

Read this fully before starting, and follow it exactly. Every brief to an agent points here.

## Briefs and scope
- Quote the user's request word for word in every brief. Don't paraphrase it.
- List what must not change.
- If a word could mean two parts of the system (which "videos", which "checks"), ask one short question before touching code.
- Never add a cap, lockout, filter, wait or fallback the user didn't ask for. Never apply a remote service's limiter or backoff to local files or cached data.
- Flag any change users would see that wasn't asked for.

## Saying how things work
- Read the exact code in the current session before saying how anything behaves, ours or a vendor's.
- If you didn't read it or run it, say "unverified".
- Fix root causes, not symptoms. Say plainly what wasn't verified.

## Tests
- Back each rule with a test that checks it holds every time, not a promise in a comment.
- Any cleanup or eviction path needs a test covering every key format: own:, deezer:, discogs:, soundcloud:, PL_ and Spotify ids.
- Any Home or Dig request test must cover a returning user's profile with history, not only an empty one.
- A new test should fail on the old code. Check that it does.

## Review before merging
- Some branches go to cross-model review (Gemini via Orca) before merging, never only to another subagent of the same model. That means any branch that does one of these:
  - touches bank.rs, limits.rs, net.rs, youtube.rs, player.rs, along.rs, relay/, update.rs or secrets.rs;
  - deletes files;
  - adds limits.
- Check contracts between modules when merging an agent's work. Pay most attention to deletions, keys, along.rs and the relay.

## Never disturb the user
- No visible windows, consoles or focus stealing.
- Launch noobify only with `--offscreen`, and only from `--features dev` or `--features e2e` builds.
- Run PowerShell `-NoProfile -WindowStyle Hidden`. Never `start` a window.
- Never run an exe from inside %TEMP%.
- Never touch the user's running noobify or port 47886. Kill only processes whose exe is under your own --target-dir.
- Never register global hotkeys in tests.

## Profiles and data
- Test profiles: point APPDATA and LOCALAPPDATA at a fresh temp dir, and delete it afterwards.
- The real profile is never written to.
- Demo data may use the user's library only as a minority, mixed in with well-known public songs. Never use it alone, and never use their playlists, history or followed artists.
- Never send the user's name, email or project details to outside services.
- Never print, log or commit tokens or secrets. Never commit dist/, dist.rar or docs/.
- Never use the user's Spotify token or sign in to anything.

## Network
- Runs are sealed (no network) unless the brief allows `--net` and gives a budget.
- YouTube: at most 30 requests in any hour, logged with timestamps. Stop at the first refusal or "Sign in to confirm you're not a bot".
- NOOBIFY_RELAY points only at a local `wrangler dev`. No real Discord.
- Other public services: at most 1 request a second.

## Building and commits
- Build with `cargo.exe -j 4` and your own `--target-dir target/<yours>`.
- Never run two builds or two noobify runs at once.
- No big scans of /mnt/c.
- On "Input/output error", stop and report. Don't retry.
- No `cargo fmt`. Switches and NOOBIFY_* env reads go through crate::args. Dev-only switches need `--features dev`.
- Commits end with `Co-Authored-By: <the model that actually wrote them> <noreply@anthropic.com>`. For example: Claude Opus 5.5, Claude Fable 5.2, Claude Sonnet 5.5.
- Commit only on your own branch or worktree. Never merge, push or deploy unless the user asked.
- Ask before changing the music filter, the YouTube player checks or the music-video lookup rules (see CLAUDE.md).
- Use they/them for people.

#!/usr/bin/env bash
# What every push is checked for, here rather than on GitHub (whose runners take
# twenty minutes for what this machine does in one or two): no warnings, the tests,
# and that this version's release notes and update manifest can be made. GitHub
# only builds, signs and publishes a release, when a version tag is pushed.
#
#   ./check.sh                       run it by hand
#   git config core.hooksPath .githooks
#                                    once per clone: then every git push runs it
#                                    first, and a failure stops the push
set -euo pipefail
cd "$(dirname "$0")"

begun=$SECONDS
say() { printf '%-10s %s\n' "$1" "$2"; }

out="$(cargo.exe check --release --message-format short 2>&1)" || { echo "$out" | grep -E "^(src|build).*error|^error" >&2; say check failed; exit 1; }
warnings="$(echo "$out" | grep -E "^(src|build)[^ ]*: warning" || true)"
[ -z "$warnings" ] || { echo "$warnings" >&2; say check "warnings: fix them first"; exit 1; }
say check ok

out="$(cargo.exe test --release -q 2>&1)" || { echo "$out" | grep -vE "^\s*$|^running|^test .* ok$" | tail -30 >&2; say tests failed; exit 1; }
say tests "$(echo "$out" | grep -oE "[0-9]+ passed" | head -1)"

# The listen-along relay's rooms, played with no network (needs node), and a listening
# party end to end: three test runs of a build made for it against a relay of their own
# (scripts/party-e2e.mjs, a minute or so; needs node and wrangler, fetched once by
# `npx wrangler@4`). Without them they are skipped; NOOBIFY_SKIP_E2E=1 skips the party.
if ! command -v node >/dev/null; then
  say relay "skipped: no node"
else
  out="$(node relay/test-room.mjs 2>&1)" || { echo "$out" | grep -v "^ok" >&2; say relay failed; exit 1; }
  say relay "$(echo "$out" | grep -c "^ok") checks ok"
  out="$(bash scripts/test-package-tools.sh 2>&1)" || { echo "$out" | grep -v "^ok" >&2; say tools failed; exit 1; }
  say tools "$(echo "$out" | grep -c "^ok") checks ok"
  out="$(bash scripts/test-unix-tools.sh 2>&1)" || { echo "$out" | grep -v "^ok" >&2; say unix-tools failed; exit 1; }
  say unix-tools "$(echo "$out" | grep -c "^ok") checks ok"
  out="$(node relay/test-download.mjs 2>&1)" || { echo "$out" | grep -v "^ok" >&2; say download failed; exit 1; }
  say download "$(echo "$out" | grep -c "^ok") checks ok"
  out="$(node relay/test-releases.mjs 2>&1)" || { echo "$out" | grep -v "^ok" >&2; say releases failed; exit 1; }
  say releases "$(echo "$out" | grep -c "^ok") checks ok"
  out="$(node relay/test-list.mjs 2>&1)" || { echo "$out" | grep -v "^ok" >&2; say lists failed; exit 1; }
  say lists "$(echo "$out" | grep -c "^ok") checks ok"
  out="$(node relay/test-discord.mjs 2>&1)" || { echo "$out" | grep -v "^ok" >&2; say discord failed; exit 1; }
  say discord "$(echo "$out" | grep -c "^ok") checks ok"
  out="$(node relay/test-song.mjs 2>&1)" || { echo "$out" | grep -v "^ok" >&2; say song failed; exit 1; }
  say song "$(echo "$out" | grep -c "^ok") checks ok"
  out="$(node relay/test-feedback.mjs 2>&1)" || { echo "$out" | grep -v "^ok" >&2; say feedback failed; exit 1; }
  say feedback "$(echo "$out" | grep -c "^ok") checks ok"
  out="$(node relay/test-stats.mjs 2>&1)" || { echo "$out" | grep -v "^ok" >&2; say stats failed; exit 1; }
  say stats "$(echo "$out" | grep -c "^ok") checks ok"
  out="$(node relay/test-live.mjs 2>&1)" || { echo "$out" | grep -v "^ok" >&2; say live failed; exit 1; }
  say live "$(echo "$out" | grep -c "^ok") checks ok"
  # What noobify.xyz hands to the relay (a shared playlist's paths among them).
  out="$(node site/test-routes.mjs 2>&1)" || { echo "$out" | grep -v "^ok" >&2; say routes failed; exit 1; }
  say routes "$(echo "$out" | grep -c "^ok") checks ok"
  # Layer 2 zero-popup static check (and its --prove mutation self-test).
  out="$(node scripts/check-no-popup.mjs 2>&1)" || { echo "$out" | grep -v "^ok" >&2; say nopopup failed; exit 1; }
  say nopopup "$(echo "$out" | grep -c "^ok") checks ok"
  out="$(node scripts/check-no-popup.mjs --prove 2>&1)" || { echo "$out" | grep -v "^ok" >&2; say nopopup-p failed; exit 1; }
  say nopopup-p "$(echo "$out" | grep -c "^ok") checks ok"
fi
if [ "${NOOBIFY_SKIP_E2E:-}" = 1 ]; then
  say e2e skipped
elif ! command -v node >/dev/null || ! (cd relay && timeout 60 npx --no-install wrangler@4 --version >/dev/null 2>&1); then
  say e2e "skipped: no node or wrangler"
else
  out="$(cargo.exe build --release --features e2e --target-dir target/e2e --message-format short 2>&1)" || { echo "$out" | grep -E "^(src|build).*error|^error" >&2; say e2e "build failed"; exit 1; }
  out="$(node scripts/party-e2e.mjs 2>&1)" || { echo "$out" | tail -60 >&2; say e2e failed; exit 1; }
  say e2e "$(echo "$out" | tail -1)"
  # The features run end to end with the same build (scripts/features-e2e.mjs).
  out="$(node scripts/features-e2e.mjs 2>&1)" || { echo "$out" | tail -60 >&2; say features failed; exit 1; }
  say features "$(echo "$out" | tail -1)"
fi

./release.sh --check
say release "notes and manifest for $(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1 | tr '+' '.') ok"

say done "in $((SECONDS - begun)) s"

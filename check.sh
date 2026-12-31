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

# cargo.exe from Windows (Git Bash) and WSL, where the Windows toolchain builds the
# Windows app; plain cargo on macOS and Linux, and wherever there is no cargo.exe.
if command -v cargo.exe >/dev/null 2>&1; then cargo=cargo.exe; else cargo=cargo; fi

# no_warnings <name> <cargo's output>: stops here when a build of noobify had any.
no_warnings() {
  local warnings
  warnings="$(echo "$2" | grep -E "^(src|build)[^ ]*: warning" || true)"
  [ -z "$warnings" ] || { echo "$warnings" >&2; say "$1" "warnings: fix them first"; exit 1; }
}

out="$($cargo check --release --message-format short 2>&1)" || { echo "$out" | grep -E "^(src|build).*error|^error" >&2; say check failed; exit 1; }
no_warnings check "$out"
say check ok

out="$($cargo test --release -q --message-format short 2>&1)" || { echo "$out" | grep -vE "^\s*$|^running|^test .* ok$" | tail -30 >&2; say tests failed; exit 1; }
no_warnings tests "$out"
say tests "$(echo "$out" | grep -oE "[0-9]+ passed" | head -1)"

# Runs `node <args>` (or `python`), says how many checks passed under `name`, and stops
# here with what failed when any did.
gate() {
  local name="$1"; shift
  local out
  out="$("$@" 2>&1)" || { echo "$out" | grep -v "^ok" >&2; say "$name" failed; exit 1; }
  say "$name" "$(echo "$out" | grep -c "^ok") checks ok"
}

# The listen-along relay's rooms, played with no network (needs node), and a listening
# party end to end: three test runs of a build made for it against a relay of their own
# (scripts/party-e2e.mjs, a minute or so; needs node and wrangler, fetched once by
# `npx wrangler@4`). Without them they are skipped; NOOBIFY_SKIP_E2E=1 skips the party.
if ! command -v node >/dev/null; then
  say relay "skipped: no node"
else
  # Layers 1-3: the invariants no test run catches (scripts/check-invariants.mjs), and
  # the zero-popup check (scripts/check-no-popup.mjs), each with its --prove mutation
  # self-test.
  gate invariants node scripts/check-invariants.mjs
  gate invariant-p node scripts/check-invariants.mjs --prove
  gate nopopup node scripts/check-no-popup.mjs
  gate nopopup-p node scripts/check-no-popup.mjs --prove
  # Every relay test there is (relay/test-*.mjs), so a new one can't be left out; the
  # ones driven against a running relay (given its address on the command line:
  # test-host, test-listen, test-party, test-v2) are run by hand, not here. (The relay is
  # a repository of its own, tested where it is checked out at relay/.)
  for t in relay/test-*.mjs; do
    [ -f "$t" ] || continue
    grep -q process.argv "$t" && continue
    gate "$(basename "$t" .mjs | sed 's/^test-//')" node "$t"
  done
  gate tools bash scripts/test-package-tools.sh
  gate unix-tools bash scripts/test-unix-tools.sh
  # What signs the update manifests, and that src/update.rs checks what it signs.
  gate signing node scripts/test-sign-manifest.mjs
  # What stops a release while any manifest served is unsigned.
  gate served node scripts/test-check-release-manifests.mjs
  if [ -d relay ]; then
    # What noobify.xyz hands to the relay (a shared playlist's paths among them).
    gate routes node site/test-routes.mjs
    # The website's one look: theme.rs colours, contrast, nothing private (no browser).
    gate brand node site/test-brand.mjs
  fi
fi
# The update manifests release.sh writes (scripts/release-manifests.py).
python="$(command -v python3 || command -v python || true)"
if [ -z "$python" ]; then
  say manifests "skipped: no python"
else
  gate manifests "$python" scripts/test-release-manifests.py
fi
if [ "${NOOBIFY_SKIP_E2E:-}" = 1 ]; then
  say e2e skipped
elif ! command -v node >/dev/null || ! (cd relay 2>/dev/null && timeout 60 npx --no-install wrangler@4 --version >/dev/null 2>&1); then
  say e2e "skipped: no node, wrangler or relay/"
else
  out="$($cargo build --release --features e2e --target-dir target/e2e --message-format short 2>&1)" || { echo "$out" | grep -E "^(src|build).*error|^error" >&2; say e2e "build failed"; exit 1; }
  no_warnings e2e "$out"
  out="$(node scripts/party-e2e.mjs 2>&1)" || { echo "$out" | tail -60 >&2; say e2e failed; exit 1; }
  say e2e "$(echo "$out" | tail -1)"
  # The features run end to end with the same build (scripts/features-e2e.mjs).
  out="$(node scripts/features-e2e.mjs 2>&1)" || { echo "$out" | tail -60 >&2; say features failed; exit 1; }
  say features "$(echo "$out" | tail -1)"
fi

./release.sh --check
say release "notes and manifest for $(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1 | tr '+' '.') ok"

say done "in $((SECONDS - begun)) s"

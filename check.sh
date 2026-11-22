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

./release.sh --check
say release "notes and manifest for $(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1 | tr '+' '.') ok"

say done "in $((SECONDS - begun)) s"

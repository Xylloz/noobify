#!/usr/bin/env bash
# Makes a release: the files to upload, and the manifests that tell installed copies
# of noobify a newer version is out (see src/update.rs).
#
# Releases go to noobify's own downloads, a Cloudflare R2 bucket served at
# https://downloads.noobify.xyz, and can be mirrored to a GitHub repository's releases
# as well, where copies up to 0.5.0-beta.15 look. Each of these follows from that
# unless set to something else:
#
#   NOOBIFY_DOWNLOAD_BASE  where the bucket is served: https://downloads.noobify.xyz
#   NOOBIFY_R2_BUCKET      the bucket: noobify-releases
#   NOOBIFY_UPDATE_URL     where this build will look for the manifest from now on:
#                          <base>/latest.json
#   NOOBIFY_DOWNLOAD_PAGE  a page for people to fetch a new version by hand, which is
#                          all a portable (zip) copy can offer: https://noobify.xyz/
#   NOOBIFY_NOTES          optional: the one line an update offer shows, in place of
#                          the summary line under this version in CHANGELOG.md.
#   NOOBIFY_RELEASES_JSON  optional: a file to take as the releases.json there now,
#                          instead of fetching <base>/releases.json when publishing.
#   NOOBIFY_RELEASE_REPO   the GitHub mirror, <owner>/<repo>: Xylloz/noobify-releases
#   WRANGLER               how Cloudflare's wrangler is run here: wrangler
#   NOOBIFY_SIGNING_KEY_FILE  the file with the private key the manifests are signed
#                          with (or NOOBIFY_SIGNING_KEY, the key itself), needed to
#                          publish: see scripts/sign-manifest.mjs
#
#   ./release.sh             build, test, write the manifests, list what to upload
#   ./release.sh --publish   then also upload it all to the bucket (--r2 says the same)
#   --also-github            with --publish: to the bucket, and to GitHub's releases
#                            with gh (--github says the same)
#   --github-only            with --publish: to GitHub's releases alone, as releases
#                            were made up to 0.5.0-beta.15 (the build on GitHub does)
#   ./release.sh --check     only that this version's notes and manifests can be made;
#                            nothing is built, fetched or uploaded (check.sh runs it
#                            before every push)
#   --packaged               use what package.sh already made in dist (the GitHub
#                            build tests, packages and signs in steps of its own)
#
# What is in the bucket, under the base (src/update.rs and relay/src/index.js read
# exactly this; scripts/release-manifests.py writes the manifests and says what is in
# them):
#
#   v<version>/Noobify-<version>-setup.exe   kept as they are for good: served as
#   v<version>/Noobify-<version>.zip         never changing
#   v<version>/manifest.json
#   releases.json                            every version published
#   latest.json                              the newest stable version's manifest
#   latest-experimental.json                 the newest experimental version's
#
# The files of a version are uploaded first and the three at the top last, so nothing a
# copy of noobify reads ever names a file that isn't there yet.
#
# To release: raise `version` in Cargo.toml, write its section of CHANGELOG.md (the
# app's What's new and the update offer both come from it), commit, then
#   ./release.sh --publish
#
# A hotfix is a fourth number: 0.3.6.1, written `version = "0.3.6+1"` in Cargo.toml
# (Cargo holds three numbers; the app reads it as 0.3.6.1) and tagged v0.3.6.1. Its
# CHANGELOG.md section is one line, "Fixes for 0.3.6.", which is all the release and
# the update offer say; the app shows no What's new for it. Say what was fixed in the
# commits.
#
# An experimental version is the next version's numbers and "-beta.N": 0.5.0-beta.1,
# written so in Cargo.toml and tagged v0.5.0-beta.1, with its own CHANGELOG.md section.
# Its manifest is latest-experimental.json, where copies with experimental updates on
# look; latest.json, which every copy looks at, stays the newest stable one's. (On
# GitHub it is a pre-release, and that manifest is kept on the standing "experimental"
# release.)
set -euo pipefail
cd "$(dirname "$0")"

publish=""
packaged=""
check=""
r2=1
github=""
# python3 here, python on a GitHub runner.
python="${PYTHON:-python3}"
# UTF-8 in and out: Windows' Python would otherwise write cp1252, which has no
# arrows or other symbols the changelog uses.
export PYTHONUTF8=1 PYTHONIOENCODING=utf-8
for arg in "$@"; do
    case "$arg" in
        --publish) publish=1 ;;
        --r2) ;;
        --also-github | --github) github=1 ;;
        --github-only) github=1; r2="" ;;
        --packaged) packaged=1 ;;
        --check) check=1 ;;
        *) echo "release.sh: unknown argument $arg" >&2; exit 2 ;;
    esac
done
version="$(tr -d '\r' < Cargo.toml | sed -n 's/^version = "\(.*\)"/\1/p' | head -1 | tr '+' '.')"
export NOOBIFY_DOWNLOAD_BASE="${NOOBIFY_DOWNLOAD_BASE:-https://downloads.noobify.xyz}"
export NOOBIFY_UPDATE_URL="${NOOBIFY_UPDATE_URL-${NOOBIFY_DOWNLOAD_BASE%/}/latest.json}"
export NOOBIFY_DOWNLOAD_PAGE="${NOOBIFY_DOWNLOAD_PAGE-https://noobify.xyz/}"
export NOOBIFY_RELEASE_REPO="${NOOBIFY_RELEASE_REPO:-Xylloz/noobify-releases}"
base="${NOOBIFY_DOWNLOAD_BASE%/}"
bucket="${NOOBIFY_R2_BUCKET:-noobify-releases}"
site="https://github.com/$NOOBIFY_RELEASE_REPO/releases"
# An experimental version (0.5.0-beta.1): a manifest of its own.
experimental=""
latest=latest.json
case "$version" in
    *-beta.*) experimental=1; latest=latest-experimental.json ;;
    *-*) echo "release.sh: $version: an experimental version is <numbers>-beta.<n>" >&2; exit 2 ;;
esac
case "$base" in
    https://*) ;;
    *) echo "release.sh: NOOBIFY_DOWNLOAD_BASE must start with https://, or noobify refuses the download" >&2; exit 2 ;;
esac

# A release is exactly what is committed, so it can be built again later.
if [ -z "$check" ] && [ -n "$(git status --porcelain)" ]; then
    echo "release.sh: there are uncommitted changes; commit or stash them first" >&2
    git status --short >&2
    exit 1
fi

# Copies of noobify take a manifest only when it is signed with the key whose public
# half is in assets/update-key.pub (src/update.rs). Known before anything is built.
if ! node scripts/sign-manifest.mjs ready 2>/dev/null; then
    echo "release.sh: assets/update-key.pub has no key: copies of this build could never be updated (see scripts/sign-manifest.mjs)" >&2
    [ -z "$publish" ] || exit 1
elif [ -n "$publish" ] && [ -z "${NOOBIFY_SIGNING_KEY:-}${NOOBIFY_SIGNING_KEY_FILE:-}" ]; then
    echo "release.sh: no key to sign the manifests with: set NOOBIFY_SIGNING_KEY_FILE (see scripts/sign-manifest.mjs)" >&2
    exit 1
fi

command -v wslpath >/dev/null 2>&1 && export WSLENV="NOOBIFY_UPDATE_URL:${WSLENV:-}"
[ -n "$NOOBIFY_UPDATE_URL" ] || echo "release.sh: NOOBIFY_UPDATE_URL is not set: this build will not look for updates" >&2

if [ -z "$packaged" ] && [ -z "$check" ]; then
    cargo.exe test --release -q -j 4
    ./package.sh
fi

setup="$(ls "dist/Noobify-$version-setup.exe" 2>/dev/null || true)"
zip="dist/Noobify-$version.zip"
[ -n "$check" ] && setup="dist/Noobify-$version-setup.exe"
[ -n "$setup" ] || { echo "release.sh: no setup program was built; Inno Setup 6 is needed (winget install JRSoftware.InnoSetup)" >&2; exit 1; }

# The release's notes on GitHub: how to get it first (people new to noobify land here
# from a link), then this version's section of CHANGELOG.md, word for word.
notes="dist/notes-$version.md"
[ -z "$check" ] || notes="$(mktemp)"
NOOBIFY_VERSION="$version" NOOBIFY_SETUP="$(basename "$setup")" NOOBIFY_ZIP="$(basename "$zip")" "$python" - > "$notes" <<'EOF'
import os, re, sys
env = os.environ
text = open("CHANGELOG.md", encoding="utf-8").read()
found = re.search(r"^## " + re.escape(env["NOOBIFY_VERSION"]) + r"\s*$(.*?)(?=^## |\Z)", text, re.M | re.S)
if not found:
    sys.exit("release.sh: CHANGELOG.md has no section for " + env["NOOBIFY_VERSION"])
repo = env.get("NOOBIFY_RELEASE_REPO", "Xylloz/noobify-releases")
base = f"https://github.com/{repo}/releases/download/v{env['NOOBIFY_VERSION']}"
setup, zip_ = env["NOOBIFY_SETUP"], env["NOOBIFY_ZIP"]
print(f"""### New here? Download noobify

**[Download the installer]({base}/{setup})** ({setup}). This is the one you want.

1. Open the file you downloaded.
2. If Windows says **"Windows protected your PC"**, click **More info**, then **Run anyway**. noobify isn't code signed yet, so Windows doesn't recognise who made it. That's all the warning means. It isn't a virus being found: every release is scanned, see the results at the bottom.
3. Open noobify from the Start menu. It keeps itself up to date from then on.

Already have noobify? It updates itself, nothing to do. Your settings, history and saved songs are kept.

<details><summary>Portable version (zip), only if you know you want it</summary>

[Download {zip_}]({base}/{zip_}), unzip it anywhere and run `noobify.exe`. It tells you when there's a new version, but you swap it in by hand. Most people should use the installer.
</details>

## What's new in {env['NOOBIFY_VERSION']}
<!-- summary -->""")
print(found.group(1).strip())
EOF
[ -s "$notes" ] || exit 1
# The one line an update offer shows: the summary under this version's heading.
: "${NOOBIFY_NOTES:=$(awk 'found { print; exit } /^<!-- summary -->$/ { found = 1 }' "$notes")}"
export NOOBIFY_NOTES
if [ -n "$check" ]; then
    rm -f "$notes"
    [ -n "$NOOBIFY_NOTES" ] || { echo "release.sh: $version's section of CHANGELOG.md has no summary line" >&2; exit 1; }
    # The bucket's manifests can be made for this version (with a checksum that is
    # nobody's, into a folder thrown away), and are made as they should be.
    made="$(mktemp -d)"
    NOOBIFY_VERSION="$version" NOOBIFY_SUM="$(printf '0%.0s' $(seq 64))" NOOBIFY_CHANGELOG=CHANGELOG.md "$python" scripts/release-manifests.py "$made" ${NOOBIFY_RELEASES_JSON:+"$NOOBIFY_RELEASES_JSON"} >/dev/null || { rm -rf "$made"; exit 1; }
    rm -rf "$made"
    out="$("$python" scripts/test-release-manifests.py)" || { echo "$out" | grep -v '^ok' >&2; exit 1; }
    exit 0
fi

sum="$(sha256sum "$setup" | cut -d' ' -f1)"

# For the bucket: dist/r2 holds the manifests at the paths they are served at.
if [ -n "$r2" ]; then
    rm -rf dist/r2 && mkdir -p dist/r2
    # The releases.json there now, which this version is added to: a 404 is a bucket
    # with no release yet. Anything else stops here, as carrying on would publish a
    # list without the older versions.
    there="${NOOBIFY_RELEASES_JSON:-}"
    if [ -z "$there" ] && [ -n "$publish" ]; then
        there=dist/releases-before.json
        code="$(curl -sS -o "$there" -w '%{http_code}' -H 'Cache-Control: no-cache' "$base/releases.json?at=$(date +%s)")" ||
            { echo "release.sh: $base/releases.json couldn't be fetched; nothing was uploaded" >&2; exit 1; }
        case "$code" in
            200) ;;
            404) there="" ;;
            *) echo "release.sh: $base/releases.json answered $code; nothing was uploaded (NOOBIFY_RELEASES_JSON names a file to use instead)" >&2; exit 1 ;;
        esac
    fi
    # (The sizes and the grouped changes are for the page of every version.)
    NOOBIFY_VERSION="$version" NOOBIFY_SUM="$sum" NOOBIFY_CHANGELOG=CHANGELOG.md NOOBIFY_SETUP_SIZE="$(wc -c < "$setup" | tr -d ' ')" NOOBIFY_ZIP_SIZE="$( [ -f "$zip" ] && wc -c < "$zip" | tr -d ' ')" "$python" scripts/release-manifests.py dist/r2 ${there:+"$there"} >/dev/null
    [ -n "$there" ] || [ -n "$publish" ] || echo "release.sh: dist/r2/releases.json lists this version alone; --publish adds it to the list there is"
fi

# For GitHub: the same setup program again, under the name updates download (the
# manifest names it): GitHub's count of the setup program is then of people
# downloading noobify, not of copies updating. Nothing else tells them apart; noobify
# sends nothing more.
if [ -n "$github" ]; then
    update="dist/Noobify-$version-update.exe"
    cp "$setup" "$update"
    if [ -n "$experimental" ]; then
        page="$site/tag/v$version"
    else
        page="$site/latest"
    fi
    NOOBIFY_VERSION="$version" NOOBIFY_URL="$site/download/v$version/$(basename "$update")" NOOBIFY_SUM="$sum" NOOBIFY_PAGE="$page" "$python" - > "dist/$latest" <<'EOF'
import json, os
env = os.environ
manifest = {
    "version": env["NOOBIFY_VERSION"],
    "url": env["NOOBIFY_URL"],
    "sha256": env["NOOBIFY_SUM"],
    "notes": env.get("NOOBIFY_NOTES", ""),
}
# Copies with Smart App Control on install only a signed setup (see update.rs).
if env.get("NOOBIFY_SIGNED") == "1":
    manifest["signed"] = True
manifest["page"] = env["NOOBIFY_PAGE"]
print(json.dumps(manifest, indent=2))
EOF
fi

# Signed, each of them, or nothing is uploaded: a copy of noobify takes no other.
manifests=()
[ -z "$r2" ] || manifests+=("dist/r2/v$version/manifest.json" "dist/r2/$latest")
[ -z "$github" ] || manifests+=("dist/$latest")
if [ -n "${NOOBIFY_SIGNING_KEY:-}${NOOBIFY_SIGNING_KEY_FILE:-}" ]; then
    node scripts/sign-manifest.mjs sign "${manifests[@]}"
else
    echo "release.sh: the manifests are not signed (no NOOBIFY_SIGNING_KEY_FILE): no copy of noobify would take them" >&2
fi
[ -z "$publish" ] || node scripts/sign-manifest.mjs verify "${manifests[@]}" >/dev/null
# And with these in place, so is every other one served: the other channel's newest, and
# each version there is to go back to.
if [ -n "$publish" ] && [ -n "$r2" ]; then
    node scripts/check-release-manifests.mjs --base "$base" dist/r2 || { echo "release.sh: nothing was uploaded (see scripts/check-release-manifests.mjs)" >&2; exit 1; }
fi

echo
echo "noobify $version is built."
if [ -n "$r2" ]; then
    echo "For the bucket $bucket, in this order (the last three after the rest):"
    echo "  $setup -> $base/v$version/$(basename "$setup")"
    echo "  $zip -> $base/v$version/$(basename "$zip")"
    echo "  dist/r2/v$version/manifest.json -> $base/v$version/manifest.json"
    echo "  dist/r2/releases.json -> $base/releases.json"
    echo "  dist/r2/$latest -> $base/$latest"
    echo
    cat "dist/r2/$latest"
fi
if [ -n "$github" ]; then
    echo "For GitHub ($NOOBIFY_RELEASE_REPO), dist/$latest last:"
    echo "  $setup"
    echo "  $update"
    echo "  $zip"
    echo "  dist/$latest"
    echo
    cat "dist/$latest"
    echo
    echo "Release notes ($notes):"
    cat "$notes"
fi

[ -n "$publish" ] || exit 0

if [ -n "$r2" ]; then
    for file in "$setup" "$zip" "dist/r2/v$version/manifest.json" dist/r2/releases.json "dist/r2/$latest"; do
        [ -s "$file" ] || { echo "release.sh: $file is missing; nothing was uploaded" >&2; exit 1; }
    done
    # put <key> <file> <type> <how long it may be kept>
    put() {
        ${WRANGLER:-wrangler} r2 object put "$bucket/$1" --remote --file "$2" --content-type "$3" --cache-control "$4"
    }
    # A version's files never change once out; the three that name the newest are
    # asked for again within a minute.
    kept="public, max-age=31536000, immutable"
    fresh="public, max-age=60, must-revalidate"
    put "v$version/$(basename "$setup")" "$setup" application/vnd.microsoft.portable-executable "$kept"
    put "v$version/$(basename "$zip")" "$zip" application/zip "$kept"
    put "v$version/manifest.json" "dist/r2/v$version/manifest.json" application/json "$kept"
    # Last, what copies of noobify and the download link read: everything they name is
    # there by now.
    put releases.json dist/r2/releases.json application/json "$fresh"
    put "$latest" "dist/r2/$latest" application/json "$fresh"
fi

if [ -n "$github" ]; then
    if [ -n "$experimental" ]; then
        gh release create "v$version" "$setup" "$update" "$zip" "dist/$latest" --repo "$NOOBIFY_RELEASE_REPO" --title "noobify $version (experimental)" --notes-file "$notes" --prerelease --latest=false
        # Where copies with experimental updates on look: one standing release, whose
        # manifest each experimental version replaces.
        gh release view experimental --repo "$NOOBIFY_RELEASE_REPO" >/dev/null 2>&1 ||
            gh release create experimental --repo "$NOOBIFY_RELEASE_REPO" --prerelease --latest=false --title "Experimental updates" \
                --notes "Where noobify copies with Settings > Experimental updates on look for the newest experimental version. The versions themselves are the releases marked experimental."
        gh release upload experimental "dist/$latest" --repo "$NOOBIFY_RELEASE_REPO" --clobber
    else
        gh release create "v$version" "$setup" "$update" "$zip" "dist/$latest" --repo "$NOOBIFY_RELEASE_REPO" --title "noobify $version" --notes-file "$notes"
    fi
fi
# The source is marked at what was published.
git tag "v$version" 2>/dev/null || echo "(the tag v$version already exists)"

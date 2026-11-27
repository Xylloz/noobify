#!/usr/bin/env bash
# Makes a release: the files to upload, and the manifest that tells installed copies
# of noobify a newer version is out (see src/update.rs).
#
# Everything goes to one GitHub repository's releases, and each of these follows from
# it unless set to something else:
#
#   NOOBIFY_RELEASE_REPO   <owner>/<repo>; Xylloz/noobify-releases unless set.
#   NOOBIFY_UPDATE_URL     where this build will look for the manifest from now on:
#                          https://github.com/<repo>/releases/latest/download/latest.json
#   NOOBIFY_DOWNLOAD_BASE  the address the uploaded files will be under:
#                          https://github.com/<repo>/releases/download/v<version>
#   NOOBIFY_DOWNLOAD_PAGE  a page for people to fetch a new version by hand, which is
#                          all a portable (zip) copy can offer: <repo>/releases/latest
#   NOOBIFY_NOTES          optional: the one line an update offer shows, in place of
#                          the summary line under this version in CHANGELOG.md.
#
#   ./release.sh             build, test, write dist/latest.json, list what to upload
#   ./release.sh --publish   then also create the release with gh
#   ./release.sh --check     only that this version's notes and manifest can be made
#                            (check.sh runs it before every push)
#   --packaged               use what package.sh already made in dist (the GitHub
#                            build tests, packages and signs in steps of its own)
#
# To release: raise `version` in Cargo.toml, write its section of CHANGELOG.md (the
# app's What's new and the GitHub release's notes both come from it), commit, then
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
# It is published as a pre-release (so the newest release, which stable copies look
# at, stays the stable one) and its manifest is latest-experimental.json, kept on the
# standing "experimental" release, where copies with experimental updates on look.
#
# Copies already out there learn of the release when latest.json is replaced where
# THEIR build looks, so upload it last, after the setup program it names.
set -euo pipefail
cd "$(dirname "$0")"

publish=""
packaged=""
check=""
# python3 here, python on a GitHub runner.
python="${PYTHON:-python3}"
# UTF-8 in and out: Windows' Python would otherwise write cp1252, which has no
# arrows or other symbols the changelog uses.
export PYTHONUTF8=1 PYTHONIOENCODING=utf-8
for arg in "$@"; do
    case "$arg" in
        --publish) publish=1 ;;
        --packaged) packaged=1 ;;
        --check) check=1 ;;
        *) echo "release.sh: unknown argument $arg" >&2; exit 2 ;;
    esac
done
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1 | tr '+' '.')"
export NOOBIFY_RELEASE_REPO="${NOOBIFY_RELEASE_REPO:-Xylloz/noobify-releases}"
site="https://github.com/$NOOBIFY_RELEASE_REPO/releases"
export NOOBIFY_UPDATE_URL="${NOOBIFY_UPDATE_URL-$site/latest/download/latest.json}"
export NOOBIFY_DOWNLOAD_BASE="${NOOBIFY_DOWNLOAD_BASE:-$site/download/v$version}"
# An experimental version (0.5.0-beta.1): a pre-release with a manifest of its own.
experimental=""
manifest=dist/latest.json
case "$version" in
    *-beta.*) experimental=1; manifest=dist/latest-experimental.json ;;
    *-*) echo "release.sh: $version: an experimental version is <numbers>-beta.<n>" >&2; exit 2 ;;
esac
if [ -n "$experimental" ]; then
    export NOOBIFY_DOWNLOAD_PAGE="${NOOBIFY_DOWNLOAD_PAGE-$site/tag/v$version}"
else
    export NOOBIFY_DOWNLOAD_PAGE="${NOOBIFY_DOWNLOAD_PAGE-$site/latest}"
fi
case "$NOOBIFY_DOWNLOAD_BASE" in
    https://*) ;;
    *) echo "release.sh: NOOBIFY_DOWNLOAD_BASE must start with https://, or noobify refuses the download" >&2; exit 2 ;;
esac

# A release is exactly what is committed, so it can be built again later.
if [ -z "$check" ] && [ -n "$(git status --porcelain)" ]; then
    echo "release.sh: there are uncommitted changes; commit or stash them first" >&2
    git status --short >&2
    exit 1
fi

command -v wslpath >/dev/null 2>&1 && export WSLENV="NOOBIFY_UPDATE_URL:${WSLENV:-}"
[ -n "$NOOBIFY_UPDATE_URL" ] || echo "release.sh: NOOBIFY_UPDATE_URL is not set: this build will not look for updates" >&2

if [ -z "$packaged" ] && [ -z "$check" ]; then
    cargo.exe test --release -q
    ./package.sh
fi

setup="$(ls "dist/Noobify-$version-setup.exe" 2>/dev/null || true)"
zip="dist/Noobify-$version.zip"
[ -n "$check" ] && setup="dist/Noobify-$version-setup.exe"
[ -n "$setup" ] || { echo "release.sh: no setup program was built; Inno Setup 6 is needed (winget install JRSoftware.InnoSetup)" >&2; exit 1; }

# The release's notes: how to get it first (people new to noobify land here from a
# link), then this version's section of CHANGELOG.md, word for word.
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
: "${NOOBIFY_NOTES:=$(sed -n '/^<!-- summary -->$/{n;p;q}' "$notes")}"
export NOOBIFY_NOTES
if [ -n "$check" ]; then
    rm -f "$notes"
    [ -n "$NOOBIFY_NOTES" ] || { echo "release.sh: $version's section of CHANGELOG.md has no summary line" >&2; exit 1; }
    exit 0
fi

# The same setup program again, under the name updates download (the manifest names
# it): GitHub's count of the setup program is then of people downloading noobify, not
# of copies updating. Nothing else tells them apart; noobify sends nothing more.
update="dist/Noobify-$version-update.exe"
cp "$setup" "$update"
sum="$(sha256sum "$setup" | cut -d' ' -f1)"
NOOBIFY_VERSION="$version" NOOBIFY_SETUP="$(basename "$update")" NOOBIFY_SUM="$sum" "$python" - > "$manifest" <<'EOF'
import json, os
env = os.environ
manifest = {
    "version": env["NOOBIFY_VERSION"],
    "url": env["NOOBIFY_DOWNLOAD_BASE"].rstrip("/") + "/" + env["NOOBIFY_SETUP"],
    "sha256": env["NOOBIFY_SUM"],
    "notes": env.get("NOOBIFY_NOTES", ""),
}
# Copies with Smart App Control on install only a signed setup (see update.rs).
if env.get("NOOBIFY_SIGNED") == "1":
    manifest["signed"] = True
if env.get("NOOBIFY_DOWNLOAD_PAGE"):
    manifest["page"] = env["NOOBIFY_DOWNLOAD_PAGE"]
print(json.dumps(manifest, indent=2))
EOF

echo
echo "noobify $version is built. Upload these four, $(basename "$manifest") last:"
echo "  $setup"
echo "  $update"
echo "  $zip"
echo "  $manifest"
echo "so that they are served as:"
echo "  ${NOOBIFY_DOWNLOAD_BASE%/}/$(basename "$setup")"
echo "  ${NOOBIFY_DOWNLOAD_BASE%/}/$(basename "$update")"
if [ -n "$experimental" ]; then
    echo "  $site/download/experimental/latest-experimental.json"
else
    echo "  ${NOOBIFY_UPDATE_URL:-<the NOOBIFY_UPDATE_URL of the copies to be updated>}"
fi
echo
cat "$manifest"
echo
echo "Release notes ($notes):"
cat "$notes"

if [ -n "$publish" ]; then
    if [ -n "$experimental" ]; then
        gh release create "v$version" "$setup" "$update" "$zip" "$manifest" --repo "$NOOBIFY_RELEASE_REPO" --title "noobify $version (experimental)" --notes-file "$notes" --prerelease --latest=false
        # Where copies with experimental updates on look: one standing release, whose
        # manifest each experimental version replaces.
        gh release view experimental --repo "$NOOBIFY_RELEASE_REPO" >/dev/null 2>&1 ||
            gh release create experimental --repo "$NOOBIFY_RELEASE_REPO" --prerelease --latest=false --title "Experimental updates" \
                --notes "Where noobify copies with Settings > Experimental updates on look for the newest experimental version. The versions themselves are the releases marked experimental."
        gh release upload experimental "$manifest" --repo "$NOOBIFY_RELEASE_REPO" --clobber
    else
        gh release create "v$version" "$setup" "$update" "$zip" "$manifest" --repo "$NOOBIFY_RELEASE_REPO" --title "noobify $version" --notes-file "$notes"
    fi
    # The source is marked at what was published.
    git tag "v$version" 2>/dev/null || echo "(the tag v$version already exists)"
fi

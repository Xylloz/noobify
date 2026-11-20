#!/usr/bin/env bash
# Makes a release: the files to upload, and the manifest that tells installed copies
# of noobify a newer version is out (see src/update.rs).
#
#   NOOBIFY_UPDATE_URL     where this build will look for the manifest from now on, e.g.
#                          https://github.com/<owner>/<repo>/releases/latest/download/latest.json
#                          Left unset, this build never looks for updates.
#   NOOBIFY_DOWNLOAD_BASE  the address the uploaded files will be under, e.g.
#                          https://github.com/<owner>/<repo>/releases/download/v0.2.0
#   NOOBIFY_DOWNLOAD_PAGE  optional: a page for people to fetch a new version by hand,
#                          which is all a portable (zip) copy can offer.
#   NOOBIFY_NOTES          optional: a line about what is new.
#
#   ./release.sh             build, test, write dist/latest.json, list what to upload
#   ./release.sh --publish   then also create the release with gh, in the repository
#                            named by NOOBIFY_RELEASE_REPO (<owner>/<repo>)
#
# Copies already out there learn of the release when latest.json is replaced where
# THEIR build looks, so upload it last, after the setup program it names.
set -euo pipefail
cd "$(dirname "$0")"

publish=""
for arg in "$@"; do
    case "$arg" in
        --publish) publish=1 ;;
        *) echo "release.sh: unknown argument $arg" >&2; exit 2 ;;
    esac
done
if [ -n "$publish" ] && [ -z "${NOOBIFY_RELEASE_REPO:-}" ]; then
    echo "release.sh: --publish needs NOOBIFY_RELEASE_REPO (<owner>/<repo>) to say where" >&2
    exit 2
fi
: "${NOOBIFY_DOWNLOAD_BASE:?set it to the address the uploaded files will be under}"
case "$NOOBIFY_DOWNLOAD_BASE" in
    https://*) ;;
    *) echo "release.sh: NOOBIFY_DOWNLOAD_BASE must start with https://, or noobify refuses the download" >&2; exit 2 ;;
esac

# A release is exactly what is committed, so it can be built again later.
if [ -n "$(git status --porcelain)" ]; then
    echo "release.sh: there are uncommitted changes; commit or stash them first" >&2
    git status --short >&2
    exit 1
fi

export NOOBIFY_UPDATE_URL="${NOOBIFY_UPDATE_URL:-}"
export WSLENV="NOOBIFY_UPDATE_URL:${WSLENV:-}"
[ -n "$NOOBIFY_UPDATE_URL" ] || echo "release.sh: NOOBIFY_UPDATE_URL is not set: this build will not look for updates" >&2

cargo.exe test --release -q
./package.sh

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
setup="$(ls dist/Noobify-*-"$version"-setup.exe 2>/dev/null | head -1 || true)"
zip="$(ls dist/Noobify-*-"$version".zip | head -1)"
[ -n "$setup" ] || { echo "release.sh: no setup program was built; Inno Setup 6 is needed (winget install JRSoftware.InnoSetup)" >&2; exit 1; }

sum="$(sha256sum "$setup" | cut -d' ' -f1)"
NOOBIFY_VERSION="$version" NOOBIFY_SETUP="$(basename "$setup")" NOOBIFY_SUM="$sum" python3 - > dist/latest.json <<'EOF'
import json, os
env = os.environ
manifest = {
    "version": env["NOOBIFY_VERSION"],
    "url": env["NOOBIFY_DOWNLOAD_BASE"].rstrip("/") + "/" + env["NOOBIFY_SETUP"],
    "sha256": env["NOOBIFY_SUM"],
    "notes": env.get("NOOBIFY_NOTES", ""),
}
if env.get("NOOBIFY_DOWNLOAD_PAGE"):
    manifest["page"] = env["NOOBIFY_DOWNLOAD_PAGE"]
print(json.dumps(manifest, indent=2))
EOF

echo
echo "noobify $version is built. Upload these three, latest.json last:"
echo "  $setup"
echo "  $zip"
echo "  dist/latest.json"
echo "so that they are served as:"
echo "  ${NOOBIFY_DOWNLOAD_BASE%/}/$(basename "$setup")"
echo "  ${NOOBIFY_UPDATE_URL:-<the NOOBIFY_UPDATE_URL of the copies to be updated>}"
echo
cat dist/latest.json

if [ -n "$publish" ]; then
    gh release create "v$version" "$setup" "$zip" dist/latest.json --repo "$NOOBIFY_RELEASE_REPO" --title "noobify $version" --notes "${NOOBIFY_NOTES:-noobify $version}"
fi

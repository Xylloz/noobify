#!/usr/bin/env bash
# Builds what is handed to other people, from one packaged folder:
#   dist/Noobify-<version>.zip        portable: unzip anywhere, run noobify.exe
#   dist/Noobify-<version>-setup.exe  installer; built when Inno Setup 6 is on this
#                                     computer (winget install JRSoftware.InnoSetup)
# Either way nothing else has to be installed to run noobify.
#
# The tools are copied from this computer's winget installs (yt-dlp, Deno, ffmpeg),
# so they are the versions noobify was last run and tested with here; or, when
# NOOBIFY_TOOLS names a folder (the release build on GitHub), from there: yt-dlp.exe,
# deno.exe, ffmpeg.exe and ffmpeg-LICENSE.txt.
#
# It runs in WSL here, or in Git Bash on a GitHub runner (.github/workflows/release.yml).
# NOOBIFY_SKIP_BUILD=1 packages the noobify.exe already in target/dist (built, and
# signed, by an earlier step) instead of building it.
#
# There is one edition: it plays from YouTube and SoundCloud, and Spotify can be signed
# in to for one's library, with nothing to set up.
#
# NOOBIFY_UPDATE_URL is built in as where this noobify looks for updates (see
# src/update.rs): the releases repository's, unless set to something else. Set it to
# nothing for a build that never looks.
set -euo pipefail
cd "$(dirname "$0")"
# Where releases are put (see release.sh).
export NOOBIFY_RELEASE_REPO="${NOOBIFY_RELEASE_REPO:-Xylloz/noobify-releases}"
export NOOBIFY_UPDATE_URL="${NOOBIFY_UPDATE_URL-https://github.com/$NOOBIFY_RELEASE_REPO/releases/latest/download/latest.json}"
# Windows paths, and the folders programs are found in, from WSL or from Git Bash.
if command -v wslpath >/dev/null 2>&1; then
    winpath() { wslpath -w "$1"; }
    # Windows programs started from WSL only see the variables named in WSLENV.
    export WSLENV="NOOBIFY_UPDATE_URL:${WSLENV:-}"
    localappdata="$(wslpath "$(cmd.exe /c 'echo %LOCALAPPDATA%' 2>/dev/null | tr -d '\r')")"
    programs86="/mnt/c/Program Files (x86)"
else
    winpath() { cygpath -w "$1"; }
    localappdata="$(cygpath -u "$LOCALAPPDATA")"
    programs86="/c/Program Files (x86)"
fi

packages="$localappdata/Microsoft/WinGet/Packages"
out="dist/package/Noobify"

[ "${NOOBIFY_SKIP_BUILD:-}" = 1 ] || cargo.exe build --profile dist
rm -rf dist/package && mkdir -p "$out/tools"
cp target/dist/noobify.exe "$out/"

# One of each tool, wherever winget unpacked it.
# (ffmpeg is GPL software: its licence travels with it.)
if [ -n "${NOOBIFY_TOOLS:-}" ]; then
    for file in yt-dlp.exe deno.exe ffmpeg.exe ffmpeg-LICENSE.txt; do
        [ -f "$NOOBIFY_TOOLS/$file" ] || { echo "missing $NOOBIFY_TOOLS/$file" >&2; exit 1; }
        cp "$NOOBIFY_TOOLS/$file" "$out/tools/"
    done
else
    for want in "yt-dlp.yt-dlp*:yt-dlp.exe" "DenoLand.Deno*:deno.exe" "Gyan.FFmpeg*:ffmpeg.exe"; do
        found="$(find "$packages"/${want%%:*} -name "${want##*:}" 2>/dev/null | head -1)"
        [ -n "$found" ] || { echo "missing ${want##*:}: install it with winget first" >&2; exit 1; }
        cp "$found" "$out/tools/"
    done
    find "$packages"/Gyan.FFmpeg* -maxdepth 2 -name LICENSE | head -1 | xargs -I{} cp {} "$out/tools/ffmpeg-LICENSE.txt"
fi

# So is the font built into noobify.exe (SIL Open Font License).
cp assets/JetBrainsMono-OFL.txt "$out/font-LICENSE.txt"

cat > "$out/README.txt" <<'EOF'
noobify
=======

1. Unzip this folder anywhere you like (Desktop, Documents; not Program Files).
2. Run noobify.exe.
   Windows may say "Windows protected your PC" the first time, because the
   program is not signed. Click "More info", then "Run anyway".

Signing in
----------
Nothing is needed: click "Continue without Spotify" and noobify is a music player
for YouTube and SoundCloud, with search, saving, crates, lyrics, music videos and
downloads. "Sign in with Spotify" also brings in your Spotify library, playlists and
search; the music still plays from YouTube and SoundCloud. Spotify can be connected
later too, from the account menu (top right).

If something goes wrong
-----------------------
Tell whoever gave you noobify, and send them:
- the version shown at the bottom of Settings (this is noobify __VERSION__),
- the files crash.log and last-failure.txt from %APPDATA%\noobify, if they exist
  (paste %APPDATA%\noobify into the address bar of a folder window).

Good to know
------------
- Everything noobify needs is in the "tools" folder (yt-dlp, ffmpeg, Deno). Keep it
  next to noobify.exe. yt-dlp keeps itself up to date.
- Your settings, history and saved songs are in %APPDATA%\noobify, not in this
  folder. A newer noobify can simply replace this folder.
- To remove noobify: delete this folder, and %APPDATA%\noobify if you want the
  settings gone too.

What noobify is built with, and under which licences, is in LICENSES.txt.
EOF
# The installer leaves README.txt out, so the licences have a file of their own.
cat > "$out/LICENSES.txt" <<'EOF'
noobify comes with these programs and fonts by others:

ffmpeg (https://ffmpeg.org) is licensed under the GPL; see tools\ffmpeg-LICENSE.txt.
This build is from https://www.gyan.dev/ffmpeg/builds/, where its source is linked.
yt-dlp (https://github.com/yt-dlp/yt-dlp) is in the public domain (Unlicense).
Deno (https://deno.com) is MIT licensed.
noobify.exe contains JetBrainsMono Nerd Font (https://www.nerdfonts.com), licensed
under the SIL Open Font License; see font-LICENSE.txt.
The listening party's reaction emoji are from Twemoji (https://github.com/jdecked/twemoji),
Copyright 2019 Twitter, Inc and other contributors, licensed under CC-BY 4.0
(https://creativecommons.org/licenses/by/4.0/).
The Skyline theme's picture is artwork by catzz.work (https://catzz.work). It belongs
to the artist and is not covered by noobify's MIT license.
EOF
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1 | tr '+' '.')"
sed -i "s|__VERSION__|$version|" "$out/README.txt"
sed -i 's/$/\r/' "$out/README.txt" "$out/LICENSES.txt"

zip="dist/Noobify-$version.zip"
rm -f "$zip"
powershell.exe -NoProfile -Command "Compress-Archive -Path '$(winpath dist/package/Noobify)' -DestinationPath '$(winpath "$zip")'"
du -sh "$out"/* "$out"/tools/* "$zip"

# The installer, when Inno Setup is on this computer.
iscc="$(find "$localappdata/Programs/Inno Setup 6" "$programs86/Inno Setup 6" -maxdepth 1 -name ISCC.exe 2>/dev/null | head -1 || true)"
if [ -z "$iscc" ]; then
    echo "no installer built: Inno Setup 6 is not installed (winget install JRSoftware.InnoSetup)" >&2
    exit 0
fi
setup="$(basename "$zip" .zip)-setup"
# The icon build.rs made, wherever this Cargo keeps build output (its layout changes
# between versions), the newest if there are several.
icon="$(find target/dist -name noobify.ico -printf '%T@ %p\n' 2>/dev/null | sort -rn | head -1 | cut -d' ' -f2-)"
[ -f "$icon" ] || { echo "noobify.ico not found under target/dist: build noobify first" >&2; exit 1; }
rm -f "dist/$setup.exe"
# Git Bash (the release runner's shell) would rewrite /Q and /D… as if they were
# paths; this keeps them as Inno Setup's switches. Elsewhere it changes nothing.
MSYS2_ARG_CONV_EXCL='*' MSYS_NO_PATHCONV=1 "$iscc" /Q "/DAppVersion=$version" "/DAppNumber=${version%%-*}" "/DSourceDir=$(winpath "$out")" "/DIconFile=$(winpath "$icon")" "/DOutputName=$setup" installer.iss
du -sh "dist/$setup.exe"

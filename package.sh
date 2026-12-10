#!/usr/bin/env bash
# Builds what is handed to other people, from one packaged folder:
#   dist/Noobify-<version>.zip        portable: unzip anywhere, run noobify.exe
#   dist/Noobify-<version>-setup.exe  installer; built when Inno Setup 6 is on this
#                                     computer (winget install JRSoftware.InnoSetup)
# Either way nothing else has to be installed to run noobify.
#
# The tools it comes with (yt-dlp.exe, deno.exe, ffmpeg.exe and ffmpeg-LICENSE.txt) are
# kept in one folder on this computer between builds, %LOCALAPPDATA%\noobify-release-tools,
# with their checksums: a build copies them from there and fetches nothing. The folder
# is filled once, from this computer's winget installs (yt-dlp, Deno, ffmpeg: the
# versions noobify was last run and tested with here) or, without those, by downloading
# what the release build on GitHub downloads; and again when a kept file no longer
# matches its checksum, or when asked:
#   ./package.sh --refresh-tools   fill the folder afresh, then build
#   ./package.sh --check           only say which Inno Setup and which tools a build
#                                  would use; builds, fetches and writes nothing
# When NOOBIFY_TOOLS names a folder (the release build on GitHub), the tools are taken
# from there as they are and nothing is kept.
#
# It runs in WSL or in Git Bash here, or in Git Bash on a GitHub runner
# (.github/workflows/release.yml). Inno Setup is found wherever it is installed: $ISCC
# if set, then PATH, Program Files (x86), Program Files, and an install for this user
# only (%LOCALAPPDATA%\Programs\Inno Setup 6).
# NOOBIFY_SKIP_BUILD=1 packages the noobify.exe already in target/dist (built, and
# signed, by an earlier step) instead of building it.
#
# There is one edition: it plays from YouTube and SoundCloud, and Spotify can be signed
# in to for one's library, with nothing to set up.
#
# NOOBIFY_UPDATE_URL is built in as where this noobify looks for updates (see
# src/update.rs): latest.json where releases are put (NOOBIFY_DOWNLOAD_BASE, see
# release.sh), unless set to something else. Set it to nothing for a build that never
# looks.
set -euo pipefail
cd "$(dirname "$0")"
refresh=""
check=""
for arg in "$@"; do
    case "$arg" in
        --refresh-tools) refresh=1 ;;
        --check) check=1 ;;
        *) echo "package.sh: unknown argument $arg" >&2; exit 2 ;;
    esac
done
# Where releases are put (see release.sh).
export NOOBIFY_DOWNLOAD_BASE="${NOOBIFY_DOWNLOAD_BASE:-https://downloads.noobify.xyz}"
export NOOBIFY_UPDATE_URL="${NOOBIFY_UPDATE_URL-${NOOBIFY_DOWNLOAD_BASE%/}/latest.json}"
# Windows paths, and the folders programs are found in, from WSL or from Git Bash.
if command -v wslpath >/dev/null 2>&1; then
    winpath() { wslpath -w "$1"; }
    # Windows programs started from WSL only see the variables named in WSLENV.
    export WSLENV="NOOBIFY_UPDATE_URL:${WSLENV:-}"
    localappdata="$(wslpath "$(cmd.exe /c 'echo %LOCALAPPDATA%' 2>/dev/null | tr -d '\r')")"
    programs86="/mnt/c/Program Files (x86)"
    programs="/mnt/c/Program Files"
else
    winpath() { cygpath -w "$1"; }
    localappdata="$(cygpath -u "$LOCALAPPDATA")"
    programs86="/c/Program Files (x86)"
    programs="/c/Program Files"
fi

packages="$localappdata/Microsoft/WinGet/Packages"
out="dist/package/Noobify"
# (ffmpeg is GPL software: its licence travels with it.)
tool_files="yt-dlp.exe deno.exe ffmpeg.exe ffmpeg-LICENSE.txt"
# The folder the tools are kept in between builds. Not noobify's own folders, which
# belong to the copy in use on this computer; not dist, which is cleared.
kept_tools="$localappdata/noobify-release-tools"

# Inno Setup's compiler, or nothing.
find_iscc() {
    local found
    if [ -n "${ISCC:-}" ]; then
        [ -f "$ISCC" ] || { echo "package.sh: ISCC is set to $ISCC, which is not a file" >&2; exit 1; }
        echo "$ISCC"
        return
    fi
    for found in ISCC.exe iscc; do
        if command -v "$found" >/dev/null 2>&1; then
            command -v "$found"
            return
        fi
    done
    for found in "$programs86/Inno Setup 6/ISCC.exe" "$programs/Inno Setup 6/ISCC.exe" "$localappdata/Programs/Inno Setup 6/ISCC.exe"; do
        if [ -f "$found" ]; then
            echo "$found"
            return
        fi
    done
}

# The first file `find` finds, or nothing. Never a failure of its own, which would end
# the script (set -e, pipefail) before it can do without the file: find fails when a
# folder isn't there, and is cut short by head once there is more than it wants.
first() {
    find "$@" 2>/dev/null | head -1 || true
}

# Whether the kept tools are all there and are the files that were put there.
tools_kept() {
    local file
    for file in $tool_files SHA256SUMS; do
        [ -f "$kept_tools/$file" ] || return 1
    done
    (cd "$kept_tools" && sha256sum --check --quiet SHA256SUMS >/dev/null 2>&1)
}

# Fills the folder afresh, beside it first so that a fetch cut short leaves what was
# there: from winget's installs when all three are here, otherwise downloaded (the
# newest of each, as .github/workflows/release.yml does).
fill_tools() {
    local new="$kept_tools.new" want found fetch
    rm -rf "$new" && mkdir -p "$new"
    for want in "yt-dlp.yt-dlp*:yt-dlp.exe" "DenoLand.Deno*:deno.exe" "Gyan.FFmpeg*:ffmpeg.exe"; do
        found="$(first "$packages"/${want%%:*} -name "${want##*:}")"
        [ -n "$found" ] || break
        cp "$found" "$new/"
    done
    found="$(first "$packages"/Gyan.FFmpeg* -maxdepth 2 -name LICENSE)"
    if [ -n "$found" ] && [ -f "$new/ffmpeg.exe" ] && [ -f "$new/deno.exe" ] && [ -f "$new/yt-dlp.exe" ]; then
        cp "$found" "$new/ffmpeg-LICENSE.txt"
        echo "package.sh: tools copied from winget's installs to $kept_tools"
    else
        echo "package.sh: yt-dlp, Deno and ffmpeg aren't all installed with winget here: downloading them" >&2
        command -v unzip >/dev/null 2>&1 || { echo "package.sh: unzip is needed to unpack them (or install the three with winget)" >&2; exit 1; }
        # (Not some of winget's beside what is downloaded.)
        rm -rf "$new" && mkdir -p "$new"
        fetch="$new/fetch"
        mkdir -p "$fetch"
        curl -fsSL -o "$new/yt-dlp.exe" https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe
        curl -fsSL -o "$fetch/deno.zip" https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip
        unzip -q -o "$fetch/deno.zip" -d "$new"
        [ -f "$new/deno.exe" ] || { echo "package.sh: no deno.exe in what was downloaded" >&2; exit 1; }
        curl -fsSL -o "$fetch/ffmpeg.zip" https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip
        unzip -q -o "$fetch/ffmpeg.zip" -d "$fetch/ffmpeg"
        found="$(first "$fetch/ffmpeg" -name ffmpeg.exe)"
        [ -n "$found" ] || { echo "package.sh: no ffmpeg.exe in what was downloaded" >&2; exit 1; }
        cp "$found" "$new/"
        found="$(first "$fetch/ffmpeg" -maxdepth 2 -name LICENSE)"
        [ -n "$found" ] || { echo "package.sh: no LICENSE for ffmpeg in what was downloaded" >&2; exit 1; }
        cp "$found" "$new/ffmpeg-LICENSE.txt"
        rm -rf "$fetch"
        echo "package.sh: tools downloaded to $kept_tools"
    fi
    (cd "$new" && sha256sum $tool_files > SHA256SUMS)
    rm -rf "$kept_tools" && mv "$new" "$kept_tools"
}

if [ -n "$check" ]; then
    iscc="$(find_iscc)"
    echo "Inno Setup: ${iscc:-not found (winget install JRSoftware.InnoSetup); only the zip would be built}"
    if [ -n "${NOOBIFY_TOOLS:-}" ]; then
        echo "tools: from NOOBIFY_TOOLS ($NOOBIFY_TOOLS)"
    elif [ -n "$refresh" ]; then
        echo "tools: $kept_tools, filled afresh"
    elif tools_kept; then
        echo "tools: $kept_tools, as kept"
    else
        echo "tools: $kept_tools, to be filled (nothing kept there yet, or not what was put there)"
    fi
    echo "updates: ${NOOBIFY_UPDATE_URL:-none (this build would never look)}"
    exit 0
fi

# (-j 4: this computer stays usable while it builds.)
[ "${NOOBIFY_SKIP_BUILD:-}" = 1 ] || cargo.exe build --profile dist -j 4
rm -rf dist/package && mkdir -p "$out/tools"
cp target/dist/noobify.exe "$out/"

if [ -n "${NOOBIFY_TOOLS:-}" ]; then
    tools="$NOOBIFY_TOOLS"
else
    if [ -n "$refresh" ] || ! tools_kept; then
        fill_tools
    fi
    tools="$kept_tools"
fi
for file in $tool_files; do
    [ -f "$tools/$file" ] || { echo "missing $tools/$file" >&2; exit 1; }
    cp "$tools/$file" "$out/tools/"
done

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
to the artist and is not covered by noobify's license.
EOF
version="$(tr -d '\r' < Cargo.toml | sed -n 's/^version = "\(.*\)"/\1/p' | head -1 | tr '+' '.')"
sed -i "s|__VERSION__|$version|" "$out/README.txt"
sed -i 's/$/\r/' "$out/README.txt" "$out/LICENSES.txt"

zip="dist/Noobify-$version.zip"
rm -f "$zip"
powershell.exe -NoProfile -WindowStyle Hidden -Command "Compress-Archive -Path '$(winpath dist/package/Noobify)' -DestinationPath '$(winpath "$zip")'"
du -sh "$out"/* "$out"/tools/* "$zip"

# The installer, when Inno Setup is on this computer.
iscc="$(find_iscc)"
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

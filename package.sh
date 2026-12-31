#!/usr/bin/env bash
# Builds what is handed to other people, from one packaged folder:
#   dist/Noobify-<version>.zip        portable: unzip anywhere, run noobify.exe
#   dist/Noobify-<version>-setup.exe  installer; built when Inno Setup 6 is on this
#                                     computer (winget install JRSoftware.InnoSetup)
# Either way nothing else has to be installed to run noobify.
#
# The tools it comes with (yt-dlp.exe, deno.exe, ffmpeg.exe and ffmpeg-LICENSE.txt) are
# the builds named in tools.lock.json, each checked against the SHA-256 written there
# (scripts/tools-lock.sh). They are kept in one folder on this computer between builds,
# %LOCALAPPDATA%\noobify-release-tools: a build copies them from there and fetches
# nothing. The folder is filled when there is none, when the lock names another build of
# any, when a kept file is no longer what was put there, or when asked:
#   ./package.sh --refresh-tools   fill the folder afresh, then build
#   ./package.sh --check           only say which Inno Setup and which tools a build
#                                  would use; builds, fetches and writes nothing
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
    windows_tar="/mnt/c/Windows/System32/tar.exe"
else
    winpath() { cygpath -w "$1"; }
    localappdata="$(cygpath -u "$LOCALAPPDATA")"
    programs86="/c/Program Files (x86)"
    programs="/c/Program Files"
    windows_tar="/c/Windows/System32/tar.exe"
fi

out="dist/package/Noobify"
# (ffmpeg is GPL software: its licence travels with it.)
tool_files="yt-dlp.exe deno.exe ffmpeg.exe ffmpeg-LICENSE.txt"
# The folder the tools are kept in between builds. Not noobify's own folders, which
# belong to the copy in use on this computer; not dist, which is cleared.
kept_tools="$localappdata/noobify-release-tools"

source scripts/tools-lock.sh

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

# Whether the kept tools are all there, are the files that were put there, and are the
# builds the lock names now.
tools_kept() {
    local file
    for file in $tool_files SHA256SUMS PINNED; do
        [ -f "$kept_tools/$file" ] || return 1
    done
    [ "$(cat "$kept_tools/PINNED")" = "$(lock_noted windows-x86_64)" ] || return 1
    (cd "$kept_tools" && sha256sum --check --quiet SHA256SUMS >/dev/null 2>&1)
}

# unpack <zip> <folder>: with unzip, or without one (Git for Windows no longer comes with
# it) with the tar.exe that is part of Windows, which reads zips too.
unpack() {
    if command -v unzip >/dev/null 2>&1; then
        unzip -q -o "$1" -d "$2"
    else
        mkdir -p "$2"
        "$windows_tar" -xf "$(winpath "$1")" -C "$(winpath "$2")"
    fi
}

# Fills the folder afresh, beside it first so that a fetch cut short, or one that isn't
# the build the lock names, leaves what was there.
fill_tools() {
    local new="$kept_tools.new" found fetch
    command -v unzip >/dev/null 2>&1 || command -v "$windows_tar" >/dev/null 2>&1 || { echo "package.sh: unzip, or Windows' own tar.exe, is needed to unpack the tools" >&2; exit 1; }
    fetch="$new/fetch"
    rm -rf "$new" && mkdir -p "$fetch"
    lock_fetch "$new/yt-dlp.exe" windows-x86_64/yt-dlp.exe
    lock_fetch "$fetch/deno.zip" windows-x86_64/deno.zip
    unpack "$fetch/deno.zip" "$new"
    [ -f "$new/deno.exe" ] || { echo "package.sh: no deno.exe in what was downloaded" >&2; exit 1; }
    lock_fetch "$fetch/ffmpeg.zip" windows-x86_64/ffmpeg.zip
    unpack "$fetch/ffmpeg.zip" "$fetch/ffmpeg"
    found="$(first "$fetch/ffmpeg" -name ffmpeg.exe)"
    [ -n "$found" ] || { echo "package.sh: no ffmpeg.exe in what was downloaded" >&2; exit 1; }
    cp "$found" "$new/"
    found="$(first "$fetch/ffmpeg" -maxdepth 2 -name LICENSE)"
    [ -n "$found" ] || { echo "package.sh: no LICENSE for ffmpeg in what was downloaded" >&2; exit 1; }
    cp "$found" "$new/ffmpeg-LICENSE.txt"
    rm -rf "$fetch"
    (cd "$new" && sha256sum $tool_files > SHA256SUMS)
    lock_noted windows-x86_64 > "$new/PINNED"
    rm -rf "$kept_tools" && mv "$new" "$kept_tools"
    echo "package.sh: tools downloaded to $kept_tools"
}

if [ -n "$check" ]; then
    iscc="$(find_iscc)"
    echo "Inno Setup: ${iscc:-not found (winget install JRSoftware.InnoSetup); only the zip would be built}"
    if [ -n "$refresh" ]; then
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

if [ -n "$refresh" ] || ! tools_kept; then
    fill_tools
fi
for file in $tool_files; do
    cp "$kept_tools/$file" "$out/tools/"
done

# So are the fonts built into noobify.exe (SIL Open Font License).
{ cat assets/JetBrainsMono-OFL.txt; printf '\n\n----------------------------------------------------------------\n\n'; cat assets/fonts/OFL.txt; } > "$out/font-LICENSE.txt"
# And Opus, which makes the sound sent to a linked phone (BSD 3-Clause).
cp assets/unsafe-libopus-BSD3.txt "$out/opus-LICENSE.txt"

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
under the SIL Open Font License, and the fonts Inter, Nunito, Outfit, Rubik and
Sora under the same license; see font-LICENSE.txt.
noobify.exe contains the Opus audio codec, as unsafe-libopus
(https://github.com/DCNick3/unsafe-libopus), Copyright 2001-2011 Xiph.Org, Skype
Limited, Octasic, Jean-Marc Valin and others, under the BSD 3-Clause License; see
opus-LICENSE.txt.
The listening party's emoji are from Twemoji (https://github.com/jdecked/twemoji),
Copyright 2019 Twitter, Inc and other contributors, licensed under CC-BY 4.0
(https://creativecommons.org/licenses/by/4.0/).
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

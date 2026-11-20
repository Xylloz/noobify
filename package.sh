#!/usr/bin/env bash
# Builds what is handed to other people, from one packaged folder:
#   dist/Noobify-<edition>-<version>.zip        portable: unzip anywhere, run noobify.exe
#   dist/Noobify-<edition>-<version>-setup.exe  installer; built when Inno Setup 6 is on
#                                               this computer (winget install JRSoftware.InnoSetup)
# Either way nothing else has to be installed to run noobify.
#
# The tools are copied from this computer's winget installs (yt-dlp, Deno, ffmpeg),
# so they are the versions noobify was last run and tested with here.
#
#   ./package.sh             the YouTube edition: no Spotify anywhere, no Client ID inside
#   ./package.sh --spotify   with Spotify sign-in and this computer's Client ID, for people
#                            whose Spotify email was added to the developer app
#
# NOOBIFY_UPDATE_URL, when set, is built in as where this noobify looks for updates
# (see src/update.rs); without it the build never looks. release.sh sets it.
set -euo pipefail
cd "$(dirname "$0")"
# Windows programs started from here only see the variables named in WSLENV.
export WSLENV="NOOBIFY_UPDATE_URL:${WSLENV:-}"

appdata="$(wslpath "$(cmd.exe /c 'echo %APPDATA%' 2>/dev/null | tr -d '\r')")"
packages="$(wslpath "$(cmd.exe /c 'echo %LOCALAPPDATA%' 2>/dev/null | tr -d '\r')")/Microsoft/WinGet/Packages"
out="dist/package/Noobify"

cargo.exe build --release
rm -rf dist/package && mkdir -p "$out/tools"
cp target/release/noobify.exe "$out/"

# One of each tool, wherever winget unpacked it.
for want in "yt-dlp.yt-dlp*:yt-dlp.exe" "DenoLand.Deno*:deno.exe" "Gyan.FFmpeg*:ffmpeg.exe"; do
    found="$(find "$packages"/${want%%:*} -name "${want##*:}" 2>/dev/null | head -1)"
    [ -n "$found" ] || { echo "missing ${want##*:}: install it with winget first" >&2; exit 1; }
    cp "$found" "$out/tools/"
done
# ffmpeg is GPL software: its licence travels with it.
find "$packages"/Gyan.FFmpeg* -maxdepth 2 -name LICENSE | head -1 | xargs -I{} cp {} "$out/tools/ffmpeg-LICENSE.txt"

# So is the font built into noobify.exe (SIL Open Font License).
cp assets/JetBrainsMono-OFL.txt "$out/font-LICENSE.txt"

if [ "${1:-}" != "--spotify" ]; then
    # The marker that makes noobify start as a YouTube player and hide Spotify.
    : > "$out/youtube-only"
else
    python3 -c "import json,sys; print(json.load(open(sys.argv[1])).get('client_id',''))" "$appdata/noobify/config.json" > "$out/client-id.txt"
    [ -s "$out/client-id.txt" ] && [ "$(wc -c < "$out/client-id.txt")" -gt 30 ] || rm -f "$out/client-id.txt"
fi

cat > "$out/README.txt" <<'EOF'
noobify
=======

1. Unzip this folder anywhere you like (Desktop, Documents; not Program Files).
2. Run noobify.exe.
   Windows may say "Windows protected your PC" the first time, because the
   program is not signed. Click "More info", then "Run anyway".

__SIGNIN__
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
- The file named "youtube-only" is what makes this a YouTube-only copy. Leave it be.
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
EOF
if [ -e "$out/youtube-only" ]; then
    signin='noobify is a YouTube music player: search, play, save, crates, lyrics, music\nvideos and downloads. There is nothing to sign in to.\n'
else
    signin='Signing in\n----------\nWith Spotify:    needs Spotify Premium, and the person who gave you noobify has to\n                 add your Spotify email to their app first. Then "Sign in with Spotify".\nWithout Spotify: click "Continue without Spotify" for a YouTube-only player. Spotify\n                 can be connected later from the account menu (top right).\n'
    sed -i '/youtube-only/d' "$out/README.txt"
fi
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
sed -i "s|__SIGNIN__|$signin|; s|__VERSION__|$version|" "$out/README.txt"
sed -i 's/$/\r/' "$out/README.txt" "$out/LICENSES.txt"

zip="dist/Noobify-$([ -e "$out/youtube-only" ] && echo youtube || echo spotify)-$version.zip"
rm -f "$zip"
powershell.exe -NoProfile -Command "Compress-Archive -Path '$(wslpath -w dist/package/Noobify)' -DestinationPath '$(wslpath -w "$zip")'"
du -sh "$out"/* "$out"/tools/* "$zip"

# The installer, when Inno Setup is on this computer.
iscc="$(find "$(dirname "$(dirname "$packages")")/../Programs/Inno Setup 6" "/mnt/c/Program Files (x86)/Inno Setup 6" -maxdepth 1 -name ISCC.exe 2>/dev/null | head -1 || true)"
if [ -z "$iscc" ]; then
    echo "no installer built: Inno Setup 6 is not installed (winget install JRSoftware.InnoSetup)" >&2
    exit 0
fi
setup="$(basename "$zip" .zip)-setup"
icon="$(ls -t target/release/build/noobify-*/out/noobify.ico | head -1)"
rm -f "dist/$setup.exe"
"$iscc" /Q "/DAppVersion=$version" "/DSourceDir=$(wslpath -w "$out")" "/DIconFile=$(wslpath -w "$icon")" "/DOutputName=$setup" installer.iss
du -sh "dist/$setup.exe"

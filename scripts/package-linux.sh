#!/usr/bin/env bash
# Builds noobify for Linux on x86_64, on Linux:
#   dist/linux/noobify-<version>-linux-x86_64/          the folder it runs from
#   dist/noobify-<version>-linux-x86_64.tar.gz          that folder, to unpack anywhere
#
#   bash scripts/package-linux.sh
#
# In the folder: noobify, its icon (noobify.png), noobify.desktop (for a desktop's
# menu, and for noobify:// links), the tools it comes with (tools/: yt-dlp, Deno and
# ffmpeg), LICENSE and README.txt. noobify runs from wherever it is unpacked, and adds
# itself to this person's menu the first time it runs; nothing has to be installed.
#
# What it goes by:
#   NOOBIFY_SKIP_BUILD=1   package what is already built
#   NOOBIFY_PROFILE=...    the Cargo profile (default: dist, as package.sh ships)
#   NOOBIFY_TOOLS=...      where the tools come from (see scripts/unix-tools.sh): a
#                          folder, or "none" to leave them out
#   NOOBIFY_JOBS=<n>       how many things Cargo builds at once (default: 4)
#   CARGO_TARGET_DIR       where Cargo builds, when not ./target
#
# It runs where it was built and on anything newer: built on Ubuntu 24.04, it needs
# glibc 2.39 or later. Windows' packaging (package.sh, release.sh, installer.iss) and
# macOS' (scripts/package-macos.sh) are not touched by this.
set -euo pipefail
cd "$(dirname "$0")/.."

die() { echo "package-linux: $*" >&2; exit 1; }

[ "$(uname -s)" = Linux ] || die "this runs on Linux"
[ "$(uname -m)" = x86_64 ] || die "this builds for x86_64, and this computer is $(uname -m)"
for tool in cargo rustc tar od; do
    command -v "$tool" > /dev/null || die "$tool is not on PATH"
done
source scripts/unix-tools.sh

target=x86_64-unknown-linux-gnu
profile="${NOOBIFY_PROFILE:-dist}"
target_dir="${CARGO_TARGET_DIR:-target}"
# (Cargo's own folder for the dev profile is "debug".)
built="$target_dir/$target/$([ "$profile" = dev ] && echo debug || echo "$profile")/noobify"

version="$(tr -d '\r' < Cargo.toml | sed -n 's/^version = "\(.*\)"/\1/p' | head -1 | tr '+' '.')"
[ -n "$version" ] || die "Cargo.toml's version couldn't be read"

if [ "${NOOBIFY_SKIP_BUILD:-}" != 1 ]; then
    cargo build --profile "$profile" --target "$target" -j "${NOOBIFY_JOBS:-4}"
fi
[ -f "$built" ] || die "$built is not there (built with another profile or target folder?)"
# (An ELF program says what it runs on in its 19th and 20th bytes: 3e 00 is x86_64.
# Read as bytes: a computer just set up has no `file`.)
bytes() { od -An -tx1 -j "$2" -N "$3" "$1" | tr -d ' \n'; }
[ "$(bytes "$built" 0 4)$(bytes "$built" 18 2)" = 7f454c463e00 ] || die "$built is not an x86_64 program"

unix_tools linux-x86_64

name="noobify-$version-linux-x86_64"
folder="dist/linux/$name"
rm -rf dist/linux
mkdir -p "$folder"
cp "$built" "$folder/noobify"
chmod 755 "$folder/noobify"
cp LICENSE "$folder/LICENSE"

# The icon: the logo as noobify.exe's is drawn (scripts/linux-icon.rs). noobify looks
# for it beside itself when it adds itself to the menu.
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
rustc --edition 2024 -O scripts/linux-icon.rs -o "$work/icon-gen"
"$work/icon-gen" "$folder/noobify.png"
# (A PNG begins with its name, and says how wide and tall it is from its 17th byte.)
[ "$(bytes "$folder/noobify.png" 0 8)$(bytes "$folder/noobify.png" 16 8)" = 89504e470d0a1a0a0000010000000100 ] || die "the icon drawn is not a 256 pixel PNG"

# The menu entry, for whoever installs noobify for everyone (README.txt): it names the
# program and the icon alone, which a desktop then finds on PATH and among its icons.
# The one noobify writes for one person names the folder it runs from instead.
cat > "$folder/noobify.desktop" << 'ENTRY'
[Desktop Entry]
Type=Application
Version=1.0
Name=noobify
GenericName=Music Player
Comment=A music player
Exec=noobify --open %u
TryExec=noobify
Icon=noobify
Terminal=false
Categories=AudioVideo;Audio;Player;
MimeType=x-scheme-handler/noobify;
StartupWMClass=noobify
ENTRY
if command -v desktop-file-validate > /dev/null; then
    desktop-file-validate "$folder/noobify.desktop" || die "noobify.desktop is not a desktop entry"
fi

if [ -n "$tools" ]; then
    mkdir -p "$folder/tools"
    for tool in yt-dlp deno ffmpeg ffprobe ffmpeg-LICENSE.txt; do
        [ -f "$tools/$tool" ] || continue
        cp "$tools/$tool" "$folder/tools/$tool"
        case "$tool" in *.txt) chmod 644 "$folder/tools/$tool" ;; *) chmod 755 "$folder/tools/$tool" ;; esac
    done
    for tool in yt-dlp ffmpeg; do
        [ -f "$folder/tools/$tool" ] || die "$tools has no $tool"
    done
fi

cat > "$folder/README.txt" << README
noobify $version for Linux (x86_64)

Run it from this folder, wherever it is unpacked:

    ./noobify

The first time it runs it adds itself to your desktop's menu, and takes noobify://
links (the ones a listening party's invitation is). Nothing else is installed. Its
settings are kept in ~/.config/noobify.

It needs glibc 2.39 or later (Ubuntu 24.04, Debian 13, Fedora 40 and anything newer),
ALSA's library (libasound2) and OpenSSL 3 (libssl.so.3 and libcrypto.so.3: the package
libssl3 or libssl3t64 on Debian and Ubuntu, openssl-libs on Fedora), which a
desktop already has. Sound goes through PipeWire, PulseAudio or ALSA, whichever the
computer uses.

Your sign-ins are kept in the desktop's keyring (GNOME Keyring, KWallet's Secret
Service) when one is running, and otherwise in a file only your account can read.

The shortcuts that work in any window need X11. Under Wayland they work while
noobify's window is in front, and the keyboard's media keys work everywhere.

To install it for everyone instead (as root):

    cp -r . /opt/noobify
    ln -s /opt/noobify/noobify /usr/local/bin/noobify
    install -Dm644 noobify.png /usr/share/icons/hicolor/256x256/apps/noobify.png
    install -Dm644 noobify.desktop /usr/share/applications/noobify.desktop

tools/ holds the programs noobify uses for YouTube: yt-dlp (Unlicense), Deno (MIT)
and ffmpeg with its ffprobe (GPL, see tools/ffmpeg-LICENSE.txt). noobify keeps yt-dlp current by
itself. noobify is GPL-3.0-only (LICENSE): https://noobify.xyz
README

tarball="dist/$name.tar.gz"
rm -f "$tarball"
# Owned by nobody in particular, and in the order of their names: whoever unpacks it
# owns it, and the same folder makes the same tarball.
tar --sort=name --owner=0 --group=0 --numeric-owner -czf "$tarball" -C dist/linux "$name"
tar -tzf "$tarball" > "$work/listed"
for need in noobify noobify.png noobify.desktop LICENSE README.txt; do
    grep -qx "$name/$need" "$work/listed" || die "$tarball has no $need"
done

echo "package-linux: $tarball"
sed 's/^/    /' "$work/listed"
du -sh "$folder" "$tarball"
(cd dist && sha256sum "$name.tar.gz")

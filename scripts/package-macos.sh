#!/usr/bin/env bash
# Builds noobify for macOS on Apple Silicon, on a Mac:
#   dist/macos/Noobify.app                        the app, signed ad hoc (no developer
#                                                  identity: it runs on this Mac, and on
#                                                  another once the person opening it
#                                                  allows it in System Settings)
#   dist/Noobify-<version>-macos-arm64.zip        the app, zipped as Finder zips it
#
#   bash scripts/package-macos.sh
#
# What it goes by:
#   NOOBIFY_SKIP_BUILD=1   package what is already built
#   NOOBIFY_PROFILE=...    the Cargo profile (default: dist, as package.sh ships)
#   NOOBIFY_TOOLS=...      where the tools put inside the app come from (yt-dlp, Deno
#                          and ffmpeg, in Contents/Resources/tools, where noobify looks
#                          first). Unset: fetched once and kept (scripts/unix-tools.sh).
#                          A folder: taken from it as they are. "none": left out, and
#                          noobify uses the ones on PATH, or in Homebrew's folder.
#   NOOBIFY_JOBS=<n>       how many things Cargo builds at once (default: 4, which a
#                          fanless Mac keeps up without slowing itself down)
#   CARGO_TARGET_DIR       where Cargo builds, when not ./target
#
# Windows' packaging (package.sh, release.sh, installer.iss) is another thing entirely
# and is not touched by this.
set -euo pipefail
cd "$(dirname "$0")/.."

die() { echo "package-macos: $*" >&2; exit 1; }

[ "$(uname -s)" = Darwin ] || die "this runs on a Mac (it needs codesign, sips and iconutil)"
for tool in cargo rustc codesign sips iconutil ditto plutil; do
    command -v "$tool" > /dev/null || die "$tool is not on PATH"
done
source scripts/unix-tools.sh

target=aarch64-apple-darwin
profile="${NOOBIFY_PROFILE:-dist}"
target_dir="${CARGO_TARGET_DIR:-target}"
# (Cargo's own folder for the dev profile is "debug".)
built="$target_dir/$target/$([ "$profile" = dev ] && echo debug || echo "$profile")/noobify"

version="$(tr -d '\r' < Cargo.toml | sed -n 's/^version = "\(.*\)"/\1/p' | head -1 | tr '+' '.')"
[ -n "$version" ] || die "Cargo.toml's version couldn't be read"
# macOS wants numbers alone: 0.5.4-beta.5 is 0.5.4 there, and its build 0.5.4.5.
numbers="${version%%-*}"
build="$numbers"
case "$version" in
    *-*) pre="${version##*.}"; case "$pre" in '' | *[!0-9]*) ;; *) build="$numbers.$pre" ;; esac ;;
esac

if [ "${NOOBIFY_SKIP_BUILD:-}" != 1 ]; then
    cargo build --profile "$profile" --target "$target" -j "${NOOBIFY_JOBS:-4}"
fi
[ -f "$built" ] || die "$built is not there (built with another profile or target folder?)"
file "$built" | grep -q 'arm64' || die "$built is not an arm64 program"

unix_tools macos-arm64

# The links macOS hands this app (Info.plist's CFBundleURLTypes): noobify:// ones, and
# the one Discord opens to start it for an invitation, named after noobify's Discord
# application as src/discord.rs has it.
discord_app="$(tr -d '\r' < src/discord.rs | sed -n 's/^const APP_ID: &str = "\([0-9]*\)";.*/\1/p' | head -1)"
[ -n "$discord_app" ] || die "src/discord.rs's APP_ID couldn't be read"

app="dist/macos/Noobify.app"
rm -rf dist/macos
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$built" "$app/Contents/MacOS/noobify"
chmod 755 "$app/Contents/MacOS/noobify"

# The icon: the logo drawn at each size macOS asks for (scripts/macos-icon.rs, which
# draws it as noobify.exe's is drawn), then made into an .icns.
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
rustc --edition 2024 -O scripts/macos-icon.rs -o "$work/icon-gen"
"$work/icon-gen" "$work"
set="$work/noobify.iconset"
mkdir "$set"
png() { sips -s format png "$work/logo-$1.tiff" --out "$set/$2" > /dev/null; }
for points in 16 32 128 256 512; do
    png "$points" "icon_${points}x${points}.png"
    png "$((points * 2))" "icon_${points}x${points}@2x.png"
done
iconutil -c icns "$set" -o "$app/Contents/Resources/noobify.icns"

cat > "$app/Contents/Info.plist" << PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>Noobify</string>
    <key>CFBundleExecutable</key>
    <string>noobify</string>
    <key>CFBundleIconFile</key>
    <string>noobify</string>
    <key>CFBundleIdentifier</key>
    <string>xyz.noobify.app</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>Noobify</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleURLTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeRole</key>
            <string>Viewer</string>
            <key>CFBundleURLName</key>
            <string>xyz.noobify.app.link</string>
            <key>CFBundleURLSchemes</key>
            <array>
                <string>noobify</string>
            </array>
        </dict>
        <dict>
            <key>CFBundleTypeRole</key>
            <string>Viewer</string>
            <key>CFBundleURLName</key>
            <string>xyz.noobify.app.discord</string>
            <key>CFBundleURLSchemes</key>
            <array>
                <string>discord-$discord_app</string>
            </array>
        </dict>
    </array>
    <key>CFBundleShortVersionString</key>
    <string>$numbers</string>
    <key>CFBundleVersion</key>
    <string>$build</string>
    <key>NoobifyVersion</key>
    <string>$version</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.music</string>
    <key>LSMinimumSystemVersion</key>
    <string>11.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSHumanReadableCopyright</key>
    <string>Copyright (c) 2026 xylloz. GPL-3.0-only.</string>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist" > /dev/null || die "Info.plist is not a property list"
[ "$(plutil -extract CFBundleURLTypes.0.CFBundleURLSchemes.0 raw "$app/Contents/Info.plist")" = noobify ] || die "Info.plist doesn't take noobify:// links"
cp LICENSE "$app/Contents/Resources/LICENSE"

# The helper programs: inside the app, each signed before the app is, and each run
# once as signed (a program that packs itself, as yt-dlp does, must still start).
if [ -n "$tools" ]; then
    mkdir -p "$app/Contents/Resources/tools"
    for name in yt-dlp ffmpeg ffprobe deno; do
        [ -f "$tools/$name" ] || continue
        cp "$tools/$name" "$app/Contents/Resources/tools/$name"
        chmod 755 "$app/Contents/Resources/tools/$name"
        codesign --force --sign - --timestamp=none "$app/Contents/Resources/tools/$name"
        case "$name" in ffmpeg | ffprobe) says=-version ;; *) says=--version ;; esac
        "$app/Contents/Resources/tools/$name" "$says" > /dev/null 2>&1 || die "$name doesn't run once inside the app"
    done
    [ -f "$tools/ffmpeg-LICENSE.txt" ] && cp "$tools/ffmpeg-LICENSE.txt" "$app/Contents/Resources/tools/ffmpeg-LICENSE.txt"
    for name in yt-dlp ffmpeg; do
        [ -f "$app/Contents/Resources/tools/$name" ] || die "$tools has no $name"
    done
fi

# Signed ad hoc ("-": no identity). Apple Silicon runs nothing unsigned, and the
# linker's own signature no longer covers a program once it sits in an app.
codesign --force --sign - --timestamp=none "$app"
codesign --verify --deep --strict "$app" || die "the app's signature doesn't verify"

zip="dist/Noobify-$version-macos-arm64.zip"
rm -f "$zip"
# (Without what only a Mac's own disk keeps beside a file: zipped along, it comes out
# as "._" files on anything else, and the signature covers none of it.)
ditto -c -k --keepParent --norsrc --noextattr "$app" "$zip"
names="$(unzip -Z1 "$zip")"
if grep -Eq '(^|/)\._|^__MACOSX/' <<< "$names"; then
    die "$zip holds \"._\" files"
fi

echo "package-macos: $app ($(codesign -dv "$app" 2>&1 | sed -n 's/^Signature=//p'), $(lipo -archs "$app/Contents/MacOS/noobify"))"
du -sh "$app" "$zip"

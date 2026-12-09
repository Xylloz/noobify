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
#   NOOBIFY_TOOLS=<folder> yt-dlp, ffmpeg and ffprobe (and deno) to put inside the app, in
#                          Contents/Resources/tools, where noobify looks first. Without
#                          it noobify uses the ones on PATH, or in Homebrew's folder.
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
cp LICENSE "$app/Contents/Resources/LICENSE"

# The helper programs, when given: inside the app, each signed before the app is.
if [ -n "${NOOBIFY_TOOLS:-}" ]; then
    [ -d "$NOOBIFY_TOOLS" ] || die "NOOBIFY_TOOLS ($NOOBIFY_TOOLS) is not a folder"
    mkdir -p "$app/Contents/Resources/tools"
    for name in yt-dlp ffmpeg ffprobe deno; do
        [ -f "$NOOBIFY_TOOLS/$name" ] || continue
        cp "$NOOBIFY_TOOLS/$name" "$app/Contents/Resources/tools/$name"
        chmod 755 "$app/Contents/Resources/tools/$name"
        codesign --force --sign - --timestamp=none "$app/Contents/Resources/tools/$name"
    done
fi

# Signed ad hoc ("-": no identity). Apple Silicon runs nothing unsigned, and the
# linker's own signature no longer covers a program once it sits in an app.
codesign --force --sign - --timestamp=none "$app"
codesign --verify --deep --strict "$app" || die "the app's signature doesn't verify"

zip="dist/Noobify-$version-macos-arm64.zip"
rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip"

echo "package-macos: $app ($(codesign -dv "$app" 2>&1 | sed -n 's/^Signature=//p'), $(lipo -archs "$app/Contents/MacOS/noobify"))"
du -sh "$app" "$zip"

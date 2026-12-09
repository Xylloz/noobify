# The helper programs noobify comes with on macOS and Linux (yt-dlp, Deno, ffmpeg with
# its ffprobe, and ffmpeg-LICENSE.txt), for scripts/package-macos.sh and
# scripts/package-linux.sh, which read this in (`source`). Like package.sh's, they are
# fetched once into a folder kept outside the checkout, noted there with their SHA-256,
# and taken from it afterwards for as long as they are what was put there.
#
#   unix_tools <macos-arm64 | linux-x86_64>   fills $tools with the folder to take them from
#
# What it goes by:
#   NOOBIFY_TOOLS=<folder>      take them from here instead, as they are (nothing fetched)
#   NOOBIFY_TOOLS=none          none: noobify uses the ones on PATH
#   NOOBIFY_REFRESH_TOOLS=1     fetch them afresh
#   NOOBIFY_TOOLS_CACHE=<dir>   where they are kept (default: ~/.cache/noobify-release-tools)

unix_tool_files="yt-dlp deno ffmpeg ffprobe ffmpeg-LICENSE.txt"

# ffmpeg and its ffprobe are one build each, named here with its SHA-256: never
# "latest", which is another file from one day to the next. A file that does not hash
# to what is written here stops the packaging. To move to a newer build, change the
# address and the hash together (sha256sum of the file as downloaded).
#
# Linux: the static GPL build yt-dlp's own project makes for it, the one of 31 October
# 2026 (FFmpeg master N-128251-g6d1bfd7609). Its month-end builds are the ones kept for
# years; the daily ones go after a fortnight.
ffmpeg_linux_url=https://github.com/yt-dlp/FFmpeg-Builds/releases/download/autobuild-2026-10-31-18-18/ffmpeg-N-128251-g6d1bfd7609-linux64-gpl.tar.xz
ffmpeg_linux_sha256=15a749965405a91d76b524ce0d1a61d230825c9e55c51110450b63c92a62036a
# macOS: a static arm64 build (GPL) of FFmpeg 9.1, as Windows' is from gyan.dev, with
# ffmpeg.zip and ffprobe.zip under one address.
ffmpeg_macos_url=https://ffmpeg.martin-riedl.de/download/macos/arm64/1795207104_9.1
ffmpeg_macos_sha256=1f66e9a690a7f1c9e60b012379f8869c11818d1797f45b21dbb2f2564ba61ae1
ffprobe_macos_sha256=6ef2df5f575042923a28537ab37adf936f28bf3e7b85de23a1447ed447ec1dbd

# unix_tools_pinned <platform>: which ffmpeg build is wanted for it, as noted in the
# kept folder (PINNED): a folder kept from another build is filled again.
unix_tools_pinned() {
    case "$1" in
        macos-arm64) echo "$ffmpeg_macos_url $ffmpeg_macos_sha256 $ffprobe_macos_sha256" ;;
        linux-x86_64) echo "$ffmpeg_linux_url $ffmpeg_linux_sha256" ;;
    esac
}

tools_die() { echo "tools: $*" >&2; exit 1; }

# sha256 <file...>: as sha256sum prints it, on a Mac too (which has shasum instead).
sha256() {
    if command -v sha256sum > /dev/null; then sha256sum "$@"; else shasum -a 256 "$@"; fi
}

# Whether everything in the kept folder $1 is there, and still what was put there.
unix_tools_kept() {
    local file
    for file in $unix_tool_files SHA256SUMS PINNED; do
        [ -f "$1/$file" ] || return 1
    done
    [ "$(cat "$1/PINNED")" = "$(unix_tools_pinned "${1##*/}")" ] || return 1
    (cd "$1" && sha256 $unix_tool_files | diff -q - SHA256SUMS > /dev/null 2>&1)
}

# fetch <file> <address>: all of it or nothing (a server's error page is not a program).
fetch() {
    curl -fsSL --retry 3 -o "$1" "$2" || tools_die "couldn't fetch $2"
    [ -s "$1" ] || tools_die "$2 came empty"
}

# tools_pinned <file> <the SHA-256 written in this script> <what it is>: the file
# fetched is the very build named above, or nothing goes on.
tools_pinned() {
    local have
    have="$(sha256 "$1" | awk '{ print $1 }')"
    [ -n "$2" ] && [ "$2" = "$have" ] || tools_die "the $3 fetched is not the build scripts/unix-tools.sh names (it hashes to $have, not $2)"
}

# Fills the kept folder $2 for the platform $1, in a folder beside it that takes its
# place only once everything is in it.
unix_tools_fill() {
    local platform="$1" kept="$2" new="$2.new" got ytdlp deno_zip sums want have name
    rm -rf "$new"
    mkdir -p "$new"
    got="$(mktemp -d)"
    case "$platform" in
        macos-arm64) ytdlp=yt-dlp_macos deno_zip=deno-aarch64-apple-darwin.zip ;;
        linux-x86_64) ytdlp=yt-dlp_linux deno_zip=deno-x86_64-unknown-linux-gnu.zip ;;
        *) tools_die "no tools are known for $platform" ;;
    esac

    # yt-dlp says what each of its files hashes to: the one fetched is checked by it.
    fetch "$new/yt-dlp" "https://github.com/yt-dlp/yt-dlp/releases/latest/download/$ytdlp"
    fetch "$got/SHA2-256SUMS" https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS
    want="$(tr -d '\r' < "$got/SHA2-256SUMS" | awk -v name="$ytdlp" '$2 == name { print $1 }')"
    have="$(sha256 "$new/yt-dlp" | awk '{ print $1 }')"
    [ -n "$want" ] && [ "$want" = "$have" ] || tools_die "the yt-dlp fetched is not the one yt-dlp published ($have, not ${want:-anything listed})"

    # Deno likewise, in a file beside its zip.
    fetch "$got/deno.zip" "https://github.com/denoland/deno/releases/latest/download/$deno_zip"
    fetch "$got/deno.zip.sha256sum" "https://github.com/denoland/deno/releases/latest/download/$deno_zip.sha256sum"
    want="$(tr -d '\r' < "$got/deno.zip.sha256sum" | grep -Eio '[0-9a-f]{64}' | head -1 | tr 'A-F' 'a-f')"
    have="$(sha256 "$got/deno.zip" | awk '{ print $1 }')"
    [ -n "$want" ] && [ "$want" = "$have" ] || tools_die "the Deno fetched is not the one Deno published ($have, not ${want:-anything listed})"
    unzip -q -o "$got/deno.zip" -d "$new"
    [ -f "$new/deno" ] || tools_die "no deno in what was downloaded"

    case "$platform" in
        macos-arm64)
            # The build named at the top of this file, and the ffprobe made with it.
            for name in ffmpeg ffprobe; do
                fetch "$got/$name.zip" "$ffmpeg_macos_url/$name.zip"
                if [ "$name" = ffmpeg ]; then want="$ffmpeg_macos_sha256"; else want="$ffprobe_macos_sha256"; fi
                tools_pinned "$got/$name.zip" "$want" "$name"
                unzip -q -o "$got/$name.zip" -d "$got/$name"
                sums="$(find "$got/$name" -type f -name "$name" | head -1)"
                [ -n "$sums" ] || tools_die "no $name in what was downloaded"
                cp "$sums" "$new/$name"
            done
            cat > "$new/ffmpeg-LICENSE.txt" << 'NOTE'
FFmpeg (https://ffmpeg.org) is licensed under the GNU General Public License, version 3
or later (https://www.gnu.org/licenses/gpl-3.0.html): this build includes GPL parts.
This build is from https://ffmpeg.martin-riedl.de, where its source and build scripts
are linked.
NOTE
            ;;
        linux-x86_64)
            # The build named at the top of this file, checked before anything is
            # unpacked; ffprobe is in the same archive.
            fetch "$got/ffmpeg.tar.xz" "$ffmpeg_linux_url"
            tools_pinned "$got/ffmpeg.tar.xz" "$ffmpeg_linux_sha256" ffmpeg
            mkdir -p "$got/ffmpeg"
            tar -xJf "$got/ffmpeg.tar.xz" -C "$got/ffmpeg"
            for name in ffmpeg ffprobe; do
                sums="$(find "$got/ffmpeg" -type f -path "*/bin/$name" | head -1)"
                [ -n "$sums" ] || tools_die "no $name in what was downloaded"
                cp "$sums" "$new/$name"
            done
            {
                echo "FFmpeg (https://ffmpeg.org), a static build with GPL parts, from"
                echo "https://github.com/yt-dlp/FFmpeg-Builds, where its source and build scripts are."
                echo
                cat "$(find "$got/ffmpeg" -type f -name 'LICENSE*' | head -1)"
            } > "$new/ffmpeg-LICENSE.txt"
            ;;
    esac
    rm -rf "$got"

    chmod 755 "$new/yt-dlp" "$new/deno" "$new/ffmpeg" "$new/ffprobe"
    (cd "$new" && sha256 $unix_tool_files > SHA256SUMS)
    unix_tools_pinned "$platform" > "$new/PINNED"
    rm -rf "$kept"
    mv "$new" "$kept"
    echo "tools: downloaded to $kept"
}

# unix_tools <platform>: sets $tools to the folder the tools are taken from, or to
# nothing when none are wanted.
unix_tools() {
    local platform="$1" kept
    tools=
    case "${NOOBIFY_TOOLS:-}" in
        none) echo "tools: none (NOOBIFY_TOOLS=none): noobify uses the ones on PATH"; return 0 ;;
        '') ;;
        *)
            [ -d "$NOOBIFY_TOOLS" ] || tools_die "NOOBIFY_TOOLS ($NOOBIFY_TOOLS) is not a folder"
            tools="$NOOBIFY_TOOLS"
            echo "tools: from NOOBIFY_TOOLS ($tools)"
            return 0
            ;;
    esac
    for need in curl unzip; do
        command -v "$need" > /dev/null || tools_die "$need is not on PATH (it fetches the tools; NOOBIFY_TOOLS=none packages without them)"
    done
    kept="${NOOBIFY_TOOLS_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/noobify-release-tools}/$platform"
    mkdir -p "$(dirname "$kept")"
    if [ -n "${NOOBIFY_REFRESH_TOOLS:-}" ] || ! unix_tools_kept "$kept"; then
        unix_tools_fill "$platform" "$kept"
    else
        echo "tools: $kept, as kept"
    fi
    tools="$kept"
}

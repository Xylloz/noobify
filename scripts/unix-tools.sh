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

# (Which build of each, with its SHA-256: tools.lock.json, read by tools-lock.sh.)
source "$(dirname "${BASH_SOURCE[0]}")/tools-lock.sh"

# Whether everything in the kept folder $1 is there, and still what was put there.
unix_tools_kept() {
    local file
    for file in $unix_tool_files SHA256SUMS PINNED; do
        [ -f "$1/$file" ] || return 1
    done
    [ "$(cat "$1/PINNED")" = "$(lock_noted "${1##*/}")" ] || return 1
    (cd "$1" && sha256 $unix_tool_files | diff -q - SHA256SUMS > /dev/null 2>&1)
}

# Fills the kept folder $2 for the platform $1, in a folder beside it that takes its
# place only once everything is in it.
unix_tools_fill() {
    local platform="$1" kept="$2" new="$2.new" got sums name
    case "$platform" in macos-arm64 | linux-x86_64) ;; *) tools_die "no tools are known for $platform" ;; esac
    rm -rf "$new"
    mkdir -p "$new"
    got="$(mktemp -d)"
    # (Each is checked before anything is unpacked or run.)
    lock_fetch "$new/yt-dlp" "$platform/yt-dlp"
    lock_fetch "$got/deno.zip" "$platform/deno.zip"
    unzip -q -o "$got/deno.zip" -d "$new"
    [ -f "$new/deno" ] || tools_die "no deno in what was downloaded"

    case "$platform" in
        macos-arm64)
            # A static build (GPL), and the ffprobe made with it.
            for name in ffmpeg ffprobe; do
                lock_fetch "$got/$name.zip" "$platform/$name.zip"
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
            # The static GPL build yt-dlp's own project makes for it (of its builds the
            # month-end ones are kept for years); ffprobe is in the same archive.
            lock_fetch "$got/ffmpeg.tar.xz" "$platform/ffmpeg.tar.xz"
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
    lock_noted "$platform" > "$new/PINNED"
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

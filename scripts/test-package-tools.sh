#!/usr/bin/env bash
# package.sh's folder of kept tools (`first`, `tools_kept`, `fill_tools`), run as
# package.sh runs them (set -euo pipefail) with nothing fetched and nothing of this
# computer's touched: winget's folder and the kept one are made up under a folder
# thrown away, and curl and unzip are stood in for.
#   bash scripts/test-package-tools.sh
set -euo pipefail
cd "$(dirname "$0")/.."

failed=0
check() { # check <what> <command...>: ok when the command succeeds
    local what="$1"
    shift
    if "$@"; then echo "ok   $what"; else echo "FAIL $what"; failed=$((failed + 1)); fi
}

not() { ! "$@"; }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# package.sh's own functions, as they are written there (a checkout with Windows line
# endings read from WSL included).
tr -d '\r' < package.sh | sed -n '/^# Inno Setup.s compiler, or nothing\.$/,/^if \[ -n "\$check" \]; then$/p' | sed '$d' > "$work/functions.sh"
check "package.sh's functions are found" grep -q '^fill_tools() {$' "$work/functions.sh"

# run <winget's folder> <the kept folder> <commands>: in a shell of its own, as
# package.sh is set up, with curl and unzip that fetch and unpack nothing real.
run() {
    packages="$1" kept_tools="$2" bash -c '
        set -euo pipefail
        tool_files="yt-dlp.exe deno.exe ffmpeg.exe ffmpeg-LICENSE.txt"
        curl() { # ... -o <file> <address>
            while [ "$1" != -o ]; do shift; done
            echo "downloaded from $3" > "$2"
        }
        unzip() { # -q -o <zip> -d <folder>
            mkdir -p "$5"
            case "$3" in
                */deno.zip) echo deno > "$5/deno.exe" ;;
                */ffmpeg.zip)
                    mkdir -p "$5/ffmpeg-8.0-essentials_build/bin"
                    [ -n "${NO_FFMPEG:-}" ] || echo ffmpeg > "$5/ffmpeg-8.0-essentials_build/bin/ffmpeg.exe"
                    echo licence > "$5/ffmpeg-8.0-essentials_build/LICENSE"
                    ;;
            esac
        }
        source "$0"
        eval "$1"
    ' "$work/functions.sh" "$3"
}

# `first`: a folder that isn't there, a glob nothing matches, and a find cut short by
# head (it has far more to say than head reads) are all "nothing" or "the first", never
# the end of the script.
check "first: a folder that isn't there is nothing, and the script goes on" \
    test "$(run "$work/none" "$work/kept0" 'found="$(first "$packages"/yt-dlp.yt-dlp* -name yt-dlp.exe)"; echo "went on [$found]"')" = "went on []"
check "first: a find cut short by head (SIGPIPE) is its first line, and the script goes on" \
    test "$(run "$work/none" "$work/kept0" 'find() { seq 1 300000; }; found="$(first anything)"; echo "went on [$found]"')" = "went on [1]"
check "(that stand-in find is cut short: without first, the script would end there)" \
    bash -c '! bash -c "set -euo pipefail; find() { seq 1 300000; }; found=\"\$(find x | head -1)\"; echo went on" >/dev/null 2>&1'

# Nothing installed with winget: the tools are downloaded.
out="$(run "$work/none" "$work/kept1" 'fill_tools; tools_kept && echo kept' 2>&1)" || true
check "no winget installs: the script goes on to download them" grep -q "downloading them" <<< "$out"
check "and what was downloaded is kept, with its checksums" grep -qx "kept" <<< "$out"
check "all four files, from where the release build gets them" \
    grep -q "yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe" "$work/kept1/yt-dlp.exe"
check "(deno.exe, ffmpeg.exe and its licence unpacked)" test -f "$work/kept1/deno.exe" -a -f "$work/kept1/ffmpeg.exe" -a -f "$work/kept1/ffmpeg-LICENSE.txt"
check "nothing left over from the fetch" test ! -e "$work/kept1/fetch" -a ! -e "$work/kept1.new"

# Only some of them installed with winget: none of winget's among the downloaded ones.
mkdir -p "$work/some/yt-dlp.yt-dlp_x" && echo winget > "$work/some/yt-dlp.yt-dlp_x/yt-dlp.exe"
out="$(run "$work/some" "$work/kept2" 'fill_tools; tools_kept && echo kept' 2>&1)" || true
check "only yt-dlp from winget: all are downloaded" grep -qx "kept" <<< "$out"
check "and winget's yt-dlp isn't mixed in" grep -q "^downloaded from" "$work/kept2/yt-dlp.exe"

# All of them installed with winget, some twice over (two versions unpacked).
for at in yt-dlp.yt-dlp_x/yt-dlp.exe yt-dlp.yt-dlp_y/yt-dlp.exe DenoLand.Deno_x/deno.exe Gyan.FFmpeg_x/ffmpeg-8/bin/ffmpeg.exe Gyan.FFmpeg_y/ffmpeg-7/bin/ffmpeg.exe Gyan.FFmpeg_x/ffmpeg-8/LICENSE Gyan.FFmpeg_y/ffmpeg-7/LICENSE; do
    mkdir -p "$work/all/$(dirname "$at")" && echo winget > "$work/all/$at"
done
out="$(run "$work/all" "$work/kept3" 'fill_tools; tools_kept && echo kept' 2>&1)" || true
check "all from winget, some found twice: copied, nothing downloaded" bash -c 'grep -qx kept <<< "$1" && ! grep -q downloading <<< "$1"' _ "$out"
check "(they are winget's)" grep -qx winget "$work/kept3/ffmpeg.exe"

# A kept file that changed is no longer what was put there.
echo other > "$work/kept3/deno.exe"
check "a kept file that changed: not kept as it was, so it is filled afresh" \
    not run "$work/all" "$work/kept3" 'tools_kept'

# A download without ffmpeg.exe in it: said so, and what was kept before is left.
out="$(NO_FFMPEG=1 run "$work/none" "$work/kept1" 'fill_tools; echo "went on"' 2>&1)" || true
check "a download with no ffmpeg.exe in it stops, saying so" bash -c 'grep -q "no ffmpeg.exe in what was downloaded" <<< "$1" && ! grep -q "went on" <<< "$1"' _ "$out"
check "and the tools kept before are still there" run "$work/none" "$work/kept1" 'tools_kept'

[ "$failed" = 0 ] && echo "all ok" || echo "$failed failed"
exit "$failed"

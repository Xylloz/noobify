#!/usr/bin/env bash
# package.sh's folder of kept tools (`first`, `tools_kept`, `fill_tools`), run as
# package.sh runs them (set -euo pipefail) with nothing fetched and nothing of this
# computer's touched: the kept folder is made up under a folder thrown away, and curl,
# unzip and the lock are stood in for. Then the real lock, as it is written.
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

# A lock naming made-up files, each with its hash, as tools.lock.json does the real ones.
site="$work/site"
mkdir -p "$site"
for file in yt-dlp.exe deno.zip ffmpeg.zip; do echo "this is $file" > "$site/$file"; done
lock_of() { # lock_of <folder of files>: a lock for what is in it
    local file
    echo "{"
    for file in yt-dlp.exe deno.zip ffmpeg.zip; do
        echo "  \"windows-x86_64/$file\": { \"version\": \"1\", \"url\": \"https://example.com/v1/$file\", \"sha256\": \"$(sha256sum "$1/$file" | cut -d' ' -f1)\" },"
    done
    echo "}"
}
lock_of "$site" > "$work/lock.json"

# run <what is up at the addresses> <the kept folder> <commands>: in a shell of its own,
# as package.sh is set up, with curl and unzip that fetch and unpack nothing real.
run() {
    SITE="$1" kept_tools="$2" NOOBIFY_TOOLS_LOCK="${LOCK:-$work/lock.json}" bash -c '
        set -euo pipefail
        tool_files="yt-dlp.exe deno.exe ffmpeg.exe ffmpeg-LICENSE.txt"
        curl() { # ... -o <file> <address>
            while [ "$1" != -o ]; do shift; done
            cp "$SITE/${3##*/}" "$2"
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
        # Without unzip: the tar.exe of Windows, stood in for by the same.
        windows_tar=none
        winpath() { echo "$1"; }
        if [ -n "${NO_UNZIP:-}" ]; then
            command() { [ "$2" != unzip ] && builtin command "$@"; }
            [ "$NO_UNZIP" = nor-tar ] || windows_tar=its_tar
            eval "stand_in_$(declare -f unzip)"
            its_tar() { echo "by tar"; stand_in_unzip -q -o "$2" -d "$4"; } # -xf <zip> -C <folder>
            unzip() { echo "unzip was run" >&2; return 1; }
        fi
        source scripts/tools-lock.sh
        source "$0"
        eval "$1"
    ' "$work/functions.sh" "$3"
}

# `first`: a folder that isn't there, a glob nothing matches, and a find cut short by
# head (it has far more to say than head reads) are all "nothing" or "the first", never
# the end of the script.
check "first: a folder that isn't there is nothing, and the script goes on" \
    test "$(run "$work/none" "$work/kept0" 'found="$(first "$SITE"/none* -name yt-dlp.exe)"; echo "went on [$found]"')" = "went on []"
check "first: a find cut short by head (SIGPIPE) is its first line, and the script goes on" \
    test "$(run "$work/none" "$work/kept0" 'find() { seq 1 300000; }; found="$(first anything)"; echo "went on [$found]"')" = "went on [1]"
check "(that stand-in find is cut short: without first, the script would end there)" \
    bash -c '! bash -c "set -euo pipefail; find() { seq 1 300000; }; found=\"\$(find x | head -1)\"; echo went on" >/dev/null 2>&1'

# None kept: the builds the lock names are fetched, and kept.
out="$(run "$site" "$work/kept1" 'fill_tools; tools_kept && echo kept' 2>&1)" || true
check "none kept: fetched, and kept with their checksums" grep -qx "kept" <<< "$out"
check "yt-dlp.exe is the very file the lock names" cmp -s "$site/yt-dlp.exe" "$work/kept1/yt-dlp.exe"
check "(deno.exe, ffmpeg.exe and its licence unpacked)" test -f "$work/kept1/deno.exe" -a -f "$work/kept1/ffmpeg.exe" -a -f "$work/kept1/ffmpeg-LICENSE.txt"
check "nothing left over from the fetch" test ! -e "$work/kept1/fetch" -a ! -e "$work/kept1.new"

# No unzip on this computer: Windows' own tar.exe unpacks them; without either, it says so.
out="$(NO_UNZIP=1 run "$site" "$work/kept5" 'fill_tools; tools_kept && echo kept' 2>&1)" || true
check "no unzip: unpacked by Windows' tar.exe, and kept" bash -c '[ "$(grep -cx "by tar" <<< "$1")" = 2 ] && grep -qx kept <<< "$1"' _ "$out"
check "(the same files)" test -f "$work/kept5/deno.exe" -a -f "$work/kept5/ffmpeg.exe" -a -f "$work/kept5/ffmpeg-LICENSE.txt"
out="$(NO_UNZIP=nor-tar run "$site" "$work/kept6" 'fill_tools; echo "went on"' 2>&1)" || true
check "neither: it stops, saying what is needed" bash -c 'grep -q "is needed to unpack the tools" <<< "$1" && ! grep -q "went on" <<< "$1"' _ "$out"

# Another file at any of the addresses: nothing goes on, and nothing of it is kept.
for file in yt-dlp.exe deno.zip ffmpeg.zip; do
    rm -rf "$work/swapped" && cp -r "$site" "$work/swapped" && echo "something else" > "$work/swapped/$file"
    out="$(run "$work/swapped" "$work/kept2" 'fill_tools; echo "went on"' 2>&1)" || true
    check "a $file that isn't the build named stops it, saying so" bash -c 'grep -q "fetched is not the build tools.lock.json names" <<< "$1" && ! grep -q "went on" <<< "$1"' _ "$out"
    check "and nothing is kept" test ! -e "$work/kept2"
done

# A kept file that changed is no longer what was put there, nor are builds another lock names.
cp -r "$work/kept1" "$work/kept3"
echo other > "$work/kept3/deno.exe"
check "a kept file that changed: not kept as it was, so it is filled afresh" \
    not run "$site" "$work/kept3" 'tools_kept'
rm -rf "$work/newer" && cp -r "$site" "$work/newer" && echo "a newer one" > "$work/newer/deno.zip"
lock_of "$work/newer" > "$work/newer.json"
LOCK="$work/newer.json"
check "a lock that names a newer Deno: what is kept is not it, so it is filled again" not run "$site" "$work/kept1" 'tools_kept'
check "by the newer lock, from what is up now" run "$work/newer" "$work/kept4" 'fill_tools >/dev/null; tools_kept'
unset LOCK

# A download without ffmpeg.exe in it: said so, and what was kept before is left.
out="$(NO_FFMPEG=1 run "$site" "$work/kept1" 'fill_tools; echo "went on"' 2>&1)" || true
check "a download with no ffmpeg.exe in it stops, saying so" bash -c 'grep -q "no ffmpeg.exe in what was downloaded" <<< "$1" && ! grep -q "went on" <<< "$1"' _ "$out"
check "and the tools kept before are still there" run "$site" "$work/kept1" 'tools_kept'

# The real lock: every program for every system, each one build's own address (none that
# is another file tomorrow) and a SHA-256 written out, one to a line as it is read.
lock=tools.lock.json
names="windows-x86_64/yt-dlp.exe windows-x86_64/deno.zip windows-x86_64/ffmpeg.zip macos-arm64/yt-dlp macos-arm64/deno.zip macos-arm64/ffmpeg.zip macos-arm64/ffprobe.zip linux-x86_64/yt-dlp linux-x86_64/deno.zip linux-x86_64/ffmpeg.tar.xz build/innosetup.exe"
check "tools.lock.json is JSON" node -e 'JSON.parse(require("fs").readFileSync("tools.lock.json", "utf8"))'
check "it names $(wc -w <<< "$names" | tr -d ' ') files, and nothing else" test "$(grep -c '"url"' "$lock")" = "$(wc -w <<< "$names" | tr -d ' ')"
for name in $names; do
    said="$(source scripts/tools-lock.sh; echo "$(lock_get "$name" version) $(lock_get "$name" url) $(lock_get "$name" sha256)")"
    check "$name: a version, an address of its own and a SHA-256" \
        bash -c '[[ "$1" =~ ^[A-Za-z0-9.-]+\ https://(github\.com|ffmpeg\.martin-riedl\.de)/[A-Za-z0-9./_-]+\ [0-9a-f]{64}$ ]] && ! grep -qi "latest" <<< "$1"' _ "$said"
done
check "nothing in the release scripts fetches a \"latest\" build" \
    not grep -Ein '^[^#]*(releases/latest/download|ffmpeg-release-essentials|choco install)' package.sh scripts/unix-tools.sh scripts/tools-lock.sh .github/workflows/release.yml

[ "$failed" = 0 ] && echo "all ok" || echo "$failed failed"
exit "$failed"

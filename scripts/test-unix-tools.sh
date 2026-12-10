#!/usr/bin/env bash
# scripts/unix-tools.sh's folder of kept tools (`unix_tools`, `unix_tools_fill`), run as
# the packaging scripts run it (set -euo pipefail) with nothing fetched and nothing of
# this computer's touched: what the tools' makers publish is made up under a folder
# thrown away, and curl, unzip and tar are stood in for. Then what the packaging
# scripts say of the same things (the zip's "._" files, the libraries the README names).
#   bash scripts/test-unix-tools.sh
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

sha() { if command -v sha256sum > /dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | awk '{ print $1 }'; }

# publish <folder>: what the makers have up, each file under the last part of its address
# (ffmpeg's Linux archive, whatever build it is, as ffmpeg-linux.tar.xz), with the hashes
# yt-dlp and Deno publish for theirs.
publish() {
    local site="$1" file
    mkdir -p "$site"
    for file in yt-dlp_linux yt-dlp_macos deno-x86_64-unknown-linux-gnu.zip deno-aarch64-apple-darwin.zip ffmpeg-linux.tar.xz ffmpeg.zip ffprobe.zip; do
        echo "this is $file" > "$site/$file"
    done
    echo "$(sha "$site/yt-dlp_linux")  yt-dlp_linux" > "$site/SHA2-256SUMS"
    echo "$(sha "$site/yt-dlp_macos")  yt-dlp_macos" >> "$site/SHA2-256SUMS"
    for file in deno-x86_64-unknown-linux-gnu.zip deno-aarch64-apple-darwin.zip; do
        echo "$(sha "$site/$file")  $file" > "$site/$file.sha256sum"
    done
}

# run <what is published> <where the tools are kept> <commands>: in a shell of its own,
# as the packaging scripts are set up, with a curl that takes from the folder published
# and an unzip and tar that unpack nothing real. FETCHED lists what curl was asked for.
# The ffmpeg builds the script names are, here, the made-up ones first published
# ($work/site), by their hashes; with REAL_PINS=1 they are left as the script has them.
run() {
    SITE="$1" NOOBIFY_TOOLS_CACHE="$2" FETCHED="$work/fetched" \
    PIN_LINUX="$(sha "$work/site/ffmpeg-linux.tar.xz")" PIN_FFMPEG="$(sha "$work/site/ffmpeg.zip")" PIN_FFPROBE="$(sha "$work/site/ffprobe.zip")" bash -c '
        set -euo pipefail
        unset NOOBIFY_TOOLS NOOBIFY_REFRESH_TOOLS
        curl() { # ... -o <file> <address>
            local out= address= file=
            while [ $# -gt 0 ]; do
                case "$1" in
                    -o) out="$2"; shift 2 ;;
                    --retry) shift 2 ;;
                    -*) shift ;;
                    *) address="$1"; shift ;;
                esac
            done
            echo "$address" >> "$FETCHED"
            file="${address##*/}"
            case "$file" in *-linux64-gpl.tar.xz) file=ffmpeg-linux.tar.xz ;; esac
            [ -f "$SITE/$file" ] || return 22
            cp "$SITE/$file" "$out"
        }
        unzip() { # -q -o <zip> -d <folder>: the program the zip is named for
            local name="${3##*/}"
            mkdir -p "$5"
            echo "${name%.zip}" > "$5/${name%.zip}"
        }
        tar() { # -xJf <archive> -C <folder>
            mkdir -p "$4/ffmpeg-linux64-gpl/bin"
            echo ffmpeg > "$4/ffmpeg-linux64-gpl/bin/ffmpeg"
            [ -n "${NO_FFPROBE:-}" ] || echo ffprobe > "$4/ffmpeg-linux64-gpl/bin/ffprobe"
            echo licence > "$4/ffmpeg-linux64-gpl/LICENSE.txt"
        }
        source scripts/unix-tools.sh
        if [ -z "${REAL_PINS:-}" ]; then
            ffmpeg_linux_sha256="$PIN_LINUX" ffmpeg_macos_sha256="$PIN_FFMPEG" ffprobe_macos_sha256="$PIN_FFPROBE"
        fi
        eval "$1"
    ' unix-tools "$3"
}

# run, with the ffmpeg builds and hashes just as the script has them.
run_real() { REAL_PINS=1 run "$@"; }

whole() { # whole <kept folder>: every tool is in it, ffprobe too, as noted
    local file
    for file in yt-dlp deno ffmpeg ffprobe ffmpeg-LICENSE.txt SHA256SUMS PINNED; do
        [ -s "$1/$file" ] || return 1
    done
    grep -q '  ffprobe$' "$1/SHA256SUMS" && [ -x "$1/ffprobe" ] && [ -x "$1/ffmpeg" ]
}

publish "$work/site"

# The builds of ffmpeg are named in the script itself, each with its hash: no "latest",
# and nothing asked of the site about which build or which hash.
# (-E and a plain "|": a Mac's sed has no "\|", and found none of them.)
pins="$(sed -En 's/^(ffmpeg_linux|ffmpeg_macos|ffprobe_macos)_(url|sha256)=//p' scripts/unix-tools.sh)"
check "the script names five things: two addresses, three hashes" test "$(wc -l <<< "$pins" | tr -d ' ')" = 5
check "each hash is a SHA-256 written out" test "$(grep -Ec '^[0-9a-f]{64}$' <<< "$pins")" = 3
check "each address is one build's own" test "$(grep -Ec '^https://(github\.com/yt-dlp/FFmpeg-Builds/releases/download/autobuild-[0-9-]+/ffmpeg-N-[0-9]+-g[0-9a-f]+-linux64-gpl\.tar\.xz|ffmpeg\.martin-riedl\.de/download/macos/arm64/[0-9]+_[0-9.]+)$' <<< "$pins")" = 2
check "no ffmpeg is fetched as \"latest\"" not grep -Eiq 'ffmpeg.*latest/|latest.*ffmpeg|redirect' <(grep -v '^ *#' scripts/unix-tools.sh)
check "yt-dlp and Deno are still checked by what their makers publish" \
    test "$(grep -Ec 'is not the one (yt-dlp|Deno) published' scripts/unix-tools.sh)" = 2

# Linux: ffmpeg is the build named, by its hash, and ffprobe comes with it.
check "linux: the tools are fetched, ffprobe among them" \
    test "$(run "$work/site" "$work/kept1" 'unix_tools linux-x86_64 > /dev/null; echo "$tools"')" = "$work/kept1/linux-x86_64"
check "linux: every tool is kept, with its hash" whole "$work/kept1/linux-x86_64"
check "linux: ffmpeg was fetched from the address the script names" \
    grep -qxF "$(sed -n 's/^ffmpeg_linux_url=//p' scripts/unix-tools.sh)" "$work/fetched"
check "linux: and no hash for it was asked of anyone" not grep -Eq 'checksums|ffmpeg.*sha256' "$work/fetched"
rm -f "$work/fetched"
check "linux: kept, nothing is fetched again" \
    test "$(run "$work/none" "$work/kept1" 'unix_tools linux-x86_64')" = "tools: $work/kept1/linux-x86_64, as kept"
check "(nothing was asked of curl)" not test -e "$work/fetched"
rm "$work/kept1/linux-x86_64/ffprobe"
check "linux: a folder kept from before ffprobe is filled again" \
    run "$work/site" "$work/kept1" 'unix_tools linux-x86_64 > /dev/null'
check "linux: and has ffprobe now" whole "$work/kept1/linux-x86_64"
echo "https://example.com/another-build 0000" > "$work/kept1/linux-x86_64/PINNED"
check "linux: a folder kept from another build of ffmpeg is not taken as kept" \
    not run "$work/none" "$work/kept1" 'unix_tools linux-x86_64' 2> /dev/null
check "linux: and is filled again with the one named" \
    run "$work/site" "$work/kept1" 'unix_tools linux-x86_64 > /dev/null'
check "linux: which it then notes" whole "$work/kept1/linux-x86_64"
rm "$work/kept1/linux-x86_64/PINNED"
check "linux: a folder kept from before builds were named is filled again" \
    not run "$work/none" "$work/kept1" 'unix_tools linux-x86_64' 2> /dev/null

# Not the build named (another file at its address): the packaging stops, nothing kept.
publish "$work/swapped"
echo "something else" > "$work/swapped/ffmpeg-linux.tar.xz"
check "linux: an ffmpeg that is not the build named stops it" \
    not run "$work/swapped" "$work/kept2" 'unix_tools linux-x86_64' 2> "$work/said"
check "linux: and it says why" grep -q "the ffmpeg fetched is not the build scripts/unix-tools.sh names" "$work/said"
check "linux: and nothing is kept of it" not test -e "$work/kept2/linux-x86_64"
check "linux: the hash written in the script is the one it goes by (a made-up ffmpeg is not that build)" \
    not run_real "$work/site" "$work/kept3" 'unix_tools linux-x86_64' 2> "$work/said"
check "linux: and it says so, with the hash written there" \
    grep -qF "not $(sed -n 's/^ffmpeg_linux_sha256=//p' scripts/unix-tools.sh))" "$work/said"
check "linux: an archive with no ffprobe in it stops it" \
    not run "$work/site" "$work/kept5" 'NO_FFPROBE=1 unix_tools linux-x86_64' 2> "$work/said"
check "linux: and it says why" grep -q "no ffprobe in what was downloaded" "$work/said"

# macOS: ffmpeg and ffprobe are each the build named, each by its own hash.
rm -f "$work/fetched"
check "macos: the tools are fetched, ffprobe among them" \
    run "$work/site" "$work/kept6" 'unix_tools macos-arm64 > /dev/null'
check "macos: every tool is kept, with its hash" whole "$work/kept6/macos-arm64"
at="$(sed -n 's/^ffmpeg_macos_url=//p' scripts/unix-tools.sh)"
check "macos: ffmpeg was fetched from the address the script names" grep -qxF "$at/ffmpeg.zip" "$work/fetched"
check "macos: and ffprobe" grep -qxF "$at/ffprobe.zip" "$work/fetched"
check "macos: and no hash for them was asked of anyone" not grep -Eq 'ffmpeg.*sha256|ffprobe.*sha256|redirect' "$work/fetched"
for name in ffmpeg ffprobe; do
    publish "$work/swapped-$name"
    echo "something else" > "$work/swapped-$name/$name.zip"
    check "macos: an $name that is not the build named stops it" \
        not run "$work/swapped-$name" "$work/kept7-$name" 'unix_tools macos-arm64' 2> "$work/said"
    check "macos: and it says why" grep -q "the $name fetched is not the build scripts/unix-tools.sh names" "$work/said"
    check "macos: and nothing is kept of it" not test -e "$work/kept7-$name/macos-arm64"
done
check "macos: the hashes written in the script are the ones it goes by" \
    not run_real "$work/site" "$work/kept8" 'unix_tools macos-arm64' 2> "$work/said"
check "macos: and it says so, with the hash written there" \
    grep -qF "not $(sed -n 's/^ffmpeg_macos_sha256=//p' scripts/unix-tools.sh))" "$work/said"

# What the packaging scripts do with them, read from the scripts (a Mac's ditto and a
# whole build are not run here).
check "package-macos.sh zips the app without \"._\" files" \
    grep -Eq '^ditto -c -k --keepParent --norsrc --noextattr "\$app" "\$zip"$' scripts/package-macos.sh
check "package-macos.sh has no ditto that would keep them" \
    not grep -Eq '^ditto -c -k --keepParent "\$app"' scripts/package-macos.sh
check "package-macos.sh looks in the zip for them" grep -Fq "'(^|/)\\._|^__MACOSX/'" scripts/package-macos.sh
names_ok() { ! grep -Eq '(^|/)\._|^__MACOSX/' <<< "$1"; }
check "(a zip as it should be has none)" names_ok "Noobify.app/Contents/MacOS/noobify
Noobify.app/Contents/Resources/tools/yt-dlp
Noobify.app/Contents/Resources/a._b"
check "(one zipped the old way has)" not names_ok "Noobify.app/Contents/MacOS/noobify
Noobify.app/Contents/MacOS/._noobify"
check "(or in a folder of their own)" not names_ok "__MACOSX/Noobify.app/._Contents"
for script in scripts/package-linux.sh scripts/package-macos.sh; do
    check "$script puts ffprobe in with the tools" grep -Eq '^    for (tool|name) in .*\bffprobe\b' "$script"
done
for library in libssl.so.3 libcrypto.so.3 libasound2; do
    check "the Linux README names $library" grep -q "$library" <(sed -n '/^cat > "\$folder\/README.txt" << README$/,/^README$/p' scripts/package-linux.sh)
done

[ "$failed" = 0 ] || { echo "$failed failed"; exit 1; }
echo "all ok"

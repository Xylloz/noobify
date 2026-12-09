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

# publish <folder>: what the makers have up, each file under the last part of its address,
# with the hashes they publish for them.
publish() {
    local site="$1" file
    mkdir -p "$site"
    for file in yt-dlp_linux yt-dlp_macos deno-x86_64-unknown-linux-gnu.zip deno-aarch64-apple-darwin.zip ffmpeg-master-latest-linux64-gpl.tar.xz ffmpeg.zip ffprobe.zip; do
        echo "this is $file" > "$site/$file"
    done
    echo "$(sha "$site/yt-dlp_linux")  yt-dlp_linux" > "$site/SHA2-256SUMS"
    echo "$(sha "$site/yt-dlp_macos")  yt-dlp_macos" >> "$site/SHA2-256SUMS"
    for file in deno-x86_64-unknown-linux-gnu.zip deno-aarch64-apple-darwin.zip; do
        echo "$(sha "$site/$file")  $file" > "$site/$file.sha256sum"
    done
    {
        echo "0000000000000000000000000000000000000000000000000000000000000000  ffmpeg-master-latest-win64-gpl.zip"
        echo "$(sha "$site/ffmpeg-master-latest-linux64-gpl.tar.xz")  ffmpeg-master-latest-linux64-gpl.tar.xz"
    } > "$site/checksums.sha256"
    for file in ffmpeg.zip ffprobe.zip; do
        echo "$(sha "$site/$file")  $file" > "$site/$file.sha256"
    done
}

# run <what is published> <where the tools are kept> <commands>: in a shell of its own,
# as the packaging scripts are set up, with a curl that takes from the folder published
# and an unzip and tar that unpack nothing real. FETCHED counts what curl was asked for.
run() {
    SITE="$1" NOOBIFY_TOOLS_CACHE="$2" FETCHED="$work/fetched" bash -c '
        set -euo pipefail
        unset NOOBIFY_TOOLS NOOBIFY_REFRESH_TOOLS
        curl() { # ... [-o <file>] [-w <what to say>] <address>
            local out= say= address=
            while [ $# -gt 0 ]; do
                case "$1" in
                    -o) out="$2"; shift 2 ;;
                    -w) say="$2"; shift 2 ;;
                    --retry) shift 2 ;;
                    -*) shift ;;
                    *) address="$1"; shift ;;
                esac
            done
            echo "$address" >> "$FETCHED"
            if [ -n "$say" ]; then # (where "latest" leads on to)
                printf %s "${LEADS_TO-https://ffmpeg.martin-riedl.de/download/macos/arm64/1795207104_9.1/${address##*/}}"
                return 0
            fi
            [ -f "$SITE/${address##*/}" ] || return 22
            cp "$SITE/${address##*/}" "$out"
        }
        unzip() { # -q -o <zip> -d <folder>: the program the zip is named for
            local name="${3##*/}"
            mkdir -p "$5"
            echo "${name%.zip}" > "$5/${name%.zip}"
        }
        tar() { # -xJf <archive> -C <folder>
            mkdir -p "$4/ffmpeg-master-latest-linux64-gpl/bin"
            echo ffmpeg > "$4/ffmpeg-master-latest-linux64-gpl/bin/ffmpeg"
            [ -n "${NO_FFPROBE:-}" ] || echo ffprobe > "$4/ffmpeg-master-latest-linux64-gpl/bin/ffprobe"
            echo licence > "$4/ffmpeg-master-latest-linux64-gpl/LICENSE.txt"
        }
        source scripts/unix-tools.sh
        eval "$1"
    ' unix-tools "$3"
}

whole() { # whole <kept folder>: every tool is in it, ffprobe too, as noted
    local file
    for file in yt-dlp deno ffmpeg ffprobe ffmpeg-LICENSE.txt SHA256SUMS; do
        [ -s "$1/$file" ] || return 1
    done
    grep -q '  ffprobe$' "$1/SHA256SUMS" && [ -x "$1/ffprobe" ] && [ -x "$1/ffmpeg" ]
}

publish "$work/site"

# Linux: ffmpeg is checked by the hash its makers publish, and ffprobe comes with it.
check "linux: the tools are fetched, ffprobe among them" \
    test "$(run "$work/site" "$work/kept1" 'unix_tools linux-x86_64 > /dev/null; echo "$tools"')" = "$work/kept1/linux-x86_64"
check "linux: every tool is kept, with its hash" whole "$work/kept1/linux-x86_64"
check "linux: ffmpeg's published hashes were asked for" grep -q '/checksums.sha256$' "$work/fetched"
rm -f "$work/fetched"
check "linux: kept, nothing is fetched again" \
    test "$(run "$work/none" "$work/kept1" 'unix_tools linux-x86_64')" = "tools: $work/kept1/linux-x86_64, as kept"
check "(nothing was asked of curl)" not test -e "$work/fetched"
rm "$work/kept1/linux-x86_64/ffprobe"
check "linux: a folder kept from before ffprobe is filled again" \
    run "$work/site" "$work/kept1" 'unix_tools linux-x86_64 > /dev/null'
check "linux: and has ffprobe now" whole "$work/kept1/linux-x86_64"

# Not the ffmpeg published (another file under its name): nothing is kept.
publish "$work/swapped"
echo "something else" > "$work/swapped/ffmpeg-master-latest-linux64-gpl.tar.xz"
check "linux: an ffmpeg that is not the one published stops it" \
    not run "$work/swapped" "$work/kept2" 'unix_tools linux-x86_64' 2> "$work/said"
check "linux: and it says why" grep -q "the ffmpeg fetched is not the one its makers published" "$work/said"
check "linux: and nothing is kept of it" not test -e "$work/kept2/linux-x86_64"
publish "$work/unlisted"
echo "0000000000000000000000000000000000000000000000000000000000000000  another.tar.xz" > "$work/unlisted/checksums.sha256"
check "linux: an ffmpeg its makers list no hash for stops it" \
    not run "$work/unlisted" "$work/kept3" 'unix_tools linux-x86_64' 2> "$work/said"
check "linux: and it says why" grep -q "not anything listed" "$work/said"
publish "$work/no-sums"
rm "$work/no-sums/checksums.sha256"
check "linux: no published hashes at all stops it" \
    not run "$work/no-sums" "$work/kept4" 'unix_tools linux-x86_64' 2> /dev/null
check "linux: an archive with no ffprobe in it stops it" \
    not run "$work/site" "$work/kept5" 'NO_FFPROBE=1 unix_tools linux-x86_64' 2> "$work/said"
check "linux: and it says why" grep -q "no ffprobe in what was downloaded" "$work/said"

# macOS: ffmpeg and ffprobe are each checked by the hash beside the build "latest" leads to.
rm -f "$work/fetched"
check "macos: the tools are fetched, ffprobe among them" \
    run "$work/site" "$work/kept6" 'unix_tools macos-arm64 > /dev/null'
check "macos: every tool is kept, with its hash" whole "$work/kept6/macos-arm64"
check "macos: ffmpeg's hash was asked for beside the build itself" \
    grep -qx 'https://ffmpeg.martin-riedl.de/download/macos/arm64/1795207104_9.1/ffmpeg.zip.sha256' "$work/fetched"
check "macos: and ffprobe's" \
    grep -qx 'https://ffmpeg.martin-riedl.de/download/macos/arm64/1795207104_9.1/ffprobe.zip.sha256' "$work/fetched"
for name in ffmpeg ffprobe; do
    publish "$work/swapped-$name"
    echo "something else" > "$work/swapped-$name/$name.zip"
    check "macos: an $name that is not the one published stops it" \
        not run "$work/swapped-$name" "$work/kept7-$name" 'unix_tools macos-arm64' 2> "$work/said"
    check "macos: and it says why" grep -q "the $name fetched is not the one its makers published" "$work/said"
    check "macos: and nothing is kept of it" not test -e "$work/kept7-$name/macos-arm64"
done
publish "$work/no-hash"
echo "no hash here" > "$work/no-hash/ffmpeg.zip.sha256"
check "macos: a hash file with no hash in it stops it" \
    not run "$work/no-hash" "$work/kept8" 'unix_tools macos-arm64' 2> /dev/null
check "macos: \"latest\" leading to another site stops it" \
    not run "$work/site" "$work/kept9" 'LEADS_TO=https://evil.example/download/macos/arm64/1/ffmpeg.zip unix_tools macos-arm64' 2> "$work/said"
check "macos: and it says why" grep -q "which is not one of its builds" "$work/said"
check "macos: \"latest\" leading nowhere stops it" \
    not run "$work/site" "$work/kept10" 'LEADS_TO= unix_tools macos-arm64' 2> /dev/null
check "macos: \"latest\" leading to another file stops it" \
    not run "$work/site" "$work/kept11" 'LEADS_TO=https://ffmpeg.martin-riedl.de/download/macos/arm64/1/other.zip unix_tools macos-arm64' 2> /dev/null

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

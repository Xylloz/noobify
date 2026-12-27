#!/usr/bin/env bash
# scripts/unix-tools.sh's folder of kept tools (`unix_tools`, `unix_tools_fill`), run as
# the packaging scripts run it (set -euo pipefail) with nothing fetched and nothing of
# this computer's touched: what the tools' makers publish is made up under a folder
# thrown away, and curl, unzip and tar are stood in for. Then what the packaging
# scripts say of the same things (the zip's "._" files, the libraries the README names),
# and that check.sh stops at a warning in any build it makes.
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
# in tools.lock.json.
publish() {
    local site="$1" address
    mkdir -p "$site"
    for address in $(addresses); do echo "this is ${address##*/}" > "$site/${address##*/}"; done
}

# The addresses tools.lock.json has for macOS and Linux.
addresses() { grep -E '"(macos|linux)-' tools.lock.json | sed -E 's/.*"url": "([^"]+)".*/\1/'; }

# pinned <folder>: tools.lock.json, with the hashes of what is in the folder for its own.
pinned() {
    local line address file
    while IFS= read -r line; do
        address="$(sed -E 's/.*"url": "([^"]+)".*/\1/' <<< "$line")"
        file="$1/${address##*/}"
        if [ -f "$file" ]; then sed -E "s/[0-9a-f]{64}/$(sha "$file")/" <<< "$line"; else echo "$line"; fi
    done < tools.lock.json
}

# run <what is published> <where the tools are kept> <commands>: in a shell of its own,
# as the packaging scripts are set up, with a curl that takes from the folder published
# and an unzip and tar that unpack nothing real. FETCHED lists what curl was asked for.
# The lock's hashes are, here, those of the made-up files first published ($work/site);
# with REAL_PINS=1 they are left as they are written.
run() {
    local lock="$work/lock.json"
    [ -z "${REAL_PINS:-}" ] || lock=tools.lock.json
    SITE="$1" NOOBIFY_TOOLS_CACHE="$2" FETCHED="$work/fetched" NOOBIFY_TOOLS_LOCK="${LOCK:-$lock}" bash -c '
        set -euo pipefail
        unset NOOBIFY_TOOLS NOOBIFY_REFRESH_TOOLS
        curl() { # ... -o <file> <address>
            local out= address=
            while [ $# -gt 0 ]; do
                case "$1" in
                    -o) out="$2"; shift 2 ;;
                    --retry | --proto) shift 2 ;;
                    -*) shift ;;
                    *) address="$1"; shift ;;
                esac
            done
            echo "$address" >> "$FETCHED"
            [ -f "$SITE/${address##*/}" ] || return 22
            cp "$SITE/${address##*/}" "$out"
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
        eval "$1"
    ' unix-tools "$3"
}

# run, with the hashes just as the lock has them.
run_real() { REAL_PINS=1 run "$@"; }

whole() { # whole <kept folder>: every tool is in it, ffprobe too, as noted
    local file
    for file in yt-dlp deno ffmpeg ffprobe ffmpeg-LICENSE.txt SHA256SUMS PINNED; do
        [ -s "$1/$file" ] || return 1
    done
    grep -q '  ffprobe$' "$1/SHA256SUMS" && [ -x "$1/ffprobe" ] && [ -x "$1/ffmpeg" ]
}

publish "$work/site"
pinned "$work/site" > "$work/lock.json"
check "(the made-up lock has the made-up hashes)" test "$(diff tools.lock.json "$work/lock.json" | grep -c '^>')" = "$(addresses | wc -l | tr -d ' ')"
check "the script names no build and no hash itself: the lock does" \
    not grep -Eiq 'latest/|redirect|[0-9a-f]{64}|https://github\.com/[^ ]*/releases/download' <(grep -v '^ *#' scripts/unix-tools.sh)

at() { sed -nE "s|^ *\"$1\": .*\"url\": \"([^\"]+)\".*|\\1|p" tools.lock.json; }
want() { sed -nE "s|^ *\"$1\": .*\"sha256\": \"([0-9a-f]+)\".*|\\1|p" tools.lock.json; }

# Linux: ffmpeg is the build named, by its hash, and ffprobe comes with it.
check "linux: the tools are fetched, ffprobe among them" \
    test "$(run "$work/site" "$work/kept1" 'unix_tools linux-x86_64 > /dev/null; echo "$tools"')" = "$work/kept1/linux-x86_64"
check "linux: every tool is kept, with its hash" whole "$work/kept1/linux-x86_64"
check "linux: ffmpeg was fetched from the address the lock names" \
    grep -qxF "$(at linux-x86_64/ffmpeg.tar.xz)" "$work/fetched"
check "linux: and no hash for it was asked of anyone" not grep -Eiq 'checksums|sha256|sha2-256' "$work/fetched"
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
echo "something else" > "$work/swapped/$(basename "$(at linux-x86_64/ffmpeg.tar.xz)")"
for name in yt-dlp deno.zip; do
    publish "$work/swapped-$name"
    echo "something else" > "$work/swapped-$name/$(basename "$(at "linux-x86_64/$name")")"
    check "linux: a $name that is not the build named stops it" \
        not run "$work/swapped-$name" "$work/kept9-$name" 'unix_tools linux-x86_64' 2> "$work/said"
    check "linux: and it says why" grep -q "$name fetched is not the build tools.lock.json names" "$work/said"
    check "linux: and nothing is kept of it" not test -e "$work/kept9-$name/linux-x86_64"
done
check "linux: an ffmpeg that is not the build named stops it" \
    not run "$work/swapped" "$work/kept2" 'unix_tools linux-x86_64' 2> "$work/said"
check "linux: and it says why" grep -q "ffmpeg.tar.xz fetched is not the build tools.lock.json names" "$work/said"
check "linux: and nothing is kept of it" not test -e "$work/kept2/linux-x86_64"
check "linux: the hash written in the lock is the one it goes by (a made-up ffmpeg is not that build)" \
    not run_real "$work/site" "$work/kept3" 'unix_tools linux-x86_64' 2> "$work/said"
check "linux: and it says so, with the hash written there" \
    grep -qF "not $(want linux-x86_64/yt-dlp))" "$work/said"
check "linux: an archive with no ffprobe in it stops it" \
    not run "$work/site" "$work/kept5" 'NO_FFPROBE=1 unix_tools linux-x86_64' 2> "$work/said"
check "linux: and it says why" grep -q "no ffprobe in what was downloaded" "$work/said"

# macOS: ffmpeg and ffprobe are each the build named, each by its own hash.
rm -f "$work/fetched"
check "macos: the tools are fetched, ffprobe among them" \
    run "$work/site" "$work/kept6" 'unix_tools macos-arm64 > /dev/null'
check "macos: every tool is kept, with its hash" whole "$work/kept6/macos-arm64"
check "macos: ffmpeg was fetched from the address the lock names" grep -qxF "$(at macos-arm64/ffmpeg.zip)" "$work/fetched"
check "macos: and ffprobe" grep -qxF "$(at macos-arm64/ffprobe.zip)" "$work/fetched"
check "macos: and no hash for them was asked of anyone" not grep -Eiq 'sha256|sha2-256|redirect' "$work/fetched"
for name in ffmpeg ffprobe; do
    publish "$work/swapped-$name"
    echo "something else" > "$work/swapped-$name/$name.zip"
    check "macos: an $name that is not the build named stops it" \
        not run "$work/swapped-$name" "$work/kept7-$name" 'unix_tools macos-arm64' 2> "$work/said"
    check "macos: and it says why" grep -q "$name.zip fetched is not the build tools.lock.json names" "$work/said"
    check "macos: and nothing is kept of it" not test -e "$work/kept7-$name/macos-arm64"
done
check "macos: the hashes written in the lock are the ones it goes by" \
    not run_real "$work/site" "$work/kept8" 'unix_tools macos-arm64' 2> "$work/said"
check "macos: and it says so, with the hash written there" \
    grep -qF "not $(want macos-arm64/yt-dlp))" "$work/said"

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

# check.sh as it is, in a folder where cargo, node, npx, python and timeout (which a Mac
# has none of) are stood in for: cargo
# gives a warning in the build named by WARN ("test", "check" or "build").
mkdir -p "$work/repo/relay" "$work/repo/scripts" "$work/bin"
cp check.sh Cargo.toml "$work/repo"
for script in release.sh scripts/test-package-tools.sh scripts/test-unix-tools.sh; do
    printf '#!/usr/bin/env bash\necho "ok   stood in for"\n' > "$work/repo/$script"
    chmod +x "$work/repo/$script"
done
for tool in node npx python3 timeout; do cp "$work/repo/release.sh" "$work/bin/$tool"; done
cat > "$work/bin/cargo" << 'EOF_CARGO'
#!/usr/bin/env bash
[ "$1" != "${WARN:-}" ] || echo "src/search.rs:12:9: warning: unused variable: \`n\`" >&2
[ "$1" != test ] || echo "test result: ok. 3 passed; 0 failed"
EOF_CARGO
cp "$work/bin/cargo" "$work/bin/cargo.exe"
chmod +x "$work/bin/"*
checked() { PATH="$work/bin:$PATH" WARN="$1" NOOBIFY_SKIP_E2E= bash "$work/repo/check.sh" > "$work/checked" 2>&1; }
check "check.sh passes when no build has a warning" checked none
for build in check test build; do
    check "check.sh stops at a warning in cargo $build" not checked "$build"
    check "and says which" grep -q "search.rs:12:9: warning" "$work/checked"
done

[ "$failed" = 0 ] || { echo "$failed failed"; exit 1; }
echo "all ok"

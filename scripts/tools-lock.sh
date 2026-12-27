# The programs noobify comes with, and what makes its setup program, by the one build of
# each named in tools.lock.json with its SHA-256: never "latest", which is another file
# from one day to the next, and never what a site says its own file hashes to today.
# Read in (`source`) by package.sh and scripts/unix-tools.sh, or run by itself:
#
#   bash scripts/tools-lock.sh <name in tools.lock.json> <file>   fetches one, checked
#
# A file that does not hash to what is written there stops whatever wanted it. To move to
# a newer build, change its address, version and hash together (sha256sum of the file as
# downloaded, held against what its maker publishes). One entry to a line: it is read
# here line by line, with nothing but awk.

tools_lock="${NOOBIFY_TOOLS_LOCK:-$(dirname "${BASH_SOURCE[0]}")/../tools.lock.json}"

tools_die() { echo "tools: $*" >&2; exit 1; }

# sha256 <file...>: as sha256sum prints it, on a Mac too (which has shasum instead).
sha256() {
    if command -v sha256sum > /dev/null; then sha256sum "$@"; else shasum -a 256 "$@"; fi
}

# lock_get <name> <url | sha256 | version>: what the lock says, or nothing.
lock_get() {
    tr -d '\r' < "$tools_lock" | awk -v name="\"$1\":" -v field="\"$2\":" '
        $1 == name { for (i = 2; i < NF; i++) if ($i == field) { said = $(i + 1); gsub(/[",]/, "", said); print said } }'
}

# lock_noted <platform>: every build named for it, as noted in the folder its tools are
# kept in (PINNED): a folder filled by another lock is filled again.
lock_noted() {
    tr -d '\r' < "$tools_lock" | awk -v from="\"$1/" 'index($1, from) == 1'
}

# lock_fetch <file> <name>: that very build, or nothing goes on.
lock_fetch() {
    local url want have
    url="$(lock_get "$2" url)"
    want="$(lock_get "$2" sha256)"
    case "$url" in https://*) ;; *) tools_die "tools.lock.json names no $2" ;; esac
    [ "${#want}" = 64 ] || tools_die "tools.lock.json has no SHA-256 for $2"
    curl -fsSL --proto '=https' --retry 3 -o "$1" "$url" || tools_die "couldn't fetch $url"
    have="$(sha256 "$1" | awk '{ print $1 }')"
    if [ "$want" != "$have" ]; then
        rm -f "$1"
        tools_die "the $2 fetched is not the build tools.lock.json names (it hashes to $have, not $want)"
    fi
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
    set -euo pipefail
    [ "$#" = 2 ] || tools_die "give a name in tools.lock.json and the file to fetch it to"
    lock_fetch "$2" "$1"
fi

#!/bin/bash
# demo_take.sh: one filmed run of noobify on Linux, for the home page's video demos
# (site/tools/demo_clips.py encodes what it writes), in a display and a profile of its
# own, both gone when it ends.
#
#   demo_take.sh <noobify> <frames dir> <theme> <fps> <seconds> <wait> [--sealed] -- <noobify switches…>
#
# <noobify> is a build with `--features dev` (its switches are heard by no other build).
# <theme> is noobify's theme by number (0 Desktop, 1 Dark, 2 Midnight, 3 Light, 4 Ember,
# 5 Skyline, 6 Clear, 7 Dusk, 8 Sakura, 9 Moss, 10 Nord). The run is `--bench --record`:
# its window is on a virtual screen (Xvfb, a display nobody else uses) and noobify writes
# each frame it draws, at <fps> for <seconds>, from <wait> seconds in, with the second
# each was drawn at (see src/record.rs). What follows `--` is passed on, e.g.
#   -- --demo --video <id> "<title>" "<artist>" --now --size 1280x720 --clicks '…'
# The profile is new each time, in a folder only this user can open: an invented name,
# the tour seen, Theater and videos on; no account, nothing signed in. It makes no
# sound (ALSA's null device) and has a D-Bus session of its own. `--sealed` also takes
# the network away (a namespace with none), for runs that need nothing online.
set -euo pipefail
[ $# -ge 7 ] || { sed -n 2,19p "$0"; exit 2; }
exe=$(realpath "$1"); frames=$(realpath -m "$2"); theme=$3; fps=$4; secs=$5; wait=$6; shift 6
sealed=""
if [ "${1:-}" = "--sealed" ]; then sealed=1; shift; fi
[ "${1:-}" = "--" ] && shift

work=$(mktemp -d /tmp/noobify-take-XXXXXX)
chmod 700 "$work"
xvfb=""
cleanup() {
  [ -n "$xvfb" ] && kill "$xvfb" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

# A display nobody has: the first free one from :140.
d=140
while [ -e /tmp/.X11-unix/X$d ] || [ -e /tmp/.X$d-lock ]; do d=$((d + 1)); done
Xvfb :$d -screen 0 1920x1080x24 -nolisten tcp > "$work/xvfb.log" 2>&1 &
xvfb=$!
for _ in $(seq 50); do [ -e /tmp/.X11-unix/X$d ] && break; sleep 0.1; done

mkdir -p "$work/home" "$work/config/noobify" "$work/data" "$work/cache" "$work/runtime"
chmod 700 "$work/runtime"
cat > "$work/config/noobify/config.json" <<EOF
{"profile_name": "rae", "tour_seen": true, "viz_wide": true, "volume": 0.0, "theater": true, "video": true}
EOF
printf 'pcm.!default { type null }\nctl.!default { type null }\n' > "$work/asound.conf"
rm -rf "$frames"
mkdir -p "$(dirname "$frames")"

net=()
[ -n "$sealed" ] && net=(unshare -rn)
cd "$work"
timeout $(( ${secs%.*} + ${wait%.*} + 240 )) env -i PATH=/usr/bin:/bin DISPLAY=:$d \
  HOME="$work/home" XDG_CONFIG_HOME="$work/config" XDG_DATA_HOME="$work/data" XDG_CACHE_HOME="$work/cache" \
  XDG_RUNTIME_DIR="$work/runtime" ALSA_CONFIG_PATH="$work/asound.conf" \
  "${net[@]}" nice -n 10 dbus-run-session -- "$exe" --bench --theme "$theme" --record "$frames" "$fps" "$secs" "$wait" "$@" \
  > "$work/run.log" 2>&1 || { tail -20 "$work/run.log" >&2; exit 1; }
n=$(grep -c . "$frames/times.txt" || true)
echo "$frames: $n frames"

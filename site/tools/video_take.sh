#!/bin/bash
# video_take.sh <name> <theme> <size> <pixels> <clicks> <presses> [--net]: the music video
# clip, Theater mode, one run (24 fps, 32 s) in a fresh copy of seedv. Home shows its
# kept copy and asks nothing online (--home-kept). The hour of YouTube checks starts
# with 40 of 60 spent, so nothing but the song playing may check (the rest stop at 20
# left), and its 40 background downloads begun (none start during the run).
# Sealed unless --net is given. CLIPS_DATA names the folder holding run.sh (one offscreen
# run of the dev build in a fresh temp profile, deleted after) and seedv (the demo profile).
HERE=$(cd "$(dirname "$0")" && pwd)
cd "${CLIPS_DATA:?set CLIPS_DATA to the folder holding run.sh and seedv}" || exit 1
name=$1; theme=$2; size=$3; px=$4; clicks=$5; presses=$6; net=$7
rm -rf seedt; cp -r seedv seedt
now=$(date +%s)
python3 - <<EOF
import json, os
P='seedt/Roaming/noobify'
# 40 of the hour's 60 checks spent: only the song playing may check (the rest stop at 20 left).
json.dump({'hold':0,'songs':[],'times':[$now-900+i for i in range(40)]},open(P+'/youtube-checks.json','w'))
# The hour's 40 background downloads begun: none during the run (they'd fetch liked songs).
json.dump({'hold':0,'times':[$now-600+i for i in range(40)]},open(P+'/youtube-downloads.json','w'))
c=json.load(open(P+'/config.json')); c['theater']=True; c['video']=True
json.dump(c,open(P+'/config.json','w'),indent=1)
# The saved songs' audio as if matched by this noobify's matcher (m2): none is searched again.
bank=set(os.listdir(P+'/songbank'))
for t in json.load(open(P+'/youtube.json')):
    k='dz-'+t['uri'].split(':')[-1]
    if t['uri'].startswith('deezer:') and k+'.ok' in bank:
        names=[c[0] for c in t.get('credits') or []][:3]
        artist=', '.join(names) if names else t['artists']
        open(f'{P}/songbank/{k}.q','w',encoding='utf-8').write(f"m2 {artist} - {t['name']}")
EOF
if [ -n "$net" ]; then echo "$(date -Is) youtube noobify --net run $name (video clip, Theater; every ask traced as 'youtube ask: <kind>')" >> "$HERE/clips12-network.log"; fi
PROFILE=$PWD/seedt LIMIT=150 bash run.sh $name $net --home-kept --trace --size $size --pixels $px --theme $theme --record @RUNS@ 24 32 7 \
  --clicks "$clicks" --presses "$presses" \
  --speed '@RUNS@\speed.json' "Queue=-;Liked Songs=liked:2000;a=-;Song=sound;Its video=+video;b=-;c=-"
rm -rf seedt
python3 -c "import json;[print(s) for s in json.load(open('runs/$name/speed.json'))]" 2>/dev/null
grep -a "youtube ask:\|sealed, not asking\|limits: asking\|youtube asks:\|refus\|not a bot" runs/$name/trace.log | head -80

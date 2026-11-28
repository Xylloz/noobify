#!/bin/bash
# video_encode.sh <run> <name e.g. video-dark> <light|dark> <end s>: the Theater music video
# clip from a run's frames, desktop (1024x576) and phone (736x414). The wait for the
# video (from Now Playing opening until just before it shows) plays 4x fast, marked so;
# the rest is real time. The caption is the run's own number (its speed.json), shown
# as the video arrives.
set -e
# CLIPS_DATA: the folder the runs are in (runs/<run>), as video_take.sh leaves them.
D=${CLIPS_DATA:?set CLIPS_DATA to the folder holding runs/}
HERE=$(cd "$(dirname "$0")" && pwd)
run=$D/runs/$1; name=$2; tone=$3; END=$4; out=$D/clips; mkdir -p $out
WORDS="Its video=First play of this song: its official video, found and lined up"
# Seconds of the run: A the wait's start (the song just started), V the video on screen.
read A V < <(python3 -c "
import json
s={x['label']:x for x in json.load(open('$run/speed.json'))}
print(5.6, round(s['Its video']['input_s']+s['Its video']['shown_ms']/1000,3))")
B=$(python3 -c "print(round(max($A, $V-0.6),3))")
FAST=$(python3 -c "print(round(($B-$A)/4,3))")
CAP=$(python3 -c "print(round($A+$FAST+($V-$B),3))")
echo "wait $A..$B fast ($FAST s), video at $V run s = $CAP clip s"
for variant in "1024 576 1024 " "736 414 860 -m"; do
  set -- $variant; W=$1; H=$2; CW=$3; suf=$4
  cap=$run/cap-$W; rm -rf $cap
  python.exe "$(wslpath -w $HERE/speed_captions.py)" "$(wslpath -w $run/speed.json)" "$(wslpath -w $cap)" $(( W * 1024 / CW )) $tone "$WORDS" > /dev/null
  python.exe "$(wslpath -w $HERE/badge.py)" "$(wslpath -w $cap/fast.png)" $(( W * 1024 / CW )) $tone "4× speed while it looks"
  png=$(ls $cap/[0-9]*.png | head -1)
  f="[0]split=3[a][b][c];[a]trim=0:$A,setpts=PTS-STARTPTS[a1];[b]trim=$A:$B,setpts=(PTS-STARTPTS)/4[b1];[c]trim=$B:$END,setpts=PTS-STARTPTS[c1];[a1][b1][c1]concat=n=3,fps=24,scale=$W:$H:flags=lanczos[v0]"
  f="$f;[v0][1]overlay=x=W-w-$((W*3/100)):y=$((H*3/100)):enable='between(t,$A,$A+$FAST)'[v1]"
  f="$f;[v1][2]overlay=x=(W-w)/2:y=H-h-$((H*13/100)):enable='between(t,$CAP,$CAP+4.0)'[v]"
  common=(-v error -y -framerate 24 -i "$run/%05d.png" -i $cap/fast.png -i $png -filter_complex "$f" -map "[v]")
  ffmpeg "${common[@]}" -c:v libx264 -preset slow -crf 24 -pix_fmt yuv420p -movflags +faststart $out/$name$suf.mp4
  ffmpeg "${common[@]}" -c:v libvpx-vp9 -b:v 0 -crf 38 -row-mt 1 -pix_fmt yuv420p $out/$name$suf.webm
  ffmpeg -v error -y -ss $(python3 -c "print(round($CAP+2.5,2))") -i $out/$name$suf.mp4 -frames:v 1 $out/$name$suf.png
done
ls -la $out | grep $name

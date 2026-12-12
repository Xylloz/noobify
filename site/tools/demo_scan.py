# demo_scan.py: finds the stretches of a music video worth filming noobify playing, from
# the video itself, before anything is filmed.
#
#   python3 site/tools/demo_scan.py <video> <out dir> [--len 5.5] [--top 8] [--name label]
#
# <video> is any file ffmpeg reads (a local copy of the official upload). One pass reads
# every frame, small, and notes for each: its colour (saturation), its contrast (the
# spread of its light), how dark it is, how sharp (ffmpeg's blurdetect), how much it
# changed from the frame before (scdet's score, a cut over 10). Every stretch `--len`
# seconds long, a quarter second apart, is then scored for colour and contrast, and
# left out if any of it is near black, blurred, or flashes: more than three big swings
# of light in any one second (WCAG 2.3.1's line), or a cut every half second.
# A stretch that opens just after a cut and ends just before one loops cleanly (the
# page's clip restarts on a cut of the video's own) and gains for it.
#
# Writes to <out dir>: <label>-frames.tsv (what was read, a frame to a line),
# <label>-ranked.json (the best stretches, best first, none overlapping) and
# <label>-sheet.png: a contact sheet, a row for each of the best, six frames across it,
# for choosing by eye. Needs ffmpeg and Pillow.
import argparse, json, re, subprocess, sys
from pathlib import Path
from PIL import Image, ImageDraw

FPS_NOTE = 'r_frame_rate'
HIDDEN = getattr(subprocess, 'CREATE_NO_WINDOW', 0)


def probe(video):
    out = subprocess.run(['ffprobe', '-v', 'error', '-select_streams', 'v:0', '-show_entries', f'stream={FPS_NOTE}:format=duration', '-of', 'json', str(video)],
                         capture_output=True, text=True, check=True, stdin=subprocess.DEVNULL, creationflags=HIDDEN).stdout
    j = json.loads(out)
    n, d = j['streams'][0][FPS_NOTE].split('/')
    return float(n) / float(d), float(j['format']['duration'])


def read_frames(video, tsv):
    """Every frame's numbers, from one pass of ffmpeg over a small copy."""
    meta = tsv.with_suffix('.meta.txt')
    chain = 'scale=320:-2,signalstats,blurdetect=block_width=32:block_height=32,scdet=threshold=10,metadata=print:file=' + str(meta).replace(':', r'\:')
    subprocess.run(['nice', '-n', '10', 'ffmpeg', '-v', 'error', '-y', '-threads', '4', '-i', str(video), '-an', '-vf', chain, '-f', 'null', '-'],
                   check=True, stdin=subprocess.DEVNULL, creationflags=HIDDEN)
    frames, cur = [], None
    for line in meta.read_text().splitlines():
        m = re.match(r'frame:\s*\d+\s+pts:\s*\S+\s+pts_time:([\d.]+)', line)
        if m:
            cur = {'t': float(m.group(1))}
            frames.append(cur)
            continue
        m = re.match(r'lavfi\.(\S+)=(\S+)', line)
        if m and cur is not None:
            try:
                cur[m.group(1)] = float(m.group(2))
            except ValueError:
                pass
    meta.unlink()
    rows = []
    for f in frames:
        rows.append({
            't': f['t'],
            'sat': f.get('signalstats.SATAVG', 0.0),
            'luma': f.get('signalstats.YAVG', 0.0),
            'spread': f.get('signalstats.YHIGH', 0.0) - f.get('signalstats.YLOW', 0.0),
            'blur': f.get('blur', 0.0),
            'change': f.get('scd.score', 0.0),
        })
    with open(tsv, 'w') as out:
        out.write('t\tsat\tluma\tspread\tblur\tchange\n')
        for r in rows:
            out.write('\t'.join(f'{r[k]:.3f}' for k in ('t', 'sat', 'luma', 'spread', 'blur', 'change')) + '\n')
    return rows


def flashes_per_second(rows):
    """The most big swings of light in any one second: a swing is the mean light moving
    by more than a tenth of its range one way and then back (a flash is a pair)."""
    swings = []
    for a, b in zip(rows, rows[1:]):
        d = b['luma'] - a['luma']
        if abs(d) >= 25.5:
            swings.append((b['t'], 1 if d > 0 else -1))
    most = 0
    for i, (t, _) in enumerate(swings):
        within = [s for s in swings[i:] if s[0] - t < 1.0]
        turns = sum(1 for x, y in zip(within, within[1:]) if x[1] != y[1])
        most = max(most, (turns + 1) // 2)
    return most


def score(rows, cuts, start, length):
    w = [r for r in rows if start <= r['t'] < start + length]
    if len(w) < 10:
        return None
    why = []
    if min(r['luma'] for r in w) < 24:
        why.append('near black')
    sharp = sorted(r['blur'] for r in w)
    if sharp[int(len(sharp) * 0.8)] > 9:
        why.append('blurred')
    fl = flashes_per_second(w)
    if fl > 3:
        why.append(f'{fl} flashes a second')
    inside = [c for c in cuts if start + 0.15 < c < start + length - 0.15]
    if len(inside) > length * 2:
        why.append(f'{len(inside)} cuts')
    sat = sum(r['sat'] for r in w) / len(w)
    spread = sum(r['spread'] for r in w) / len(w)
    value = sat * (0.5 + spread / 255)
    opens = any(0 <= start - c < 0.25 for c in cuts)
    ends = any(0 <= c - (start + length) < 0.25 for c in cuts)
    value *= 1 + 0.15 * opens + 0.15 * ends
    return {'start': round(start, 2), 'end': round(start + length, 2), 'score': round(value, 2), 'sat': round(sat, 1), 'spread': round(spread, 1),
            'cuts_inside': len(inside), 'flashes_per_s': fl, 'opens_on_cut': opens, 'ends_on_cut': ends, 'out': why}


def sheet(video, picks, path, length):
    """Six frames across each pick, a row each, its start written beside it."""
    tw, th, label = 256, 144, 120
    img = Image.new('RGB', (label + tw * 6, th * len(picks)), (16, 16, 20))
    draw = ImageDraw.Draw(img)
    tmp = path.with_suffix('.tmp.png')
    for row, p in enumerate(picks):
        draw.text((8, row * th + 8), f"#{row + 1}\n{p['start']:.2f}s\n-{p['end']:.2f}s\nscore {p['score']}\ncuts {p['cuts_inside']}\nflash/s {p['flashes_per_s']}", fill=(230, 230, 235))
        for i in range(6):
            at = p['start'] + length * (i + 0.5) / 6
            subprocess.run(['ffmpeg', '-v', 'error', '-y', '-ss', f'{at:.3f}', '-i', str(video), '-frames:v', '1', '-vf', f'scale={tw}:{th}:force_original_aspect_ratio=decrease,pad={tw}:{th}:(ow-iw)/2:(oh-ih)/2', str(tmp)],
                           check=True, stdin=subprocess.DEVNULL, creationflags=HIDDEN)
            with Image.open(tmp) as f:
                img.paste(f.convert('RGB'), (label + i * tw, row * th))
    tmp.unlink(missing_ok=True)
    img.save(path)


def main():
    p = argparse.ArgumentParser(description='Ranks the stretches of a music video for a looping clip.')
    p.add_argument('video')
    p.add_argument('out')
    p.add_argument('--len', type=float, default=5.5)
    p.add_argument('--top', type=int, default=8)
    p.add_argument('--name', help='label for the files written (the video file\'s name by default)')
    a = p.parse_args()
    video, out = Path(a.video), Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    name = a.name or video.stem
    fps, dur = probe(video)
    rows = read_frames(video, out / f'{name}-frames.tsv')
    cuts = [r['t'] for r in rows if r['change'] >= 10]
    print(f'{name}: {dur:.1f} s at {fps:.2f} fps, {len(rows)} frames read, {len(cuts)} cuts')
    scored, start = [], 1.0
    # (Not the first second, nor the last ten: titles and credits.)
    while start + a.len < dur - 10:
        s = score(rows, cuts, start, a.len)
        if s:
            scored.append(s)
        start += 0.25
    good = sorted((s for s in scored if not s['out']), key=lambda s: -s['score'])
    picks = []
    for s in good:
        if all(abs(s['start'] - q['start']) >= a.len for q in picks):
            picks.append(s)
        if len(picks) == a.top:
            break
    refused = {}
    for s in scored:
        for why in s['out']:
            refused[why.split(' ', 1)[-1] if why[0].isdigit() else why] = refused.get(why.split(' ', 1)[-1] if why[0].isdigit() else why, 0) + 1
    (out / f'{name}-ranked.json').write_text(json.dumps({'video': video.name, 'duration': dur, 'fps': fps, 'length': a.len, 'cuts': cuts, 'refused': refused, 'picks': picks}, indent=1))
    for i, s in enumerate(picks):
        print(f"  #{i + 1} {s['start']:7.2f}-{s['end']:7.2f}  score {s['score']:6.1f}  sat {s['sat']:5.1f}  spread {s['spread']:5.1f}  cuts {s['cuts_inside']}  flashes/s {s['flashes_per_s']}  {'opens on a cut ' if s['opens_on_cut'] else ''}{'ends on a cut' if s['ends_on_cut'] else ''}")
    print(f'  left out (stretches): {refused}')
    if picks:
        sheet(video, picks, out / f'{name}-sheet.png', a.len)
    return 0 if picks else 1


if __name__ == '__main__':
    sys.exit(main())

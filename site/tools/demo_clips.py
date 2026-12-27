# demo_clips.py: the home page's three video demos (Spotlight 1's tabs), encoded from
# recordings of noobify's own window playing a music video in Video or Theater mode.
#
#   python3 site/tools/demo_clips.py --rec NAME=<recording> [--rec NAME=...] [--frames <dir>]
#                                    [--out site/public/demos] [--list]
#
# A recording is either any video file ffmpeg reads (an app run filmed on this computer
# or another one: noobify's window and nothing else, or `crop` below says what to keep),
# or a folder of frames written by noobify's own `--record` (00000.png… and times.txt,
# see src/record.rs), put together at the second each frame was drawn.
#
# Each demo is cut from its recording at `in` for `secs` seconds. The loop restarts on
# a cut of the video's own when `fade` is 0; otherwise the last `fade` seconds run on
# into the first, a crossfade, so the restart is not a jump. From that, per NAME:
#   NAME.webm  VP9, the desktop's          NAME-m.webm  VP9, a phone's, smaller
#   NAME.mp4   H.264, for browsers without VP9 (and NAME-m.mp4)
#   NAME.avif, NAME.webp (and -m): the poster, the clip's own first frame, so the
#              page's still gives way to its film without a jump.
# Every file must come in under MOST bytes (600 KB); the run fails otherwise. `--frames` writes
# each clip's first, middle and last frames, full size, as PNG, to look at.
#
# Needs ffmpeg (libx264, libvpx-vp9, libaom-av1) and Pillow. Encodes run under nice with
# four threads: the build machine is shared.
import argparse, json, shutil, subprocess, sys, tempfile
from pathlib import Path
from PIL import Image

SITE = Path(__file__).resolve().parent.parent / 'public'
MOST = 600_000

# Each demo: what it shows (for the record, never shown), the recording's second it
# starts at, how long, the crossfade, the crop of the recording (w:h:x:y, or None for
# all of it), the desktop's and the phone's sizes, the frame rate, and how closely
# x264 and VP9 keep it (lower is closer and larger: what moves costs).
DEMOS = {
    'theater-midnight': {
        # Source 149.48-154.98 s of the video: a biker's wheelie in a tunnel, a pack behind, then a running horse.
        'shows': 'Theater mode, Midnight theme: CAN\'T SAY (official video) with its synced lyrics, the visualizer behind the whole window',
        'in': 1.767, 'secs': 5.5, 'fade': 0.0, 'crop': None,
        'size': (1280, 720), 'phone': (854, 480), 'fps': 30, 'crf': (30, 40),
    },
    'video-ember': {
        # Source 53.16-58.63 s: an office of men in suits and coloured ski masks, him in a skull
        # jacket facing them, the office wide, then him beside the man in the orange mask; it ends
        # on the cut before the close-up (which no frame of it shows).
        'shows': 'Now Playing with the video (Video mode), Ember theme: HIGHEST IN THE ROOM (official video) beside its synced lyrics',
        'in': 4.0, 'secs': 5.5, 'fade': 0.0, 'crop': None,
        'size': (1280, 720), 'phone': (854, 480), 'fps': 30, 'crf': (30, 40),
    },
    'theater-sakura': {
        # Source 27.61-33.11 s: a man under a huge eclipsed sun by railway tracks, then a lone figure walking the tracks.
        'shows': 'Theater mode, Sakura theme: SICKO MODE (official video) with its synced lyrics, the visualizer behind the whole window',
        'in': 2.433, 'secs': 5.5, 'fade': 0.0, 'crop': None,
        'size': (1280, 720), 'phone': (854, 480), 'fps': 30, 'crf': (30, 40),
    },
}


HIDDEN = getattr(subprocess, 'CREATE_NO_WINDOW', 0)


def run(cmd, **kw):
    done = subprocess.run(['nice', '-n', '10', *[str(c) for c in cmd]], stdin=subprocess.DEVNULL, capture_output=True, text=True, creationflags=HIDDEN, **kw)
    if done.returncode != 0:
        sys.exit(f'{Path(str(cmd[0])).name} failed:\n{done.stderr[-2000:]}')
    return done.stdout


def master(rec, work, fps):
    """The recording as one lossless film at `fps`: as it is, or from noobify's frames at
    the seconds they were drawn (a late frame shown late, so the run keeps its pace)."""
    rec = Path(rec)
    if not rec.is_dir():
        return rec
    times = [l.split() for l in (rec / 'times.txt').read_text().splitlines() if l.strip()]
    if not times:
        sys.exit(f'{rec}: no frames')
    at = [float(t) for _, t in times]
    lines = ['ffconcat version 1.0']
    for i, (n, _) in enumerate(times):
        until = at[i + 1] if i + 1 < len(at) else at[i] + 1 / fps
        lines += [f'file {(rec / (n + ".png")).resolve()}', f'duration {max(until - at[i], 0.0001):.4f}']
    lines.append(f'file {(rec / (times[-1][0] + ".png")).resolve()}')
    listing = work / 'frames.txt'
    listing.write_text('\n'.join(lines) + '\n')
    out = work / 'master.mkv'
    run(['ffmpeg', '-v', 'error', '-y', '-f', 'concat', '-safe', '0', '-i', listing, '-vf', f'fps={fps}', '-threads', '4', '-c:v', 'libx264rgb', '-preset', 'ultrafast', '-crf', '0', out])
    return out


def looped(src, work, d):
    """The clip itself, losslessly: `secs` from `in`, cropped, and, with a fade, its last
    `fade` seconds laid over its first so the end runs on into the start."""
    a, secs, fade, fps = d['in'], d['secs'], d['fade'], d['fps']
    crop = f"crop={d['crop']}," if d['crop'] else ''
    out = work / 'clip.mkv'
    if not fade:
        f = f'[0:v]{crop}trim={a}:{a + secs},setpts=PTS-STARTPTS,fps={fps}[v]'
    else:
        # The stretch runs `fade` past its end: that tail fades into the head, then the body.
        f = (f'[0:v]{crop}trim={a}:{a + secs + fade},setpts=PTS-STARTPTS,fps={fps},split=3[h][b][t];'
             f'[h]trim=0:{fade},setpts=PTS-STARTPTS[h1];[t]trim={secs}:{secs + fade},setpts=PTS-STARTPTS[t1];'
             f'[b]trim={fade}:{secs},setpts=PTS-STARTPTS[b1];[t1][h1]xfade=transition=fade:duration={fade}:offset=0,trim=0:{fade}[x];'
             f'[x][b1]concat=n=2[v]')
    run(['ffmpeg', '-v', 'error', '-y', '-i', src, '-filter_complex', f, '-map', '[v]', '-an', '-threads', '4', '-c:v', 'libx264rgb', '-preset', 'ultrafast', '-crf', '0', out])
    return out


def poster(video, base):
    """The film's own first frame: AVIF (libaom) and WebP."""
    png = base.with_name(base.name + '.poster.png')
    run(['ffmpeg', '-v', 'error', '-y', '-i', video, '-frames:v', '1', png])
    run(['ffmpeg', '-v', 'error', '-y', '-i', png, '-c:v', 'libaom-av1', '-still-picture', '1', '-crf', '32', '-cpu-used', '4', '-threads', '4', '-pix_fmt', 'yuv420p', base.with_name(base.name + '.avif')])
    with Image.open(png) as img:
        img.convert('RGB').save(base.with_name(base.name + '.webp'), quality=80, method=6)
    png.unlink()


def encode(clip, out, name, d):
    sizes = {}
    for suffix, (w, h), (x264, vp9) in (('', d['size'], d['crf']), ('-m', d['phone'], (d['crf'][0] + 2, d['crf'][1] + 3))):
        base = out / f'{name}{suffix}'
        see = ['-v', 'error', '-y', '-i', clip, '-an', '-vf', f'scale={w}:{h}:flags=lanczos,format=yuv420p', '-g', d['fps'] * 2, '-threads', '4']
        mp4, webm = base.with_name(base.name + '.mp4'), base.with_name(base.name + '.webm')
        # Kept as closely as the budget allows: a file over it is made again, three steps
        # of CRF looser each time (four tries at most).
        for step in range(4):
            run(['ffmpeg', *see, '-c:v', 'libx264', '-preset', 'slow', '-profile:v', 'high', '-crf', x264 + 3 * step, '-pix_fmt', 'yuv420p', '-movflags', '+faststart', mp4])
            if mp4.stat().st_size <= MOST * 0.97:
                break
        for step in range(4):
            run(['ffmpeg', *see, '-c:v', 'libvpx-vp9', '-b:v', '0', '-crf', vp9 + 3 * step, '-row-mt', '1', '-cpu-used', '1', '-pix_fmt', 'yuv420p', webm])
            if webm.stat().st_size <= MOST * 0.97:
                break
        poster(base.with_name(base.name + '.mp4'), base)
        for ext in ('webm', 'mp4', 'avif', 'webp'):
            f = base.with_name(f'{base.name}.{ext}')
            sizes[f.name] = f.stat().st_size
    return sizes


def stills(clip, to, name, d):
    """The clip's first, middle and last frames, full size."""
    to.mkdir(parents=True, exist_ok=True)
    n = round(d['secs'] * d['fps'])
    for label, i in (('first', 0), ('middle', n // 2), ('last', n - 1)):
        run(['ffmpeg', '-v', 'error', '-y', '-i', clip, '-vf', f'select=eq(n\\,{i})', '-frames:v', '1', to / f'{name}-{label}.png'])


def main():
    p = argparse.ArgumentParser(description="Encodes the home page's video demos from recordings of noobify's window.")
    p.add_argument('--rec', action='append', default=[], help='NAME=recording (a video file, or a --record frames folder)')
    p.add_argument('--out', default=str(SITE / 'demos'))
    p.add_argument('--frames', help='where to write each clip\'s first, middle and last frames')
    p.add_argument('--list', action='store_true')
    a = p.parse_args()
    if a.list:
        for name, d in DEMOS.items():
            print(f"{name}: {d['shows']}")
        return
    if not a.rec:
        p.error('give at least one --rec NAME=recording')
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    over = []
    for pair in a.rec:
        name, _, rec = pair.partition('=')
        if name not in DEMOS:
            sys.exit(f'no such demo: {name} (see --list)')
        d = DEMOS[name]
        work = Path(tempfile.mkdtemp(prefix='noobify-demo-'))
        try:
            clip = looped(master(rec, work, d['fps']), work, d)
            if a.frames:
                stills(clip, Path(a.frames), name, d)
            sizes = encode(clip, out, name, d)
        finally:
            shutil.rmtree(work, ignore_errors=True)
        print(name, json.dumps(sizes))
        over += [f'{f} is {s:,} bytes' for f, s in sizes.items() if s > MOST]
    if over:
        sys.exit('over the budget of ' + f'{MOST:,} bytes: ' + '; '.join(over))


if __name__ == '__main__':
    main()

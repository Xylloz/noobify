# capture_clips.py: films the site's clips and encodes them, on Windows, with nothing
# shown on the desktop.
#
#   python capture_clips.py --exe <noobify.exe> --set <showcase dir> [--only hero-dark,viz-light]
#                           [--out <dir>] [--keep <dir>] [--from <dir>] [--take N] [--list]
#
# `--exe` is a noobify built with `--features dev` (the switches below are heard by no
# other build), never one inside the temp folder. `--set` is a showcase set (see
# showcase_set.py). Each clip is one run of `noobify --offscreen --demo --record`: its
# window is off the screen and never has the focus, it makes no sound, asks nothing
# online (no `--net`) and keeps its settings in a fresh folder under the temp folder
# (APPDATA and LOCALAPPDATA), deleted when the run ends, however it ends.
#
# A run writes its frames with the second each was drawn at (`times.txt`, see
# src/record.rs). The film is put together from those seconds, not from the frames'
# count, so a frame that came late is shown late and the clip keeps the run's own pace.
# From that come, per clip NAME (e.g. hero-dark):
#   NAME.mp4, NAME.webm        the desktop's, 60 frames a second
#   NAME-m.mp4, NAME-m.webm    a phone's, smaller, 30 frames a second
#   NAME.webp, NAME.avif, NAME-m.webp, NAME-m.avif
#                              the posters: each film's own first frame, so the page's
#                              still gives way to its film without a jump
# in `--out` (the site's img/clips by default). `--keep` keeps each run's film before
# encoding (a lossless NAME.mkv) there, and `--from` encodes those again without
# filming (then `--exe` and `--set` aren't needed). `--take N` then says the clips are take N in
# the site's pages (js/clips.js and the posters' ?v=).
#
# Needs ffmpeg and ffprobe on the PATH, and Pillow (with AVIF, 11.3 or later).
import argparse, json, os, re, shutil, subprocess, sys, tempfile
from pathlib import Path
from PIL import Image

SITE = Path(__file__).resolve().parent.parent / 'public'
HIDDEN = getattr(subprocess, 'CREATE_NO_WINDOW', 0)
# noobify's themes by number (see the README): the site's dark pages show Midnight,
# its light ones Light.
TONES = {'dark': 2, 'light': 3}

# Each clip: the window's size (in points; the film is that many pixels), a phone's
# size, how long it is, the second of the song it opens at, and what is pressed when
# (seconds of the film; places in points, see src/record.rs). `more` are other
# switches of the run. `crf` is how closely the film is kept, x264's and VP9's (lower is
# closer and larger): set per clip, as what moves in it costs (a page scrolled most).
FILMS = {
    # Now Playing, lived in: Sync's timing, a playlist (the visualiser carrying on behind
    # it, Share's link), the listening party with someone asking to join, and back. (Nobody
    # is let in: the request stays up from the first frame to the last, so the film loops
    # into itself.)
    'hero': {
        'tones': ['dark'], 'size': (1600, 1000), 'phone': (720, 450), 'secs': 15, 'crf': (28, 42),
        'more': ['--now', '--party', 'queue'],
        'clicks': '2@1104,102;4.6@44,240;6.4@663,205;8.8@1475,947;12.8@1551,947',
        'presses': '3.6@escape;8@escape;11.8@n',
    },
    # The visualiser, from Aurora (the look a new profile has) to Aurora: carrying on
    # behind Home and a playlist, back on Now Playing, then the other looks in turn
    # (Classic, none for a moment, Stage) and Aurora again, as the film began.
    'viz': {
        'size': (1600, 730), 'phone': (720, 328), 'secs': 12, 'crf': (27, 38),
        'more': ['--now', '--no-queue'],
        'clicks': '4@110,233;7.4@1542,102;8.9@1542,102;9.2@1542,102;10.7@1542,102',
        'presses': '2@h;6.2@n',
    },
    # The Dig: two filters, the crates by sound scrolled through, and back as it was.
    'dig': {
        'size': (1280, 720), 'phone': (720, 406), 'secs': 12, 'crf': (27, 40),
        'more': ['--page', 'dig'],
        'clicks': '1.8@541,288;2.8@544,451;4@767,211;10.3@388,288;11@388,451',
        'wheel': '4.9@640,400,-1100,4',
        'presses': '9.4@alt+left',
    },
    # A playlist of songs from everywhere, playing: shuffle, smart shuffle, Share's link,
    # Export folder, and shuffle off again.
    'library': {
        'size': (1280, 720), 'phone': (720, 406), 'secs': 12, 'crf': (27, 38),
        'more': ['--page', 'playlist'],
        'clicks': '2.5@548,655;3.7@548,655;5.2@664,205;8@760,205;10.8@548,655',
        'presses': '7.4@escape;9.9@escape',
    },
    # A search's results: the artist's card over the songs, then SoundCloud's, YouTube's
    # and Spotify's alone by the chips, all of them again, and down to the albums and
    # back. (The showcase set's songs: nothing is asked online.)
    'search': {
        'size': (918, 912), 'phone': (720, 716), 'secs': 8, 'crf': (27, 38),
        'more': ['--find', 'travis scott'],
        'clicks': '1.4@508,327;2.6@402,327;3.8@615,327;5@314,327',
        'wheel': '5.8@600,560,-330,0.9;7@600,560,330,0.7',
    },
    # A song's radio from its menu in a playlist: played, the queue filling with it,
    # its list scrolled through, and back to the playlist.
    'radio': {
        'size': (1280, 720), 'phone': (720, 406), 'secs': 12, 'crf': (27, 38),
        'more': ['--page', 'playlist'],
        'clicks': 'r1.2@520,333;2.3@600,396;4.4@465,205',
        'wheel': '6.4@640,450,-420,2.2;9.2@640,450,420,1',
        'presses': '10.8@alt+left',
    },
}
CLIPS = {f'{name}-{tone}': film for name, film in FILMS.items() for tone in film.get('tones', ['dark', 'light'])}


def run(cmd, **kw):
    done = subprocess.run([str(c) for c in cmd], creationflags=HIDDEN, stdin=subprocess.DEVNULL, capture_output=True, text=True, **kw)
    if done.returncode != 0:
        sys.exit(f'{Path(str(cmd[0])).name} failed:\n{done.stderr[-2000:]}')
    return done.stdout


def film(exe, show, clip, tone, frames):
    """One run of noobify, off the screen, in a profile of its own: its frames in `frames`."""
    exe = Path(exe).resolve()
    if Path(tempfile.gettempdir()).resolve() in exe.parents:
        sys.exit('noobify is never run from inside the temp folder')
    profile = Path(tempfile.mkdtemp(prefix='noobify-clips-'))
    try:
        mine = profile / 'Roaming' / 'noobify'
        mine.mkdir(parents=True)
        (profile / 'Local').mkdir()
        # The profile's own name and picture, the tour and the news already seen.
        settings = {'profile_name': 'rae', 'tour_seen': True, 'viz_wide': True, 'volume': 0.6, **clip.get('settings', {})}
        (mine / 'config.json').write_text(json.dumps(settings), encoding='utf-8')
        if (Path(show) / 'me.jpg').exists():
            shutil.copy(Path(show) / 'me.jpg', mine / 'picture.jpg')
        env = {**os.environ, 'APPDATA': str(profile / 'Roaming'), 'LOCALAPPDATA': str(profile / 'Local'), 'NOOBIFY_DEMO_ART': str(Path(show).resolve())}
        env.pop('NOOBIFY_RELAY', None)
        w, h = clip['size']
        cmd = [exe, '--offscreen', '--demo', '--size', f'{w}x{h}', '--theme', TONES[tone], '--playing', clip.get('playing', 40),
               '--record', frames, clip.get('fps', 60), clip['secs'], clip.get('wait', 6)]
        for switch in ('clicks', 'presses', 'wheel'):
            if clip.get(switch):
                cmd += ['--' + switch, clip[switch]]
        cmd += clip.get('more', [])
        try:
            subprocess.run([str(c) for c in cmd], env=env, creationflags=HIDDEN, stdin=subprocess.DEVNULL, timeout=clip['secs'] + clip.get('wait', 6) + 180)
        except subprocess.TimeoutExpired:
            sys.exit('the run did not end: stopped')  # (subprocess.run has killed it: our own process, no other)
    finally:
        shutil.rmtree(profile, ignore_errors=True)


def timed(frames, fps):
    """The frames as ffmpeg's concat reads them, each shown from its own second to the next's."""
    times = [line.split() for line in (frames / 'times.txt').read_text().splitlines() if line.strip()]
    if not times:
        sys.exit('the run wrote no frames')
    at = [float(t) for _, t in times]
    lines = ['ffconcat version 1.0']
    for i, (n, _) in enumerate(times):
        until = at[i + 1] if i + 1 < len(at) else at[i] + 1 / fps
        lines += [f'file {n}.png', f'duration {max(until - at[i], 0.0001):.4f}']
    # (The concat reader wants the last frame named once more to keep its duration.)
    lines.append(f'file {times[-1][0]}.png')
    (frames / 'frames.txt').write_text('\n'.join(lines) + '\n')
    late = sum(1 for a, b in zip(at, at[1:]) if b - a > 1.5 / fps)
    print(f'  {len(at)} frames over {at[-1] - at[0]:.2f} s, {late} came more than half a frame late')
    return frames / 'frames.txt'


def poster(video, out):
    """The film's own first frame, as the page's still: WebP and AVIF."""
    png = out.with_suffix('.poster.png')
    run(['ffmpeg', '-v', 'error', '-y', '-i', video, '-frames:v', '1', png])
    with Image.open(png) as img:
        img = img.convert('RGB')
        img.save(out.with_suffix('.webp'), quality=82, method=6)
        img.save(out.with_suffix('.avif'), quality=62, speed=4)
    png.unlink()


def encode(master, out, name, clip):
    """The desktop's film and a phone's, each as MP4 and WebM, with their posters."""
    secs = clip['secs']
    (w, h), (mw, mh) = clip.get('film', clip['size']), clip['phone']
    crf = clip.get('crf', (22, 32))
    for suffix, size, fps, (x264, vp9) in (('', (w, h), 60, crf), ('-m', (mw, mh), 30, (crf[0] + 2, crf[1] + 3))):
        to = out / f'{name}{suffix}'
        see = ['-v', 'error', '-y', '-i', master, '-t', secs, '-an', '-vf', f'fps={fps},scale={size[0]}:{size[1]}:flags=lanczos,format=yuv420p', '-g', fps * 2]
        run(['ffmpeg', *see, '-c:v', 'libx264', '-preset', 'slow', '-crf', x264, '-pix_fmt', 'yuv420p', '-movflags', '+faststart', to.with_suffix('.mp4')])
        run(['ffmpeg', *see, '-c:v', 'libvpx-vp9', '-b:v', '0', '-crf', vp9, '-row-mt', '1', '-pix_fmt', 'yuv420p', to.with_suffix('.webm')])
        poster(to.with_suffix('.mp4'), to)
        said = json.loads(run(['ffprobe', '-v', 'error', '-select_streams', 'v:0', '-show_entries', 'stream=width,height,r_frame_rate,pix_fmt,codec_name:format=duration', '-of', 'json', to.with_suffix('.mp4')]))
        s = said['streams'][0]
        sizes = ' '.join(f"{e} {to.with_suffix('.' + e).stat().st_size // 1024} KB" for e in ('mp4', 'webm', 'webp', 'avif'))
        print(f"  {to.name}: {s['width']}x{s['height']} {s['r_frame_rate']} {s['pix_fmt']} {float(said['format']['duration']):.2f} s  {sizes}")


def take(n):
    """Says in the site's pages that the clips are take `n`: the films' (js/clips.js) and
    the posters' (every /img/clips/ address in the pages), so none is left a take behind."""
    def change(file, pattern, to):
        # (Read and written as they are: the pages keep their own line ends.)
        with open(file, encoding='utf-8', newline='') as f:
            text = f.read()
        with open(file, 'w', encoding='utf-8', newline='') as f:
            f.write(re.sub(pattern, to, text))

    change(SITE / 'js' / 'clips.js', r'const TAKE = "\d+"', f'const TAKE = "{n}"')
    for page in (SITE / 'index.html', SITE / 'demos' / 'index.html'):
        change(page, r'(/img/clips/[\w-]+\.\w+)\?v=\d+', rf'\g<1>?v={n}')


def main():
    p = argparse.ArgumentParser(description="Films and encodes the site's clips, off the screen.")
    p.add_argument('--exe', help='noobify.exe built with --features dev')
    p.add_argument('--set', dest='show', help='the showcase set (see showcase_set.py)')
    p.add_argument('--only', help='clips to film, by name, with commas between (all by default)')
    p.add_argument('--out', default=str(SITE / 'img' / 'clips'))
    p.add_argument('--keep', help="a folder to keep each run's film in, before encoding")
    p.add_argument('--from', dest='kept', help='encodes the films kept there (by --keep), filming nothing')
    p.add_argument('--take', type=int, help="the clips' take, said in the site's pages")
    p.add_argument('--list', action='store_true', help='names the clips and stops')
    a = p.parse_args()
    if a.list:
        print('\n'.join(CLIPS))
        return
    if not a.kept and (not a.exe or not a.show):
        p.error('--exe and --set are needed')
    names = a.only.split(',') if a.only else list(CLIPS)
    unknown = [n for n in names if n not in CLIPS]
    if unknown:
        sys.exit(f'no such clip: {unknown} (see --list)')
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    for name in names:
        clip = CLIPS[name]
        tone = name.rsplit('-', 1)[1]
        print(name)
        if a.kept:
            encode(Path(a.kept) / f'{name}.mkv', out, name, clip)
            continue
        work = Path(tempfile.mkdtemp(prefix='noobify-film-'))
        try:
            frames = work / 'frames'
            film(a.exe, a.show, clip, tone, frames)
            master = work / f'{name}.mkv'
            # The run's pace, 60 frames a second, nothing lost: what every size is made from.
            run(['ffmpeg', '-v', 'error', '-y', '-f', 'concat', '-safe', '0', '-i', timed(frames, clip.get('fps', 60)), '-vf', 'fps=60', '-c:v', 'libx264rgb', '-preset', 'ultrafast', '-crf', '0', master], cwd=frames)
            if a.keep:
                Path(a.keep).mkdir(parents=True, exist_ok=True)
                shutil.copy(master, Path(a.keep) / master.name)
            encode(master, out, name, clip)
        finally:
            shutil.rmtree(work, ignore_errors=True)
    if a.take is not None:
        take(a.take)


if __name__ == '__main__':
    main()

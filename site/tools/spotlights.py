# spotlights.py: the home page's spotlight pictures, from noobify's own captures.
#
#   python3 site/tools/spotlights.py <captures folder> site/public/img/v6
#
# The captures are noobify's own frames (`--bench --demo --record`, drawn at
# `--pixels 2`, so a 1280x800 window is 2560x1600 pixels), the posters the app saves
# itself (`--poster stats ...`), and the /c page the app's own Share link made, as a
# browser drew it. Each is cut to the part of the app the spotlight is about (only a
# crop, never scaled unevenly or painted on), then written at a few widths as AVIF
# (ffmpeg's libaom), WebP and one PNG for browsers that read neither.
import os, subprocess, sys, tempfile
from PIL import Image

src, out = sys.argv[1], sys.argv[2]
os.makedirs(out, exist_ok=True)

# name: (file in the captures folder, crop box in pixels or None, widths)
PICTURES = {
    # The plate under the hero: Now Playing in Midnight, the Stage visualizer under the lyrics.
    'now-midnight': ('now-midnight.png', None, [800, 1200, 1600, 2400]),
    # Lyrics: the whole window in Dusk, Now Playing with the synced lyrics and Classic bars under them.
    'lyrics-dusk': ('lyrics-dusk.png', None, [800, 1200, 1600, 2560]),
    # Party: the whole window in Sakura, the party beside Home and the song playing in the bar.
    'party-sakura': ('party-sakura.png', None, [800, 1200, 1600, 2560]),
    # Taste match: the top of a party friend's card as the app draws it (`--poster member`), the match worked out for real.
    'taste-sakura': ('taste-sakura.png', (299, 87, 981, 830), [240, 360, 480, 682]),
    # Sources: the whole window in Moss, a playlist of songs from everywhere, the queue and the player bar.
    'library-moss': ('library-moss.png', None, [800, 1200, 1600, 2560]),
    # Crates by sound: the whole window in Nord, with the accents picked by hand.
    'crates-nord': ('crates-nord.png', None, [480, 720, 960, 1280]),
    # Stats: the 9:16 story the app saves, a year card, and the /c page in a browser.
    'story-midnight': ('story-midnight.png', None, [300, 450, 600, 1080]),
    'year-skyline': ('year-skyline.png', None, [340, 510, 680, 1080]),
    'webcard': ('webcard.png', (832, 48, 1728, 1288), [300, 450, 600, 896]),
}


HIDDEN = getattr(subprocess, 'CREATE_NO_WINDOW', 0)


def avif(img, path):
    with tempfile.NamedTemporaryFile(suffix='.png') as tmp:
        img.save(tmp.name)
        subprocess.run(['ffmpeg', '-v', 'error', '-y', '-i', tmp.name, '-c:v', 'libaom-av1', '-still-picture', '1', '-crf', '30',
                        '-cpu-used', '4', '-pix_fmt', 'yuv444p', path], check=True, stdin=subprocess.DEVNULL, creationflags=HIDDEN)


for name, (file, box, widths) in PICTURES.items():
    path = os.path.join(src, file)
    if not os.path.exists(path):
        print('missing', file)
        continue
    im = Image.open(path).convert('RGB')
    if box:
        im = im.crop(box)
    for w in widths:
        w = min(w, im.width)
        small = im if w == im.width else im.resize((w, round(im.height * w / im.width)), Image.LANCZOS)
        avif(small, os.path.join(out, f'{name}-{w}.avif'))
        small.save(os.path.join(out, f'{name}-{w}.webp'), quality=82, method=6)
    w = min(widths[1], im.width)
    small = im if w == im.width else im.resize((w, round(im.height * w / im.width)), Image.LANCZOS)
    small.quantize(256, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.FLOYDSTEINBERG).save(os.path.join(out, f'{name}-{w}.png'), optimize=True)
    print(name, im.size)

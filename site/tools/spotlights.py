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
    # Lyrics: Now Playing in Dusk, the cover, the synced lyrics and Aurora under them.
    'lyrics-dusk': ('lyrics-dusk.png', (200, 160, 2500, 1380), [800, 1200, 1600, 2300]),
    # Party: a friend's card (taste match, Blend queue) beside the party, in Sakura.
    'party-sakura': ('party-sakura.png', (1148, 120, 2544, 895), [600, 900, 1200, 1396]),
    # Sources: a playlist of songs from everywhere, each marked with where it plays from, in Moss.
    'library-moss': ('library-moss.png', (572, 140, 1782, 1180), [480, 720, 960, 1210]),
    # Crates by sound, in Nord with the accents picked by hand.
    'crates-nord': ('crates-nord.png', (580, 140, 1780, 1180), [400, 600, 800, 1200]),
    # Stats: the 9:16 story the app saves, a year card, and the /c page in a browser.
    'story-midnight': ('story-midnight.png', None, [300, 450, 600, 1080]),
    'year-skyline': ('year-skyline.png', None, [340, 510, 680, 1080]),
    'webcard': ('webcard.png', (832, 48, 1728, 1288), [300, 450, 600, 896]),
}


def avif(img, path):
    with tempfile.NamedTemporaryFile(suffix='.png') as tmp:
        img.save(tmp.name)
        subprocess.run(['ffmpeg', '-v', 'error', '-y', '-i', tmp.name, '-c:v', 'libaom-av1', '-still-picture', '1', '-crf', '30',
                        '-cpu-used', '4', '-pix_fmt', 'yuv444p', path], check=True, stdin=subprocess.DEVNULL)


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

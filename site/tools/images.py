# Makes the site's pictures from screenshots of the app that this script still owns:
# the Ember look's first screen in AVIF and WebP at a few widths, with a PNG for browsers
# that read neither; the README's pictures (a 1024 px PNG each); and the logo's icons.
# Run with Pillow:
#
#   python site/tools/images.py <screenshots folder> site/public
#
# The screenshots are noobify's own, taken off-screen with --demo and a showcase set
# (see showcase_party.py), at 1600x1000; their names are the keys of SHOTS below. The
# other pictures come from elsewhere: the v6 set and the phone crops from
# phone_crops.mjs, the share card from og-card.mjs. /img/og.jpg, the share card before
# those, is kept for links already shared (its last, cut lyric line painted out by hand),
# and nothing here writes it.
import os, sys
from PIL import Image

shots, public = sys.argv[1], sys.argv[2]
img_dir = os.path.join(public, "img")
os.makedirs(img_dir, exist_ok=True)

# shot file: (name on the site, widths, formats): "web" is AVIF and WebP at each width
# with a PNG at the middle one; "png" the PNG alone (the README's).
SHOTS = {
    "now-ember.png": ("hero-ember", [640, 1024, 1600], "web"),
    "now-skyline.png": ("hero-skyline", [1024], "png"),
    "liked-ember.png": ("library", [1024], "png"),
    "party-skyline.png": ("party", [1024], "png"),
    "dig-place.png": ("dig", [1024], "png"),
    "stats.png": ("stats", [1024], "png"),
}


def save_all(im, name, widths, kind):
    im = im.convert("RGB")
    if kind == "web":
        for w in widths:
            w = min(w, im.width)
            small = im if w == im.width else im.resize((w, round(im.height * w / im.width)), Image.LANCZOS)
            small.save(os.path.join(img_dir, f"{name}-{w}.avif"), quality=58, speed=4)
            small.save(os.path.join(img_dir, f"{name}-{w}.webp"), quality=80, method=6)
    # The PNG: the middle width, in 256 colours to stay small.
    w = min(widths[len(widths) // 2], im.width)
    small = im if w == im.width else im.resize((w, round(im.height * w / im.width)), Image.LANCZOS)
    small.quantize(256, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.FLOYDSTEINBERG).save(os.path.join(img_dir, f"{name}-{w}.png"), optimize=True)


for file, (name, widths, kind) in SHOTS.items():
    path = os.path.join(shots, file)
    if not os.path.exists(path):
        print("missing", file)
        continue
    im = Image.open(path)
    save_all(im, name, widths, kind)
    print(name, im.size)


def logo(size, a=(155, 125, 255), b=(120, 200, 255), ink=(14, 14, 18), bleed=False):
    """src/logo.rs's drawing, in its own colours (logo::ACCENT, ACCENT2 and INK).
    `bleed`: the square to its edges, for a phone that rounds icons itself (an iPhone
    fills see-through corners black; Android's maskable icons are cut to its shape)."""
    sub, radius = 4, (0.0 if bleed else 0.27)
    out = Image.new("RGBA", (size, size))
    px = out.load()

    def badge(x, y):
        dx, dy = abs(x - 0.5) - (0.5 - radius), abs(y - 0.5) - (0.5 - radius)
        return (max(dx, 0) ** 2 + max(dy, 0) ** 2) ** 0.5 + min(max(dx, dy), 0) <= radius

    def stem(x, y, cx, top):
        return ((x - cx) ** 2 + (y - min(max(y, top), 0.70)) ** 2) ** 0.5 <= 0.065

    def letter(x, y):
        d = ((x - 0.5) ** 2 + (y - 0.5) ** 2) ** 0.5
        return (y <= 0.5 and 0.115 <= d <= 0.245) or stem(x, y, 0.32, 0.325) or stem(x, y, 0.68, 0.5)

    for py in range(size):
        for pxx in range(size):
            s, hits = [0.0, 0.0, 0.0], 0
            for k in range(sub * sub):
                x = (pxx + (k % sub + 0.5) / sub) / size
                y = (py + (k // sub + 0.5) / sub) / size
                if not badge(x, y):
                    continue
                t, lift = min(max(((x + y) / 2 - 0.15) / 0.7, 0), 1), max(0.5 - y, 0) * 0.28
                for c in range(3):
                    base = a[c] + (b[c] - a[c]) * t
                    s[c] += ink[c] if letter(x, y) else base + (255 - base) * lift
                hits += 1
            n = max(hits, 1)
            px[pxx, py] = (int(s[0] / n), int(s[1] / n), int(s[2] / n), hits * 255 // (sub * sub))
    return out


logo(180, bleed=True).convert("RGB").save(os.path.join(public, "apple-touch-icon.png"), optimize=True)
logo(192).save(os.path.join(public, "icon-192.png"), optimize=True)
logo(512).save(os.path.join(public, "icon-512.png"), optimize=True)
logo(512, bleed=True).convert("RGB").save(os.path.join(public, "icon-maskable-512.png"), optimize=True)
logo(64).save(os.path.join(public, "favicon.ico"), sizes=[(16, 16), (32, 32), (48, 48), (64, 64)])

print("done")

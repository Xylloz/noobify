# Makes the site's pictures from screenshots of the app: each in AVIF and WebP at a
# few widths, with a PNG for browsers that read neither, plus the logo's icons and the
# social preview. Run with Pillow (and fontTools' woff2 for nothing here):
#
#   python site/tools/images.py <screenshots folder> site/public
#
# The screenshots are noobify's own, taken off-screen with --demo and a showcase set
# (see showcase_party.py), at 1600x1000; their names are the keys of SHOTS below.
import os, sys
from PIL import Image, ImageDraw, ImageFilter, ImageFont

shots, public = sys.argv[1], sys.argv[2]
img_dir = os.path.join(public, "img")
os.makedirs(img_dir, exist_ok=True)
here = os.path.dirname(os.path.abspath(__file__))
FONT = os.path.join(here, "..", "..", "assets", "JetBrainsMonoNerdFont-Regular.ttf")

# shot file: (name on the site, crop box or None, widths)
SHOTS = {
    # The first screen, one per look of the page (see site.css): Now Playing with the
    # video, in the theme each look comes from.
    "now-ember.png": ("hero-ember", None, [640, 1024, 1600]),
    "now-skyline.png": ("hero-skyline", None, [640, 1024, 1600]),
    "now-clear.png": ("hero-clear", None, [640, 1024, 1600]),
    "now-light.png": ("hero-light", None, [640, 1024, 1600]),
    "liked-ember.png": ("library", None, [640, 1024, 1600]),
    "party-skyline.png": ("party", None, [640, 1024, 1600]),
    "partyq-skyline.png": ("party-queue", (1310, 70, 1600, 900), [290, 580]),
    "dig-place.png": ("dig", None, [640, 1024, 1600]),
    "dig-real.png": ("dig-filters", (290, 70, 1300, 520), [640, 1010]),
    "stats.png": ("stats", None, [640, 1024, 1600]),
    "keys.png": ("keys", (240, 10, 410, 395), None),
    "settings.png": ("settings", None, [640, 1024, 1600]),
    "home-t0.png": ("theme-desktop", None, [640, 1024]),
    "home-t1.png": ("theme-dark", None, [640, 1024]),
    "home-midnight.png": ("theme-midnight", None, [640, 1024]),
    "home-t3.png": ("theme-light", None, [640, 1024]),
    "home-t4.png": ("theme-ember", None, [640, 1024]),
    "home-t5.png": ("theme-skyline", None, [640, 1024]),
    "mini.png": ("mini", None, None),
}


def save_all(im, name, widths):
    im = im.convert("RGB")
    widths = widths or [im.width]
    for w in widths:
        w = min(w, im.width)
        small = im if w == im.width else im.resize((w, round(im.height * w / im.width)), Image.LANCZOS)
        small.save(os.path.join(img_dir, f"{name}-{w}.avif"), quality=58, speed=4)
        small.save(os.path.join(img_dir, f"{name}-{w}.webp"), quality=80, method=6)
    # The fallback: the middle width, in 256 colours to stay small.
    w = min(widths[len(widths) // 2], im.width)
    small = im if w == im.width else im.resize((w, round(im.height * w / im.width)), Image.LANCZOS)
    small.quantize(256, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.FLOYDSTEINBERG).save(os.path.join(img_dir, f"{name}-{w}.png"), optimize=True)


for file, (name, box, widths) in SHOTS.items():
    path = os.path.join(shots, file)
    if not os.path.exists(path):
        print("missing", file)
        continue
    im = Image.open(path)
    if box:
        im = im.crop(box)
    save_all(im, name, widths)
    print(name, im.size)

# The party panel, cut into its rows, for the page to bring friends in one by one:
# the heading and the host, each friend, then the rest.
party = os.path.join(shots, "party-skyline.png")
if os.path.exists(party):
    panel = Image.open(party).convert("RGB").crop((1310, 70, 1600, 600))
    cuts = [0, 103, 150, 197, 244, 291, 530]
    for i in range(len(cuts) - 1):
        save_all(panel.crop((0, cuts[i], panel.width, cuts[i + 1])), f"party-row{i}", [panel.width])

# The visualiser: its frames (stage-loop-00.png on, a PrintWindow every ~100 ms) as a
# short silent loop, there and back so it never jumps, with its first frame as poster.
poster = os.path.join(shots, "stage-loop-00.png")
if os.path.exists(poster):
    import glob, shutil, subprocess, tempfile
    hidden = getattr(subprocess, "CREATE_NO_WINDOW", 0)  # ffmpeg with no console window of its own on Windows
    save_all(Image.open(poster), "stage-poster", [640, 1024, 1600])
    frames = sorted(glob.glob(os.path.join(shots, "stage-loop-*.png")))
    frames = frames + frames[-2:0:-1]
    with tempfile.TemporaryDirectory() as tmp:
        for i, f in enumerate(frames):
            shutil.copy(f, os.path.join(tmp, f"{i:03d}.png"))
        common = ["ffmpeg", "-y", "-loglevel", "error", "-framerate", "10", "-i", os.path.join(tmp, "%03d.png"), "-vf", "scale=1280:-2:flags=lanczos", "-an"]
        subprocess.run(common + ["-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "26", "-preset", "slow", "-movflags", "+faststart", os.path.join(img_dir, "stage.mp4")], check=True, creationflags=hidden)
        subprocess.run(common + ["-c:v", "libvpx-vp9", "-pix_fmt", "yuv420p", "-b:v", "0", "-crf", "38", "-row-mt", "1", os.path.join(img_dir, "stage.webm")], check=True, creationflags=hidden)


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

# The social preview, 1200x630: the logo, the name and the line, over the app in
# Skyline, everyone's first theme, under a violet and sky glow with a lamplit point.
# All of it centred: many phone apps crop a card to the square in its middle
# (x 285 to 915), and that square still holds the mark, the name and every word.
hero = os.path.join(shots, "now-skyline.png")
if os.path.exists(hero):
    W, H = 1200, 630
    og = Image.new("RGB", (W, H), (11, 12, 18))
    shot = Image.open(hero).convert("RGB")
    shot = shot.resize((960, round(shot.height * 960 / shot.width)), Image.LANCZOS)
    glow = Image.new("RGB", (W, H), (11, 12, 18))
    d = ImageDraw.Draw(glow)
    for r, c in [(560, (30, 26, 64)), (420, (46, 36, 104)), (280, (60, 52, 140))]:
        d.ellipse([W // 2 - r, H - r // 2, W // 2 + r, H + r], fill=c)
    for r, c in [(320, (20, 44, 70)), (180, (30, 70, 104))]:
        d.ellipse([W - 120 - r, 60 - r // 2, W - 120 + r, 60 + r], fill=c)
    d.ellipse([110, 40, 190, 120], fill=(120, 92, 60))
    glow = glow.filter(ImageFilter.GaussianBlur(60))
    og = Image.blend(og, glow, 0.9)
    mask = Image.new("L", shot.size, 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, shot.width - 1, shot.height - 1], 18, fill=255)
    og.paste(shot, ((W - shot.width) // 2, 318), mask)
    big = ImageFont.truetype(FONT, 64)
    mid = ImageFont.truetype(FONT, 26)
    d = ImageDraw.Draw(og)
    mark = logo(76)
    name = d.textlength("noobify", font=big)
    left = (W - (76 + 20 + name)) // 2
    og.paste(mark, (int(left), 52), mark)
    # The name as the app's top bar writes it: "ify" in lamplight.
    x = left + 96
    d.text((x, 54), "noob", font=big, fill=(236, 238, 246))
    d.text((x + d.textlength("noob", font=big), 54), "ify", font=big, fill=(236, 184, 112))
    for i, line in enumerate(["Your music on your disk, plus", "Spotify, YouTube and SoundCloud.", "No account."]):
        d.text(((W - d.textlength(line, font=mid)) / 2, 160 + i * 38), line, font=mid, fill=(184, 192, 214))
    og.save(os.path.join(img_dir, "og.png"), optimize=True)
    og.save(os.path.join(img_dir, "og.jpg"), quality=86)
print("done")

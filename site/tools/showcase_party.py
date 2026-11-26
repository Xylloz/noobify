# Builds the site's showcase set: the README's real songs and covers, plus made-up
# party friends with generated pictures (no real people), and the host's picture.
import json, math, os, shutil, sys
from PIL import Image, ImageDraw, ImageFilter

src, out, profile = sys.argv[1], sys.argv[2], sys.argv[3]
os.makedirs(out, exist_ok=True)
for f in os.listdir(src):
    if f.endswith(".jpg"):
        shutil.copy(os.path.join(src, f), out)
s = json.load(open(os.path.join(src, "set.json"), encoding="utf-8"))

def avatar(path, a, b, kind, size=256):
    img = Image.new("RGB", (size, size))
    px = img.load()
    for y in range(size):
        for x in range(size):
            t = (x + y) / (2 * size - 2)
            px[x, y] = tuple(int(a[i] * (1 - t) + b[i] * t) for i in range(3))
    d = ImageDraw.Draw(img, "RGBA")
    c = size / 2
    if kind == "sun":
        d.ellipse([c - 60, c - 80, c + 60, c + 40], fill=(255, 236, 200, 230))
        for i in range(3):
            d.rectangle([0, c + 30 + i * 28, size, c + 44 + i * 28], fill=(255, 255, 255, 50 - i * 12))
    elif kind == "vinyl":
        d.ellipse([c - 92, c - 92, c + 92, c + 92], fill=(18, 16, 20, 240))
        for r in (78, 64, 50):
            d.ellipse([c - r, c - r, c + r, c + r], outline=(255, 255, 255, 34), width=2)
        d.ellipse([c - 30, c - 30, c + 30, c + 30], fill=b + (255,))
        d.ellipse([c - 6, c - 6, c + 6, c + 6], fill=(18, 16, 20, 255))
    elif kind == "hills":
        d.polygon([(0, size), (0, 170), (90, 110), (170, 160), (256, 100), (256, size)], fill=(20, 24, 40, 170))
        d.polygon([(0, size), (0, 210), (120, 160), (256, 205), (256, size)], fill=(10, 12, 24, 220))
        d.ellipse([168, 40, 208, 80], fill=(255, 250, 235, 230))
    elif kind == "wave":
        for k in range(5):
            pts = [(x, c + 40 * math.sin(x / 34 + k) + (k - 2) * 26) for x in range(0, size + 8, 8)]
            d.line(pts, fill=(255, 255, 255, 70 + k * 30), width=6)
    elif kind == "cat":
        d.ellipse([c - 70, c - 40, c + 70, c + 90], fill=(28, 22, 30, 235))
        d.polygon([(c - 66, c - 10), (c - 54, c - 92), (c - 14, c - 40)], fill=(28, 22, 30, 235))
        d.polygon([(c + 66, c - 10), (c + 54, c - 92), (c + 14, c - 40)], fill=(28, 22, 30, 235))
        for sx in (-1, 1):
            d.ellipse([c + sx * 30 - 12, c + 6, c + sx * 30 + 12, c + 30], fill=(255, 214, 120, 255))
    img = img.filter(ImageFilter.SMOOTH)
    img.save(path, quality=90)

party = [
    ("juno", "friend-1.jpg", (255, 138, 120), (122, 60, 220), "sun", "playing"),
    ("rafa.wav", "friend-2.jpg", (70, 210, 180), (24, 70, 150), "wave", "soundcloud"),
    ("kenji", "friend-3.jpg", (250, 196, 90), (226, 92, 60), "vinyl", "playing"),
    ("lou", "friend-4.jpg", (130, 170, 255), (40, 40, 110), "hills", "ready"),
]
for name, pic, a, b, kind, _ in party:
    avatar(os.path.join(out, pic), a, b, kind)
s["party"] = [{"name": n, "picture": p, "status": st} for n, p, _, _, _, st in party]
s["knock"] = "sol"
json.dump(s, open(os.path.join(out, "set.json"), "w", encoding="utf-8"), indent=1, ensure_ascii=False)
# The host: the profile's own picture, beside its settings.
avatar(os.path.join(profile, "noobify", "picture.jpg"), (255, 170, 90), (200, 60, 120), "cat", 128)
print("ok", len(s["songs"]), "songs,", len(party), "friends")

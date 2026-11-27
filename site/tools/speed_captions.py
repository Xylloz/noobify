# speed_captions.py: the speed clip's captions, one picture each, from the numbers the
# filmed run itself wrote (--speed's JSON), to lay over the clip as each step shows.
#
#   python speed_captions.py <speed.json> <out dir> <width> <light|dark> "<label>=<words>;…"
#
# Each step's caption reads "<words>  <n> ms": the words given for its label, the
# number from the run (its first sound for a song, else the frame that showed it).
# Writes <out dir>/<i>.png (the pill on a clear ground, sized for a clip <width>
# wide) and <out dir>/captions.json: [{png, from_s, ms}], from_s the second it shows.
import json, os, sys
from PIL import Image, ImageDraw, ImageFont

steps = json.load(open(sys.argv[1], encoding='utf-8'))
out, width, tone = sys.argv[2], int(sys.argv[3]), sys.argv[4]
words = dict(p.split('=', 1) for p in sys.argv[5].split(';') if '=' in p)
os.makedirs(out, exist_ok=True)
scale = width / 1024
FONT = 'C:/Windows/Fonts/segoeui.ttf'
BOLD = 'C:/Windows/Fonts/segoeuib.ttf'
size = round(19 * scale * 2)  # drawn at twice the size, then halved: smooth edges
font, bold = ImageFont.truetype(FONT, size), ImageFont.truetype(BOLD, size)
if tone == 'light':
    ground, edge, ink, num = (255, 255, 255, 235), (0, 0, 0, 40), (28, 28, 34, 255), (176, 96, 20, 255)
else:
    ground, edge, ink, num = (16, 16, 22, 225), (255, 255, 255, 46), (240, 240, 244, 255), (236, 184, 112, 255)

said = []
for i, s in enumerate(steps):
    label = s['label']
    if label not in words or s.get('not_done'):
        continue
    ms = s.get('sound_ms') if s['kind'].lstrip('+') in ('sound', 'chapter') and s.get('sound_ms') is not None else s.get('shown_ms')
    if ms is None:
        continue
    n = f'{ms:.0f} ms' if ms < 1000 else f'{ms / 1000:.1f} s'
    text = words[label]
    pad_x, pad_y, gap = round(22 * scale * 2), round(9 * scale * 2), round(12 * scale * 2)
    tw = font.getlength(text)
    nw = bold.getlength(n)
    asc, desc = font.getmetrics()
    w, h = int(pad_x * 2 + tw + gap + nw), int(pad_y * 2 + asc + desc)
    img = Image.new('RGBA', (w + 4, h + 4), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle([2, 2, w + 1, h + 1], radius=h // 2, fill=ground, outline=edge, width=2)
    d.text((2 + pad_x, 2 + pad_y), text, font=font, fill=ink)
    d.text((2 + pad_x + tw + gap, 2 + pad_y), n, font=bold, fill=num)
    img = img.resize((img.width // 2, img.height // 2), Image.LANCZOS)
    png = os.path.join(out, f'{i}.png')
    img.save(png)
    # (Shown from the frame that showed it, or its first sound.)
    at = s['input_s'] + ms / 1000
    said.append({'png': png, 'from_s': at, 'ms': ms, 'label': label})
json.dump(said, open(os.path.join(out, 'captions.json'), 'w', encoding='utf-8'), indent=1)
print(json.dumps(said, indent=1))

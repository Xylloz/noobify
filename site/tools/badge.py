# badge.py <out.png> <width> <light|dark> <text>: a small pill (the fast-forward mark).
import sys
from PIL import Image, ImageDraw, ImageFont
out, width, tone, text = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
scale = width / 1024
font = ImageFont.truetype('C:/Windows/Fonts/segoeuib.ttf', round(15 * scale * 2))
if tone == 'light':
    ground, edge, ink = (255, 255, 255, 230), (0, 0, 0, 40), (28, 28, 34, 255)
else:
    ground, edge, ink = (16, 16, 22, 215), (255, 255, 255, 46), (240, 240, 244, 255)
pad_x, pad_y = round(14 * scale * 2), round(6 * scale * 2)
tw = font.getlength(text)
asc, desc = font.getmetrics()
w, h = int(pad_x * 2 + tw), int(pad_y * 2 + asc + desc)
img = Image.new('RGBA', (w + 4, h + 4), (0, 0, 0, 0))
d = ImageDraw.Draw(img)
d.rounded_rectangle([2, 2, w + 1, h + 1], radius=h // 2, fill=ground, outline=edge, width=2)
d.text((2 + pad_x, 2 + pad_y), text, font=font, fill=ink)
img.resize((img.width // 2, img.height // 2), Image.LANCZOS).save(out)

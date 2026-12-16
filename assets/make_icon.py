"""Membuat assets/winoxide.ico (jalankan: python assets/make_icon.py). Butuh Pillow."""
from PIL import Image, ImageDraw
import os

S = 512
img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(img)
d.rounded_rectangle((16, 16, S - 16, S - 16), radius=110, fill=(0, 120, 212, 255))
# huruf "W" tebal
pts = [(110, 150), (190, 370), (256, 230), (322, 370), (402, 150)]
d.line(pts, fill=(255, 255, 255, 255), width=46, joint="curve")
for x, y in (pts[0], pts[-1]):
    d.ellipse((x - 23, y - 23, x + 23, y + 23), fill=(255, 255, 255, 255))
out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "winoxide.ico")
img.save(out, sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
print("ok", out)

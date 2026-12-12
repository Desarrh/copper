"""Fond inventé pour les captures (aucune photo réelle) : dégradé de ciel, collines, flou doux."""
import sys
from PIL import Image, ImageDraw, ImageFilter
W, H = 2560, 1600
im = Image.new("RGB", (W, H))
d = ImageDraw.Draw(im)
top, bot = (38, 52, 92), (214, 140, 96)
for y in range(H):
    t = y / H
    d.line([(0, y), (W, y)], fill=tuple(int(a + (b - a) * t) for a, b in zip(top, bot)))
import math
for k, (col, base, amp) in enumerate([((70, 60, 98), 0.62, 90), ((48, 44, 78), 0.72, 120), ((28, 28, 52), 0.84, 80)]):
    pts = [(x, int(H * base + amp * math.sin(x / (380 + 90 * k) + k * 1.7) + 40 * math.sin(x / 130 + k))) for x in range(0, W + 20, 20)]
    d.polygon(pts + [(W, H), (0, H)], fill=col)
d.ellipse((1700, 380, 1940, 620), fill=(250, 214, 160))
im = im.filter(ImageFilter.GaussianBlur(3))
im.save(sys.argv[1], quality=92)

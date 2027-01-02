"""Draws the app icon: a screen with a pointer moving out of it. Needs Pillow.

make_icon.py OUTPUT_FOLDER   writes openaurga.ico, icon-512.png, installer.bmp and icon-ios.png
The interface draws the same shape in crates/openaurga-ui/src/look.rs.
"""
import sys
from pathlib import Path
from PIL import Image, ImageDraw

TOP, BOTTOM, WHITE, GOLD = (92, 99, 220), (63, 68, 178), (255, 255, 255), (255, 194, 75)
BIG = 2048


def draw(size, rounded=True):
    small = size <= 32
    # Small sizes need thicker lines and fewer parts to stay readable.
    margin, line = (0.0, 0.1) if small else (0.04, 0.062)
    at = lambda x, y: (BIG * x, BIG * y)
    tile = Image.linear_gradient("L").resize((BIG, BIG))
    fill = Image.composite(Image.new("RGB", (BIG, BIG), BOTTOM), Image.new("RGB", (BIG, BIG), TOP), tile)
    shape = Image.new("L", (BIG, BIG), 0)
    ImageDraw.Draw(shape).rounded_rectangle([*at(margin, margin), *at(1 - margin, 1 - margin)], BIG * 0.21, fill=255)
    front = Image.new("L", (BIG, BIG), 0)
    d = ImageDraw.Draw(front)
    w = int(BIG * line)
    top, bottom = (0.2, 0.74) if small else (0.23, 0.67)
    d.rounded_rectangle([*at(0.15, top), *at(0.85, bottom)], BIG * 0.09, outline=255, width=w)
    if not small:
        d.rounded_rectangle([*at(0.32, 0.765), *at(0.52, 0.765 + line)], w / 2, fill=255)
    # The classic pointer, in its own grid.
    x0, y0, s = (0.40, 0.34, 0.033) if small else (0.47, 0.37, 0.0285)
    points = [(0, 0), (0, 17), (3.9, 13.4), (6.4, 19.2), (9.6, 17.8), (7.1, 12.1), (12.4, 12.1)]
    points = [at(x0 + x * s, y0 + y * s) for x, y in points]
    gap = int(BIG * (0.075 if small else 0.06))
    d.line(points + points[:2], fill=0, width=gap, joint="curve")
    d.polygon(points, fill=0)
    for p in points:
        d.ellipse([p[0] - gap / 2, p[1] - gap / 2, p[0] + gap / 2, p[1] + gap / 2], fill=0)
    fill.paste(WHITE, mask=front)
    pointer = Image.new("L", (BIG, BIG), 0)
    p = ImageDraw.Draw(pointer)
    p.polygon(points, fill=255)
    p.line(points + points[:2], fill=255, width=int(BIG * 0.018), joint="curve")
    fill.paste(GOLD, mask=pointer)
    if rounded:
        fill.putalpha(shape)
    return fill.resize((size, size), Image.Resampling.LANCZOS)


out = Path(sys.argv[1])
sizes = [256, 128, 64, 48, 40, 32, 24, 20, 16]
images = [draw(s) for s in sizes]
images[0].save(out / "openaurga.ico", sizes=[(s, s) for s in sizes], append_images=images[1:])
draw(512).save(out / "icon-512.png")

# The picture on the installer's last page, at twice its nominal size for sharp screens.
size = (328, 628)
side = Image.composite(Image.new("RGB", size, BOTTOM), Image.new("RGB", size, TOP), Image.linear_gradient("L").resize(size))
side.paste(Image.new("RGB", (212, 212), WHITE), (58, 90), draw(212).getchannel("A"))
icon = draw(200)
side.paste(icon, (64, 96), icon)
side.save(out / "installer.bmp")

# iOS rounds the corners itself, and wants no see-through parts.
draw(1024, rounded=False).save(out / "icon-ios.png", optimize=True)

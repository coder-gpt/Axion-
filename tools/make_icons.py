#!/usr/bin/env python3
"""Builds the app icon: Ferris behind and above an original black cube emblem."""
from pathlib import Path
from PIL import Image, ImageDraw

root = Path(__file__).resolve().parent.parent
crab = Image.open(root / "assets/ferris-source.png").convert("RGBA")
w, h = crab.size

# Erase the two stray marks in the claw notches, then the background
# (flood filled from the edges, so the eye highlights stay white).
px = crab.load()
for box in ((48, 90, 62, 110), (517, 82, 535, 106)):
    ImageDraw.Draw(crab).rectangle(box, fill=px[0, 0])
for corner in ((0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1), (w // 2, h - 1), (w // 2, 0)):
    if px[corner][3] and min(px[corner][:3]) > 225:
        ImageDraw.floodfill(crab, corner, (0, 0, 0, 0), thresh=40)
crab = crab.crop(crab.getbbox())

S = 1024
art = Image.new("RGBA", (S, S), (0, 0, 0, 0))
cw = 940
crab = crab.resize((cw, round(crab.height * cw / crab.width)), Image.LANCZOS)
art.alpha_composite(crab, ((S - cw) // 2, 90))

# The emblem: a black isometric cube with a white rim so it separates from the crab.
d = ImageDraw.Draw(art)
cx, cy, r = 512, 712, 232
hexagon = [(cx, cy - r), (cx + r * .866, cy - r / 2), (cx + r * .866, cy + r / 2),
           (cx, cy + r), (cx - r * .866, cy + r / 2), (cx - r * .866, cy - r / 2)]
d.polygon(hexagon, fill=(20, 20, 22, 255))
d.line(hexagon + hexagon[:2], fill=(255, 255, 255, 255), width=24, joint="curve")
for end in (hexagon[5], hexagon[1], hexagon[3]):
    d.line([(cx, cy), end], fill=(255, 255, 255, 255), width=20)
d.ellipse([cx - 40, cy - 40, cx + 40, cy + 40], fill=(255, 160, 40, 255), outline=(255, 255, 255, 255), width=12)
art = art.crop(art.getbbox())

def placed(size, fill, background=(0, 0, 0, 0)):
    """The art centred on a square, taking `fill` of its width."""
    out = Image.new("RGBA", (size, size), background)
    k = size * fill / max(art.size)
    scaled = art.resize((round(art.width * k), round(art.height * k)), Image.LANCZOS)
    out.alpha_composite(scaled, ((size - scaled.width) // 2, (size - scaled.height) // 2))
    return out

BACK = (242, 242, 242, 255)
res = root / "android-res"
(res / "mipmap-xxxhdpi").mkdir(parents=True, exist_ok=True)
# Adaptive icons get masked, so the art stays inside the middle of the canvas.
placed(432, 0.60).save(res / "mipmap-xxxhdpi/ic_launcher_foreground.png")
placed(192, 0.82, BACK).save(res / "mipmap-xxxhdpi/ic_launcher.png")
placed(512, 0.82, BACK).save(root / "web/icon.png")
(root / "assets/logo-96.rgba").write_bytes(placed(96, 1.0).tobytes())

# iOS icons must be opaque.
ios = root / "ios"
ios.mkdir(exist_ok=True)
for scale in (2, 3):
    placed(60 * scale, 0.82, BACK).convert("RGB").save(ios / f"AppIcon60x60@{scale}x.png")
placed(512, 0.82, BACK).save(root / "site/icon.png")

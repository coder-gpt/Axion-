#!/usr/bin/env python3
"""Builds every icon size from assets/axion-icon.jpg (the A with the crab on top)."""
from pathlib import Path
from PIL import Image

root = Path(__file__).resolve().parent.parent
source = Image.open(root / "assets/axion-icon.jpg").convert("RGB")
BLACK = (0, 0, 0)

def sized(size, fill=1.0):
    """The artwork scaled to `fill` of a black square."""
    out = Image.new("RGB", (size, size), BLACK)
    inner = round(size * fill)
    art = source.resize((inner, inner), Image.LANCZOS)
    out.paste(art, ((size - inner) // 2, (size - inner) // 2))
    return out

res = root / "android-res"
(res / "mipmap-xxxhdpi").mkdir(parents=True, exist_ok=True)
# Adaptive icons get masked, so the art stays inside the middle of the canvas.
sized(432, 0.80).save(res / "mipmap-xxxhdpi/ic_launcher_foreground.png")
sized(192).save(res / "mipmap-xxxhdpi/ic_launcher.png")
sized(512).save(root / "web/icon.png")
sized(512).save(root / "site/icon.png")
(root / "assets/logo-96.rgba").write_bytes(sized(96).convert("RGBA").tobytes())

# iOS icons must be opaque.
ios = root / "ios"
ios.mkdir(exist_ok=True)
for scale in (2, 3):
    sized(60 * scale).save(ios / f"AppIcon60x60@{scale}x.png")

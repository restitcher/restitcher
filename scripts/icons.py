#!/usr/bin/env python3
"""Make the app's icon files from its own drawing. Needs Pillow; only to be run again when the drawing changes.

  RESTITCHER_PICTURES=FOLDER cargo test -p restitcher-app moments
  python3 scripts/icons.py FOLDER/icon.png
"""
import sys
from pathlib import Path

from PIL import Image

OUT = Path(__file__).resolve().parent.parent / "crates/app/assets"
art = Image.open(sys.argv[1]).convert("RGB").resize((824, 824), Image.LANCZOS)
# a soft square with room around it, the way macOS wants it
big = 1648
mask = Image.new("L", (big, big))
mask.putdata([255 if abs(2 * (x + 0.5) / big - 1) ** 5 + abs(2 * (y + 0.5) / big - 1) ** 5 <= 1 else 0 for y in range(big) for x in range(big)])
icon = Image.new("RGBA", (1024, 1024))
icon.paste(art, (100, 100), mask.resize((824, 824), Image.LANCZOS))
icon.save(OUT / "icon.icns")
tight = icon.crop((90, 90, 934, 934))
tight.save(OUT / "icon.ico", sizes=[(n, n) for n in (16, 24, 32, 48, 64, 128, 256)])
tight.resize((256, 256), Image.LANCZOS).save(OUT / "icon.png", optimize=True)

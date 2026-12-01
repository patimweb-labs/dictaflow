#!/bin/bash
# Builds the app icon (.icns) and the two titlebar marks from the DictaFlow sheet.
#
# The sheet has a wordmark row on top and five icon variants below. The icon comes
# from the first (neon on navy) tile, composed on Apple's grid — 824 px body inside a
# 1024 px canvas, radius 185 — so nothing is squeezed twice. The titlebar marks come
# from the white-on-black tile, where luminance *is* the alpha channel.
#
# usage: Scripts/make-icon.sh [branding.png]
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SOURCE="${1:-$HOME/Downloads/DictaFlow_ Neon-Mikrofon-Branding.png}"
OUT_ICNS="$ROOT/build/AppIcon.icns"
OUT_LOGO="$ROOT/Sources/DictaFlowUI/Resources/Brand/logo.png"

[ -f "$SOURCE" ] || { echo "branding sheet not found: $SOURCE" >&2; exit 1; }
mkdir -p "$(dirname "$OUT_LOGO")" "$ROOT/build"

python3 - "$SOURCE" "$OUT_ICNS" "$OUT_LOGO" <<'PY'
import os
import subprocess
import sys
import tempfile
from PIL import Image, ImageChops, ImageDraw, ImageFilter

source, icns_path, logo_path = sys.argv[1], sys.argv[2], sys.argv[3]
sheet = Image.open(source).convert("RGB")
W, H = sheet.size

# ------------------------------------------------------------ 1. find the tiles
# Column projection inside the lower band: the tiles are brighter than the backdrop.
band_top, band_bottom = int(H * 0.50), int(H * 0.95)
grey = sheet.convert("L")
band = grey.crop((0, band_top, W, band_bottom))
pixels = band.load()

columns = []
for x in range(band.width):
    lit = 0
    for y in range(band.height):
        if pixels[x, y] > 58:
            lit += 1
    columns.append(lit)

runs, start = [], None
for x, lit in enumerate(columns):
    if lit > 6 and start is None:
        start = x
    elif lit <= 6 and start is not None:
        if x - start > 40:
            runs.append((start, x))
        start = None
if start is not None and band.width - start > 40:
    runs.append((start, band.width))
if not runs:
    sys.exit("no icon tiles found in the sheet")

# Of the five variants the dark one is wanted: the third tile from the left — a dark
# rounded square with the mark knocked out in white. Fall back to the largest tile.
ordered = sorted(runs, key=lambda r: r[0])
tile_left, tile_right = ordered[2] if len(ordered) >= 3 else max(runs, key=lambda r: r[1] - r[0])

rows = [sum(1 for x in range(tile_left, tile_right) if pixels[x, y] > 58)
        for y in range(band.height)]
top_row = next(y for y, lit in enumerate(rows) if lit > 12)
bottom_row = len(rows) - next(y for y, lit in enumerate(reversed(rows)) if lit > 12)

neon_tile = sheet.crop((tile_left, band_top + top_row, tile_right, band_top + bottom_row))
print(f"neon tile: {tile_left},{band_top + top_row} {neon_tile.width}x{neon_tile.height}")

# ------------------------------------------------------------ 2. the app icon
BODY, RADIUS, CANVAS = 824, 185, 1024       # Apple's grid
icon = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
body_image = neon_tile.convert("RGBA").resize((BODY, BODY), Image.LANCZOS)

mask = Image.new("L", (BODY, BODY), 0)
ImageDraw.Draw(mask).rounded_rectangle((0, 0, BODY - 1, BODY - 1), radius=RADIUS, fill=255)
body_image.putalpha(ImageChops.multiply(body_image.getchannel("A"), mask))
body_image = body_image.filter(ImageFilter.UnsharpMask(radius=1.2, percent=40, threshold=2))
icon.alpha_composite(body_image, ((CANVAS - BODY) // 2, (CANVAS - BODY) // 2))

with tempfile.TemporaryDirectory() as tmp:
    iconset = os.path.join(tmp, "AppIcon.iconset")
    os.makedirs(iconset)
    for base in (16, 32, 128, 256, 512):
        for factor, suffix in ((1, ""), (2, "@2x")):
            side = base * factor
            icon.resize((side, side), Image.LANCZOS).save(
                os.path.join(iconset, f"icon_{base}x{base}{suffix}.png")
            )
    subprocess.run(["iconutil", "-c", "icns", iconset, "-o", icns_path], check=True)

# ------------------------------------------------------------ 3. titlebar marks
# White artwork on black: luminance becomes alpha, so the silhouette is exact and the
# glow fades out instead of ending in a hard edge.
# Of the five variants, the bare mark is the one that is white *and* colourless —
# measured on the sheet: neon 0 %, light tile 35 % colour, white-on-dark tile 0 %.
best = None
for left, right in sorted(runs, key=lambda r: r[0]):
    candidate = sheet.crop((left, band_top + top_row, right, band_top + bottom_row))
    sample = list(candidate.resize((60, 60)).getdata())
    total = len(sample)
    white = sum(1 for r, g, b in sample if min(r, g, b) > 170) / total
    colour = sum(1 for r, g, b in sample
                 if max(r, g, b) > 110 and (max(r, g, b) - min(r, g, b)) > 45) / total
    if colour > 0.06 or white < 0.15:
        continue
    if best is None or white > best[0]:
        best = (white, candidate)
if best is None:
    sys.exit("bare white mark not found in the sheet")
white_tile = best[1]
print(f"mark tile: {white_tile.width}x{white_tile.height}, {best[0]*100:.0f}% white")

luma = white_tile.convert("L")
# The tile's black is not pure black and its white is not pure white.
luma = luma.point(lambda v: max(0, min(255, int((v - 10) * 255 / 235))))
box = luma.point(lambda v: 255 if v > 26 else 0).getbbox()
if box is None:
    sys.exit("white mark tile is empty")
luma = luma.crop(box)

TARGET_H = 128          # 30 pt slot, retina crisp
size = (max(1, int(luma.width * TARGET_H / luma.height)), TARGET_H)
luma = luma.resize(size, Image.LANCZOS)

white = Image.new("L", luma.size, 255)
light_mark = Image.merge("RGBA", (white, white, white, luma))
light_mark.save(logo_path)

ink = Image.new("L", luma.size, 26)
dark_mark = Image.merge("RGBA", (ink, ink, ink, luma))
dark_path = os.path.join(os.path.dirname(logo_path), "logo-dark.png")
dark_mark.save(dark_path)

print(f"icon: {icns_path}")
print(f"mark: {logo_path} ({light_mark.width}x{light_mark.height}) + {os.path.basename(dark_path)}")
PY

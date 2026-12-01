#!/bin/bash
# Builds the app icon (.icns) and the titlebar mark from the VoiceForge branding sheet.
#
# The sheet is a dark, neon-lit composition: the mark sits left of the wordmark, and the
# icon variants are in a row below. Because the background is a gradient rather than a
# flat colour, the background is cut out topologically — flood fill from the border
# through dark pixels — so the glow inside the artwork survives while the area around
# it becomes transparent.
#
# usage: Scripts/make-brand.sh [sheet.png]
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SOURCE="${1:-$HOME/Downloads/VoiceForge_ Neon-Diktier-App-Branding.png}"
OUT_ICNS="$ROOT/build/AppIcon.icns"
OUT_LOGO="$ROOT/Sources/DictaFlowUI/Resources/Brand/logo.png"

[ -f "$SOURCE" ] || { echo "branding sheet not found: $SOURCE" >&2; exit 1; }
mkdir -p "$(dirname "$OUT_LOGO")" "$ROOT/build"

python3 - "$SOURCE" "$OUT_ICNS" "$OUT_LOGO" <<'PY'
import os
import subprocess
import sys
import tempfile
from collections import deque

from PIL import Image, ImageChops, ImageDraw, ImageFilter

source, icns_path, logo_path = sys.argv[1], sys.argv[2], sys.argv[3]
sheet = Image.open(source).convert("RGB")
W, H = sheet.size


def luma(r, g, b):
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


# ---------------------------------------------------------------- 1. the mark
# It sits left of the wordmark. Find its bright pixels, keep a tight box plus the glow.
px = sheet.load()
minx, miny, maxx, maxy = W, H, 0, 0
for y in range(int(H * 0.05), int(H * 0.55)):
    for x in range(0, int(W * 0.42)):
        if luma(*px[x, y]) > 70:
            minx, maxx = min(minx, x), max(maxx, x)
            miny, maxy = min(miny, y), max(maxy, y)
if maxx <= minx:
    sys.exit("mark not found on the sheet")

pad = 18
mark = sheet.crop(
    (max(0, minx - pad), max(0, miny - pad), min(W, maxx + pad), min(H, maxy + pad))
).convert("RGBA")

# Background out: flood fill from the border through dark pixels only. Anything the
# artwork encloses stays opaque; the connected dark backdrop around it goes.
width, height = mark.size
data = mark.load()
seen = [[False] * width for _ in range(height)]
queue = deque()
for x in range(width):
    queue.append((x, 0))
    queue.append((x, height - 1))
for y in range(height):
    queue.append((0, y))
    queue.append((width - 1, y))

cut = [[False] * width for _ in range(height)]
while queue:
    x, y = queue.popleft()
    if x < 0 or y < 0 or x >= width or y >= height or seen[y][x]:
        continue
    seen[y][x] = True
    r, g, b, _ = data[x, y]
    if luma(r, g, b) > 42:
        continue
    cut[y][x] = True
    queue.extend(((x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)))

for y in range(height):
    for x in range(width):
        r, g, b, _ = data[x, y]
        data[x, y] = (r, g, b, 0 if cut[y][x] else 255)

# Erode one pixel so the glow rim does not look like a sticker, then feather.
alpha = mark.split()[3].filter(ImageFilter.MinFilter(3)).filter(ImageFilter.GaussianBlur(0.6))
mark.putalpha(alpha)

# Neighbouring waveform bars and the crop edge survive the flood fill as small
# islands. Keep the largest connected piece and drop everything else.
alpha_data = mark.load()
width, height = mark.size
labels = [[0] * width for _ in range(height)]
sizes = [0]
boxes = [(0, 0, 0, 0)]
current = 0
for sy in range(height):
    for sx in range(width):
        if labels[sy][sx] or alpha_data[sx, sy][3] < 60:
            continue
        current += 1
        stack = [(sx, sy)]
        labels[sy][sx] = current
        count = 0
        cminx, cminy, cmaxx, cmaxy = sx, sy, sx, sy
        while stack:
            cx, cy = stack.pop()
            count += 1
            cminx, cminy = min(cminx, cx), min(cminy, cy)
            cmaxx, cmaxy = max(cmaxx, cx), max(cmaxy, cy)
            for nx, ny in ((cx + 1, cy), (cx - 1, cy), (cx, cy + 1), (cx, cy - 1)):
                if 0 <= nx < width and 0 <= ny < height and not labels[ny][nx] \
                        and alpha_data[nx, ny][3] >= 60:
                    labels[ny][nx] = current
                    stack.append((nx, ny))
        sizes.append(count)
        boxes.append((cminx, cminy, cmaxx, cmaxy))

# The mark is several pieces — capsule, document, arcs — joined only by glow, so
# "largest component" would keep just the capsule. Keep everything above a real size
# and drop the pieces that sit on the crop border (waveform bars, sheet edge).
keep = set()
for index in range(1, current + 1):
    minx_, miny_, maxx_, maxy_ = boxes[index]
    touches_border = minx_ <= 1 or miny_ <= 1 or maxx_ >= width - 2 or maxy_ >= height - 2
    if sizes[index] >= 1_200 and (maxx_ - minx_) >= 18 and (maxy_ - miny_) >= 18 \
            and not touches_border:
        keep.add(index)
if keep:
    for y in range(height):
        for x in range(width):
            if labels[y][x] not in keep:
                r, g, b, _ = alpha_data[x, y]
                alpha_data[x, y] = (r, g, b, 0)

box = mark.split()[3].point(lambda v: 255 if v > 60 else 0).getbbox()
mark = mark.crop(box)
TARGET_H = 132
mark = mark.resize((max(1, int(mark.width * TARGET_H / mark.height)), TARGET_H), Image.LANCZOS)
mark.save(logo_path)
print(f"mark: {logo_path} ({mark.width}x{mark.height})")

# ---------------------------------------------------------------- 2. the icon
BODY, RADIUS, CANVAS = 824, 185, 1024
grey = sheet.convert("L")
band_top, band_bottom = int(H * 0.50), int(H * 0.95)
band = grey.crop((0, band_top, W, band_bottom))
pixels = band.load()

columns = [sum(1 for y in range(band.height) if pixels[x, y] > 58) for x in range(band.width)]
runs, start = [], None
for x, lit in enumerate(columns):
    if lit > 6 and start is None:
        start = x
    elif lit <= 6 and start is not None:
        if x - start > 60:
            runs.append((start, x))
        start = None
if start is not None and band.width - start > 60:
    runs.append((start, band.width))
if not runs:
    sys.exit("no icon tile found in the sheet")

left, right = max(runs, key=lambda r: r[1] - r[0])
rows = [sum(1 for x in range(left, right) if pixels[x, y] > 58) for y in range(band.height)]
top = next(y for y, lit in enumerate(rows) if lit > 12)
bottom = len(rows) - next(y for y, lit in enumerate(reversed(rows)) if lit > 12)
tile = sheet.crop((left, band_top + top, right, band_top + bottom))

icon = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
body = tile.convert("RGBA").resize((BODY, BODY), Image.LANCZOS)
mask = Image.new("L", (BODY, BODY), 0)
ImageDraw.Draw(mask).rounded_rectangle((0, 0, BODY - 1, BODY - 1), radius=RADIUS, fill=255)
body.putalpha(ImageChops.multiply(body.getchannel("A"), mask))
icon.alpha_composite(body, ((CANVAS - BODY) // 2, (CANVAS - BODY) // 2))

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

print(f"icon: {icns_path}")
PY

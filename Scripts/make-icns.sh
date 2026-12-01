#!/bin/bash
# Turns one square PNG into an .icns. Used by CI, where the branding sheet with the
# individual variants is not checked in — design/brand/appicon-1024.png is.
set -euo pipefail
SOURCE="${1:-$(cd "$(dirname "$0")/.." && pwd)/design/brand/appicon-1024.png}"
OUT="${2:-$(cd "$(dirname "$0")/.." && pwd)/build/AppIcon.icns}"
[ -f "$SOURCE" ] || { echo "icon not found: $SOURCE" >&2; exit 1; }
mkdir -p "$(dirname "$OUT")"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
ICONSET="$TMP/AppIcon.iconset"
mkdir -p "$ICONSET"
for base in 16 32 128 256 512; do
    sips -z $base $base "$SOURCE" --out "$ICONSET/icon_${base}x${base}.png" >/dev/null
    dbl=$((base * 2))
    sips -z $dbl $dbl "$SOURCE" --out "$ICONSET/icon_${base}x${base}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$OUT"
echo "icon: $OUT"

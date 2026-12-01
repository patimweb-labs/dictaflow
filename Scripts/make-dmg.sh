#!/bin/bash
# Builds a DMG that opens as a window with the app and a shortcut to /Applications.
#
# No third-party tooling: hdiutil ships with macOS, so this runs anywhere a Mac does,
# including a GitHub runner. The app is signed before it is packed, never after.
#
# usage: Scripts/make-dmg.sh [version] [certificate-name]
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${1:-${VERSION:-0.1.0}}"
APP_NAME="DictaFlow"
APP="$ROOT/build/$APP_NAME.app"
OUT="$ROOT/build/$APP_NAME-$VERSION.dmg"
STAGE="$ROOT/build/dmg"

[ -d "$APP" ] || { echo "missing $APP — run Scripts/make-app.sh release first" >&2; exit 1; }

rm -rf "$STAGE" "$OUT"
mkdir -p "$STAGE"
ditto "$APP" "$STAGE/$APP_NAME.app"
ln -s /Applications "$STAGE/Applications"

# A DMG is read-only once mounted, so the licence and notice belong inside the app
# bundle (make-app.sh puts them there) — nothing extra to show here.

hdiutil create \
    -volname "$APP_NAME" \
    -srcfolder "$STAGE" \
    -fs HFS+ \
    -format UDZO \
    -imagekey zlib-level=9 \
    -quiet \
    "$OUT"

hdiutil verify -quiet "$OUT" && echo "verified: $OUT"
shasum -a 256 "$OUT" | tee "$OUT.sha256"
du -h "$OUT" | cut -f1 | xargs -I{} echo "size: {}"

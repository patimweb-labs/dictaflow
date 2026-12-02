#!/bin/bash
# Builds the AppImage. Run from the repo root after `cargo build --release` in linux/.
#
# The speech engine is linked statically into the binaries, so the AppImage only
# carries the two binaries, the desktop file and the icon. GTK4/libadwaita and
# ALSA are taken from the host — bundling GTK into an AppImage duplicates the
# whole desktop stack.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
VERSION="${VERSION:-0.1.0}"
WORK="$ROOT/build/appimage"
APPDIR="$WORK/DictaFlow.AppDir"

rm -rf "$WORK"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications" \
         "$APPDIR/usr/share/icons/hicolor/512x512/apps"

install -Dm755 "$ROOT/linux/target/release/dictaflow-gtk" "$APPDIR/usr/bin/dictaflow-gtk"
install -Dm755 "$ROOT/linux/target/release/dictaflow" "$APPDIR/usr/bin/dictaflow"

# appimagetool insists on the desktop file and the icon at the AppDir root.
install -Dm644 "$ROOT/linux/packaging/com.patimweb.DictaFlow.desktop" \
    "$APPDIR/usr/share/applications/com.patimweb.DictaFlow.desktop"
cp "$APPDIR/usr/share/applications/com.patimweb.DictaFlow.desktop" \
   "$APPDIR/com.patimweb.DictaFlow.desktop"
install -Dm644 "$ROOT/design/brand/appicon-512.png" \
    "$APPDIR/usr/share/icons/hicolor/512x512/apps/com.patimweb.DictaFlow.png"
cp "$APPDIR/usr/share/icons/hicolor/512x512/apps/com.patimweb.DictaFlow.png" \
   "$APPDIR/com.patimweb.DictaFlow.png"
ln -sf "com.patimweb.DictaFlow.png" "$APPDIR/.DirIcon"

cat > "$APPDIR/AppRun" <<'RUN'
#!/bin/bash
HERE="$(dirname "$(readlink -f "$0")")"
export PATH="$HERE/usr/bin:$PATH"
exec "$HERE/usr/bin/dictaflow-gtk" "$@"
RUN
chmod +x "$APPDIR/AppRun"

# appimagetool is fetched, not assumed: CI has no desktop integration for it.
TOOL="$WORK/appimagetool.AppImage"
if [ ! -x "$TOOL" ]; then
    curl -sL "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage" -o "$TOOL"
    chmod +x "$TOOL"
fi

VERSION="$VERSION" ARCH=x86_64 "$TOOL" --appimage-extract-and-run "$APPDIR" \
    "$ROOT/build/DictaFlow-$VERSION-x86_64.AppImage"
echo "appimage: $ROOT/build/DictaFlow-$VERSION-x86_64.AppImage"

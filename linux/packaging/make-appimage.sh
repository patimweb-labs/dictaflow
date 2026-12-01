#!/bin/bash
# Builds the AppImage. Run from the repo root after `cargo build --release` in linux/.
#
# The AppImage carries the sherpa-onnx binary and its libraries, so the app works on a
# machine without anything installed. GTK4 and ALSA are taken from the host — that is
# the one dependency we do not bundle, because mixing GTK into an AppImage duplicates
# the whole desktop stack.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
VERSION="${VERSION:-0.1.0}"
WORK="$ROOT/build/appimage"
APPDIR="$WORK/DictaFlow.AppDir"
SHERPA_URL="https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.3/sherpa-onnx-v2.0.3-linux-x64-shared-no-tts.tar.bz2"

rm -rf "$WORK"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib" "$APPDIR/usr/share/applications" \
         "$APPDIR/usr/share/icons/hicolor/1024x1024/apps" "$WORK/sherpa"

install -Dm755 "$ROOT/linux/target/release/dictaflow-gtk" "$APPDIR/usr/bin/dictaflow-gtk"
install -Dm755 "$ROOT/linux/target/release/dictaflow" "$APPDIR/usr/bin/dictaflow"
# appimagetool insists on the desktop file and the icon at the AppDir root.
install -Dm644 "$ROOT/linux/packaging/com.patimweb.DictaFlow.desktop" \
    "$APPDIR/usr/share/applications/com.patimweb.DictaFlow.desktop"
cp "$APPDIR/usr/share/applications/com.patimweb.DictaFlow.desktop" \
   "$APPDIR/com.patimweb.DictaFlow.desktop"
install -Dm644 "$ROOT/design/brand/appicon-1024.png" \
    "$APPDIR/usr/share/icons/hicolor/1024x1024/apps/com.patimweb.DictaFlow.png"

if [ ! -f "$WORK/sherpa.tar.bz2" ]; then
    curl -sL "$SHERPA_URL" -o "$WORK/sherpa.tar.bz2"
fi
tar -xjf "$WORK/sherpa.tar.bz2" -C "$WORK/sherpa"
cp -r "$WORK"/sherpa/sherpa-onnx-*/bin/* "$APPDIR/usr/bin/"
cp -r "$WORK"/sherpa/sherpa-onnx-*/lib/* "$APPDIR/usr/lib/" 2>/dev/null || true

cat > "$APPDIR/AppRun" <<'RUN'
#!/bin/bash
HERE="$(dirname "$(readlink -f "$0")")"
export LD_LIBRARY_PATH="$HERE/usr/lib:$LD_LIBRARY_PATH"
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
cp "$APPDIR/usr/share/icons/hicolor/1024x1024/apps/com.patimweb.DictaFlow.png" \
   "$APPDIR/com.patimweb.DictaFlow.png"
ln -sf "com.patimweb.DictaFlow.png" "$APPDIR/.DirIcon"
VERSION="$VERSION" ARCH=x86_64 "$TOOL" --appimage-extract-and-run "$APPDIR" \
    "$ROOT/build/DictaFlow-$VERSION-x86_64.AppImage"
echo "appimage: $ROOT/build/DictaFlow-$VERSION-x86_64.AppImage"

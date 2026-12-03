#!/bin/bash
# Baut das AppImage. Vom Repo-Wurzelverzeichnis nach `cargo build --release -p
# dictaflow-fenster` ausführen. Die Spracherkennung (sherpa-onnx) ist statisch
# eingelinkt, das AppImage trägt also nur das Binary, die Desktop-Datei und die
# Icons; X11/Wayland, ALSA und DBus kommen vom Host. Auch libpipewire-0.3.so.0
# kommt vom Host: cpal bindet sein PipeWire-Backend (Systemton der Gespräche)
# fest ein (DT_NEEDED, kein dlopen) — ohne PipeWire startet das Binary nicht.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
VERSION="${VERSION:-0.2.0}"
BIN="$ROOT/target/release/dictaflow"
WORK="$ROOT/build/appimage"
APPDIR="$WORK/DictaFlow.AppDir"
DESKTOP="com.patimweb.DictaFlow"

[ -x "$BIN" ] || { echo "missing $BIN — cargo build --release -p dictaflow-fenster first" >&2; exit 1; }

rm -rf "$WORK"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications" \
         "$APPDIR/usr/share/icons/hicolor"

install -Dm755 "$BIN" "$APPDIR/usr/bin/dictaflow"
install -Dm644 "$ROOT/packaging/linux/$DESKTOP.desktop" \
    "$APPDIR/usr/share/applications/$DESKTOP.desktop"
# appimagetool verlangt Desktop-Datei und Icon im AppDir-Wurzelverzeichnis.
cp "$APPDIR/usr/share/applications/$DESKTOP.desktop" "$APPDIR/$DESKTOP.desktop"

# hicolor-Größen aus packaging/icons.
for g in 16 32 48 64 128 256 512; do
    install -Dm644 "$ROOT/packaging/icons/dictaflow-$g.png" \
        "$APPDIR/usr/share/icons/hicolor/${g}x${g}/apps/$DESKTOP.png"
done
cp "$APPDIR/usr/share/icons/hicolor/256x256/apps/$DESKTOP.png" "$APPDIR/$DESKTOP.png"
ln -sf "$DESKTOP.png" "$APPDIR/.DirIcon"

cat > "$APPDIR/AppRun" <<'RUN'
#!/bin/bash
HERE="$(dirname "$(readlink -f "$0")")"
export PATH="$HERE/usr/bin:$PATH"
exec "$HERE/usr/bin/dictaflow" "$@"
RUN
chmod +x "$APPDIR/AppRun"

# appimagetool wird geholt statt vorausgesetzt (CI hat keine Desktop-Anbindung).
TOOL="$WORK/appimagetool.AppImage"
if [ ! -x "$TOOL" ]; then
    curl -sL "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage" -o "$TOOL"
    chmod +x "$TOOL"
fi

VERSION="$VERSION" ARCH=x86_64 "$TOOL" --appimage-extract-and-run "$APPDIR" \
    "$ROOT/build/DictaFlow-$VERSION-x86_64.AppImage"
echo "appimage: $ROOT/build/DictaFlow-$VERSION-x86_64.AppImage"

#!/bin/bash
# Baut ein .deb mit dpkg-deb (kein cargo-deb nötig). Vom Repo-Wurzelverzeichnis
# nach `cargo build --release -p dictaflow-fenster` ausführen.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
VERSION="${VERSION:-0.2.0}"
BIN="$ROOT/target/release/dictaflow"
WORK="$ROOT/build/deb"
PKG="dictaflow"
DESKTOP="com.patimweb.DictaFlow"
OUT="$ROOT/build/DictaFlow-$VERSION-x86_64.deb"

[ -x "$BIN" ] || { echo "missing $BIN — cargo build --release -p dictaflow-fenster first" >&2; exit 1; }

rm -rf "$WORK"
mkdir -p "$WORK/$PKG/DEBIAN" "$WORK/$PKG/usr/bin" \
         "$WORK/$PKG/usr/share/applications" \
         "$WORK/$PKG/usr/share/icons/hicolor" \
         "$WORK/$PKG/usr/share/doc/$PKG"

install -Dm755 "$BIN" "$WORK/$PKG/usr/bin/dictaflow"
install -Dm644 "$ROOT/packaging/linux/$DESKTOP.desktop" \
    "$WORK/$PKG/usr/share/applications/$DESKTOP.desktop"
for g in 16 32 48 64 128 256 512; do
    install -Dm644 "$ROOT/packaging/icons/dictaflow-$g.png" \
        "$WORK/$PKG/usr/share/icons/hicolor/${g}x${g}/apps/$DESKTOP.png"
done

# dpkg verlangt Kleinbuchstaben und gültige Felder; der Dateiname darf abweichen.
# libpipewire-0.3-0 ist kein optionaler Zusatz: das PipeWire-Backend von cpal
# (Systemton der Gespräche) wird über pipewire-sys fest eingelinkt, das Binary
# trägt also libpipewire-0.3.so.0 als DT_NEEDED und startet ohne die Bibliothek
# nicht. cpal lädt sie nicht per dlopen nach.
cat > "$WORK/$PKG/DEBIAN/control" <<CONTROL
Package: $PKG
Version: $VERSION
Section: utils
Priority: optional
Architecture: amd64
Depends: libc6 (>= 2.34), libasound2, libpipewire-0.3-0, libxkbcommon0, libwayland-client0, libx11-6, libxrandr2, libxcb1, libgl1, libegl1, libdbus-1-3
Maintainer: Patrick Weppelmann <dictaflow@weppelmann.de>
Description: Lokales Diktat (Push-to-Talk)
 DictaFlow wandelt Sprache vollständig lokal in Text um. Das Sprachmodell
 (Parakeet TDT 0.6B über sherpa-onnx) rechnet auf diesem Rechner; kein Audio
 verlässt das Gerät.
CONTROL

cp "$ROOT/LICENSE" "$WORK/$PKG/usr/share/doc/$PKG/copyright"
# Debian verlangt ein gzip-komprimiertes changelog.
{
    echo "dictaflow ($VERSION) unstable; urgency=low"
    echo ""
    echo "  * Lokales Diktat, Push-to-Talk, Verlauf."
    echo ""
    echo " -- Patrick Weppelmann <dictaflow@weppelmann.de>  $(date -R)"
} | gzip -9n > "$WORK/$PKG/usr/share/doc/$PKG/changelog.gz"

dpkg-deb --build --root-owner-group "$WORK/$PKG" "$OUT"
echo "deb: $OUT"

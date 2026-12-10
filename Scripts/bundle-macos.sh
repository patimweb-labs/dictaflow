#!/bin/bash
# Baut Tonfeder.app aus dem Rust-Workspace (crates/fenster) samt Swift-Brücke
# und PhononCoreML. Die Bündel-ID bleibt `de.weppelmann.phonondiktat` (wie in der
# Swift- und DictaFlow-Zeit): macOS erkennt die App wieder, Freigaben, Autostart
# und die Intune-Zuordnung bleiben. Nicht ändern.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP="$ROOT/build/Tonfeder.app"
cd "$ROOT"

# Homebrews älteres cargo überdeckt sonst rustup.
if [ -x "$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin/cargo" ]; then
    export PATH="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$PATH"
fi
cargo build --release -p tonfeder-fenster
BRUECKE="$ROOT/crates/erkennung/phonon-bruecke/.build/release"

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Frameworks" "$APP/Contents/Resources"
cp "$ROOT/target/release/tonfeder" "$APP/Contents/MacOS/Tonfeder"
cp "$BRUECKE/libPhononBruecke.dylib" "$APP/Contents/Frameworks/"
ditto "$ROOT/Vendor/PhononCoreML.xcframework/macos-arm64/PhononCoreML.framework" \
      "$APP/Contents/Frameworks/PhononCoreML.framework"
# Den Build-Ordner aus dem Suchpfad nehmen: im Bündel zählt nur Frameworks/.
install_name_tool -delete_rpath "$BRUECKE" "$APP/Contents/MacOS/Tonfeder" 2>/dev/null || true
install_name_tool -add_rpath "@loader_path" "$APP/Contents/Frameworks/libPhononBruecke.dylib" 2>/dev/null || true

MODEL_DIR="$HOME/Library/Application Support/PhononDiktat/Models/Phonon-2.5-CoreML"
for f in NOTICE LICENSE-WEIGHTS-CC-BY-4.0.txt LICENSE-RUNTIME-Apache-2.0.txt; do
    [ -f "$MODEL_DIR/$f" ] && cp "$MODEL_DIR/$f" "$APP/Contents/Resources/"
done
cp "$ROOT/crates/oberflaeche/schriften/OFL.txt" "$APP/Contents/Resources/OFL-InterTight.txt"
cp "$ROOT/crates/oberflaeche/icons/LUCIDE-LICENSE.txt" "$APP/Contents/Resources/"

# App-Icon aus assets/icon-dunkel-innen.png (randloses Quadrat, macOS maskiert
# selbst): sips + iconutil, keine externen Abhängigkeiten. Die frühere
# Scripts/make-icns.sh (Swift-Ära) ist mit der alten App entfallen.
ICON_SRC="$ROOT/assets/icon-dunkel-innen.png"
ICONSET="$(mktemp -d)"
mkdir -p "$ICONSET/AppIcon.iconset" "$ROOT/build"
for base in 16 32 128 256 512; do
    sips -z $base $base "$ICON_SRC" --out "$ICONSET/AppIcon.iconset/icon_${base}x${base}.png" >/dev/null
    dbl=$((base * 2))
    sips -z $dbl $dbl "$ICON_SRC" --out "$ICONSET/AppIcon.iconset/icon_${base}x${base}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET/AppIcon.iconset" -o "$ROOT/build/AppIcon.icns"
rm -rf "$ICONSET"
cp "$ROOT/build/AppIcon.icns" "$APP/Contents/Resources/AppIcon.icns"

VERSION="$(grep -m1 '^version' "$ROOT/Cargo.toml" | cut -d'"' -f2)"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Tonfeder</string>
    <key>CFBundleDisplayName</key><string>Tonfeder</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>CFBundleExecutable</key><string>Tonfeder</string>
    <key>CFBundleIdentifier</key><string>de.weppelmann.phonondiktat</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$VERSION</string>
    <key>CFBundleVersion</key><string>1</string>
    <key>LSMinimumSystemVersion</key><string>15.0</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
    <key>NSMicrophoneUsageDescription</key>
    <string>Tonfeder nimmt dein Mikrofon auf, um Sprache lokal in Text umzuwandeln. Die Aufnahme bleibt auf diesem Mac.</string>
    <key>NSAudioCaptureUsageDescription</key>
    <string>Tonfeder schneidet den Ton des Rechners mit, um Gespräche mitzuschreiben und Echo aus dem Mikrofon zu entfernen. Alles bleibt auf diesem Mac.</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSSupportsAutomaticTermination</key><false/>
</dict>
</plist>
PLIST

# Immer dasselbe eigene Zertifikat „Tonfeder“ (selbst erstellt, 20 Jahre):
# macOS erkennt die App dann an Kennung + Zertifikat statt an der Prüfsumme
# der Datei, und die Freigaben (Bedienungshilfen, Mikrofon, Audioaufnahme)
# bleiben über Updates erhalten. Die CI holt es aus den GitHub-Secrets
# MACOS_ZERT_P12 / MACOS_ZERT_PASSWORT. „-p codesigning“ ohne „-v“: das
# selbst erstellte Zertifikat gilt als nicht vertrauenswürdig, signiert aber.
IDENTITY="${TONFEDER_SIGNATUR:-Tonfeder}"
# Alte Zertifikate aus der DictaFlow-Zeit signieren weiter (gleicher Schlüssel),
# damit die CI ihr vorhandenes Zertifikat weiter nutzt. Erst das neue, dann das
# alte Zertifikat versuchen; beides nicht da → ad-hoc.
if ! security find-identity -p codesigning 2>/dev/null | grep -q "\"$IDENTITY\""; then
    IDENTITY="DictaFlow"
fi
if ! security find-identity -p codesigning 2>/dev/null | grep -q "\"$IDENTITY\""; then
    IDENTITY="-"
    echo "  Hinweis: ad-hoc signiert — macOS vergisst die Freigaben bei jedem Build."
fi
codesign --force --sign "$IDENTITY" "$APP/Contents/Frameworks/PhononCoreML.framework" 2>&1 | sed 's/^/  /'
codesign --force --sign "$IDENTITY" "$APP/Contents/Frameworks/libPhononBruecke.dylib" 2>&1 | sed 's/^/  /'
codesign --force --sign "$IDENTITY" "$APP" 2>&1 | sed 's/^/  /'
codesign --verify --verbose=2 "$APP" 2>&1 | sed 's/^/  /'
# Dock und Finder sollen das neue Icon sofort zeigen, nicht das zwischengespeicherte.
touch "$APP"
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$APP" 2>/dev/null || true
echo "gebaut: $APP"

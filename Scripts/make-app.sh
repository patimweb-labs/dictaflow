#!/bin/bash
# Assembles DictaFlow.app from the SwiftPM build — no Xcode project needed.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP="$ROOT/build/DictaFlow.app"
CONFIG="${1:-release}"

cd "$ROOT"
swift build -c "$CONFIG" --product DictaFlow
BIN="$(swift build -c "$CONFIG" --show-bin-path)"

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Frameworks" "$APP/Contents/Resources"

cp "$BIN/DictaFlow" "$APP/Contents/MacOS/DictaFlow"

# The runtime ships as a dynamic framework; ship it inside the bundle and point
# the executable at the bundle-relative copy instead of the build directory.
ditto "$ROOT/Vendor/PhononCoreML.xcframework/macos-arm64/PhononCoreML.framework" \
      "$APP/Contents/Frameworks/PhononCoreML.framework"
install_name_tool -add_rpath "@executable_path/../Frameworks" \
    "$APP/Contents/MacOS/DictaFlow" 2>/dev/null || true

# SwiftPM resource bundles (the fonts used by the design)
for bundle in "$BIN"/*.bundle; do
    [ -d "$bundle" ] && cp -R "$bundle" "$APP/Contents/Resources/"
done

# Attribution required by CC-BY-4.0 (weights) and Apache-2.0 (runtime).
MODEL_DIR="$HOME/Library/Application Support/DictaFlow/Models/Phonon-2.5-CoreML"
for f in NOTICE LICENSE-WEIGHTS-CC-BY-4.0.txt LICENSE-RUNTIME-Apache-2.0.txt; do
    [ -f "$MODEL_DIR/$f" ] && cp "$MODEL_DIR/$f" "$APP/Contents/Resources/"
done
cat > "$APP/Contents/Resources/ATTRIBUTION.txt" <<'TXT'
DictaFlow — local speech to text.

macOS build uses Core ML on the Neural Engine; the Linux build (same repo)
runs the same Parakeet model family through sherpa-onnx on the CPU.

Speech model: Phonon-2.5 Core ML by Fermion Research
  https://huggingface.co/FermionResearch/Phonon-2.5-CoreML
  weights CC-BY-4.0, derived from NVIDIA parakeet-tdt-0.6b-v3
  runtime Apache-2.0

Audio never leaves this Mac. The only network access is the one-time
model download on first start.
TXT

# The full branding sheet normally makes the icon; CI only has the exported PNG.
if [ ! -f "$ROOT/build/AppIcon.icns" ]; then
    if [ -f "$HOME/Downloads/DictaFlow_ Neon-Mikrofon-Branding.png" ]; then
        "$ROOT/Scripts/make-icon.sh"
    else
        "$ROOT/Scripts/make-icns.sh"
    fi
fi
cp "$ROOT/build/AppIcon.icns" "$APP/Contents/Resources/AppIcon.icns"

cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>DictaFlow</string>
    <key>CFBundleDisplayName</key><string>DictaFlow</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>CFBundleExecutable</key><string>DictaFlow</string>
    <key>CFBundleIdentifier</key><string>de.weppelmann.dictaflow</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>0.1.0</string>
    <key>CFBundleVersion</key><string>1</string>
    <key>LSMinimumSystemVersion</key><string>15.0</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
    <key>NSHumanReadableCopyright</key><string>Weights CC-BY-4.0 Fermion Research / NVIDIA. Runtime Apache-2.0.</string>
    <key>NSMicrophoneUsageDescription</key>
    <string>DictaFlow nimmt dein Mikrofon auf, um Sprache lokal in Text umzuwandeln. Die Aufnahme bleibt auf diesem Mac.</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSSupportsAutomaticTermination</key><false/>
</dict>
</plist>
PLIST

# Sign inside out: the framework keeps its own seal, then the app bundle.
# A stable self-signed identity (Scripts/make-signing-identity.sh) keeps the
# Accessibility grant alive across rebuilds; ad-hoc would invalidate it every time.
# Either name works: the certificate identifies us, not the product name. Keeping the
# old one alive avoids a keychain password dialog on every rename.
IDENTITY="DictaFlow Dev"
if ! security find-identity -v -p codesigning 2>/dev/null | grep -q "$IDENTITY"; then
    IDENTITY="VoiceForge Dev"
fi
if ! security find-identity -v -p codesigning 2>/dev/null | grep -q "$IDENTITY"; then
    IDENTITY="-"
    echo "  note: signing ad-hoc — macOS will forget the Accessibility grant on each rebuild."
    echo "        run Scripts/make-signing-identity.sh once to get a stable identity."
fi
codesign --force --sign "$IDENTITY" "$APP/Contents/Frameworks/PhononCoreML.framework" 2>&1 | sed 's/^/  /'
codesign --force --sign "$IDENTITY" "$APP" 2>&1 | sed 's/^/  /'
codesign --verify --verbose=2 "$APP" 2>&1 | sed 's/^/  /' 
echo "built: $APP"

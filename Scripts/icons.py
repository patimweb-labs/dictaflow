#!/usr/bin/env python3
"""Erzeugt alle App-Icons aus assets/icon-dunkel-quelle.png (der Achteck-Kachel
aus assets/icon.svg, Stil „Stempel“, quiver-Farben). Die abgeschrägten Ecken
kommen aus der Quelle; für macOS liegt das Achteck eingerückt (824 px) auf
transparentem Grund, damit die Squircle-Maske die Form nicht rund macht.
Neu erzeugen, wenn sich die Marke ändert: `python3 Scripts/icon-zeichnen.py`, danach dieses Skript.

    python3 Scripts/icons.py
"""
import os, subprocess, tempfile
from PIL import Image, ImageFilter

WURZEL = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
QUELLE = os.path.join(WURZEL, "assets/icon-dunkel-quelle.png")
# Das randlose Quadrat für macOS, das die Form (Squircle) selbst darüberlegt.
INNEN = os.path.join(WURZEL, "assets/icon-dunkel-innen.png")


def kachel(groesse: int) -> Image.Image:
    """Das Icon in `groesse`; die abgeschrägten Ecken kommen aus der Quelle."""
    roh = Image.open(QUELLE).convert("RGBA")
    gross = roh.resize((groesse * 2, groesse * 2), Image.LANCZOS)
    if groesse >= 256:
        r, g, b, a = gross.split()
        rgb = Image.merge("RGB", (r, g, b)).filter(
            ImageFilter.UnsharpMask(radius=2, percent=60, threshold=2)
        )
        gross = Image.merge("RGBA", (*rgb.split(), a))
    return gross.resize((groesse, groesse), Image.LANCZOS)


def mac_icon(groesse: int) -> Image.Image:
    """macOS: das eingerückte Achteck (durchsichtige Ecken bleiben erhalten);
    das System legt seine Squircle-Maske darüber, das Achteck bleibt Achteck."""
    roh = Image.open(INNEN).convert("RGBA")
    bild = roh.resize((groesse * 2, groesse * 2), Image.LANCZOS)
    if groesse >= 256:
        r, g, b, a = bild.split()
        rgb = Image.merge("RGB", (r, g, b)).filter(
            ImageFilter.UnsharpMask(radius=2, percent=60, threshold=2)
        )
        bild = Image.merge("RGBA", (*rgb.split(), a))
    return bild.resize((groesse, groesse), Image.LANCZOS)


def main() -> None:
    # Marke im Fenster und Fenstersymbol.
    kachel(256).save(os.path.join(WURZEL, "crates/oberflaeche/icons/appicon.png"))
    # Linux: hicolor-Größen.
    for g in (16, 32, 48, 64, 128, 256, 512):
        kachel(g).save(os.path.join(WURZEL, f"packaging/icons/dictaflow-{g}.png"))
    # macOS: .icns über iconutil.
    with tempfile.TemporaryDirectory() as tmp:
        satz = os.path.join(tmp, "AppIcon.iconset")
        os.makedirs(satz)
        for g in (16, 32, 128, 256, 512):
            mac_icon(g).save(os.path.join(satz, f"icon_{g}x{g}.png"))
            mac_icon(g * 2).save(os.path.join(satz, f"icon_{g}x{g}@2x.png"))
        os.makedirs(os.path.join(WURZEL, "build"), exist_ok=True)
        subprocess.run(["iconutil", "-c", "icns", satz, "-o", os.path.join(WURZEL, "build/AppIcon.icns")], check=True)
        # Fenstersymbol für eframe: so, wie macOS das Icon im Dock zeigt. Dafür
        # braucht es ein vollständiges Bündel (mit Programmdatei) — sonst malt
        # macOS ein Verbotszeichen darüber. Also das gebaute Bündel kopieren.
        gebaut = os.path.join(WURZEL, "build/DictaFlow.app")
        if os.path.isdir(gebaut):
            app = os.path.join(tmp, "DictaFlow.app")
            subprocess.run(["cp", "-R", gebaut, app], check=True)
            subprocess.run(["cp", os.path.join(WURZEL, "build/AppIcon.icns"), os.path.join(app, "Contents/Resources/AppIcon.icns")], check=True)
            subprocess.run(["swift", os.path.join(WURZEL, "Scripts/dock-icon.swift"), app,
                            os.path.join(WURZEL, "crates/oberflaeche/icons/dock.png")], check=True)
        else:
            print("Hinweis: erst Scripts/bundle-macos.sh, dann icons.py erneut — für dock.png.")
    print("Icons erzeugt.")


if __name__ == "__main__":
    main()

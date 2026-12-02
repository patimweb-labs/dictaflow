#!/usr/bin/env python3
"""Erzeugt packaging/icons/dictaflow.ico aus dictaflow-256.png (für Inno Setup).

Windows verlangt ein .ico mit mehreren Größen; Pillow baut es aus dem 256er PNG.

    python3 Scripts/make-ico.py
"""
import os

from PIL import Image

WURZEL = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
QUELLE = os.path.join(WURZEL, "packaging", "icons", "dictaflow-256.png")
ZIEL = os.path.join(WURZEL, "packaging", "icons", "dictaflow.ico")


def main() -> None:
    bild = Image.open(QUELLE).convert("RGBA")
    groessen = [16, 24, 32, 48, 64, 128, 256]
    bild.save(ZIEL, format="ICO", sizes=[(g, g) for g in groessen])
    print(f"geschrieben: {ZIEL}")


if __name__ == "__main__":
    main()

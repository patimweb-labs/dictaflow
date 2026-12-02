#!/usr/bin/env python3
"""Erzeugt die Icon-Rasterdateien aus assets/icon.svg (Stil „Stempel“, quiver-Farben).

Aus der SVG entstehen:
  assets/icon-dunkel-quelle.png  1024, Achteck-Kachel (Ecken durchsichtig)
  assets/icon-dunkel-innen.png   1024, Achteck mit 824 px Inhalt für macOS
  packaging/icons/leiste.png     Menüleisten-Symbol, monochrome Silhouette
  assets/icon-vorschau.png       Vorschaubild mehrerer Größen

Danach `python3 Scripts/icons.py` laufen lassen (AppIcon.icns, Linux-PNGs,
appicon.png, dock.png).

    python3 Scripts/icon-svg.py
"""
import os
import tempfile
import shutil
import subprocess

from PIL import Image

WURZEL = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SVG = os.path.join(WURZEL, "assets/icon.svg")
QUELLE = os.path.join(WURZEL, "assets/icon-dunkel-quelle.png")
INNEN = os.path.join(WURZEL, "assets/icon-dunkel-innen.png")
LEISTE = os.path.join(WURZEL, "packaging/icons/leiste.png")
VORSCHAU = os.path.join(WURZEL, "assets/icon-vorschau.png")

# Menüleiste: dieselbe Zeichnung wie im Icon, aber schwarz (macOS-Vorlage).
LEISTE_SVG = """<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">
  <g fill="none" stroke="#000000" stroke-linecap="round">
    <path d="M 150 150 Q 104 210 150 270" stroke-width="14"/>
    <path d="M 124 172 Q 84 210 124 248" stroke-width="12"/>
    <path d="M 344 178 V 242" stroke-width="10"/>
    <path d="M 354 178 H 414" stroke-width="10"/>
    <path d="M 354 210 H 414" stroke-width="10"/>
    <path d="M 354 242 H 394" stroke-width="10"/>
    <rect x="186" y="126" width="140" height="164" rx="70" stroke-width="10"/>
    <path d="M 202 182 H 310" stroke-width="8"/>
    <path d="M 202 238 H 310" stroke-width="8"/>
    <path d="M 176 150 V 300 A 80 80 0 0 0 336 300 V 150" stroke-width="14"/>
    <path d="M 202 380 H 310" stroke-width="16"/>
  </g>
  <polygon points="256,194 270,210 256,226 242,210" fill="#000000"/>
</svg>"""


def rsvg(svg_pfad: str, ziel: str, groesse: int) -> None:
    """Rendert ein SVG über rsvg-convert in `groesse`×`groesse` Pixel."""
    rsvg = shutil.which("rsvg-convert") or "/Users/patrickweppelmann/brew/bin/rsvg-convert"
    subprocess.run(
        [rsvg, "-w", str(groesse), "-h", str(groesse), "-o", ziel, svg_pfad],
        check=True,
    )


def quelle_erzeugen() -> None:
    """Achteck-Kachel (durchsichtige Ecken) aus der SVG-Quelle."""
    rsvg(SVG, QUELLE, 1024)


def innen_erzeugen() -> None:
    """Achteck für macOS: 824 px Inhalt auf transparentem 1024er-Raster.

    macOS legt seine Squircle-Maske über das Icon. Ein randloses Quadrat würde
    rund maskiert; das eingerückte Achteck bleibt dagegen als Achteck sichtbar —
    die abgeschrägten Ecken sind durchsichtig."""
    quelle = Image.open(QUELLE).convert("RGBA")
    box = quelle.split()[3].getbbox()
    if box is None:
        raise SystemExit("innen: Kachel leer")
    kachel = quelle.crop(box)
    ziel = 824
    faktor = min(ziel / kachel.width, ziel / kachel.height)
    kachel = kachel.resize(
        (max(1, round(kachel.width * faktor)), max(1, round(kachel.height * faktor))),
        Image.LANCZOS,
    )
    leinwand = Image.new("RGBA", (1024, 1024), (0, 0, 0, 0))
    leinwand.paste(kachel, ((1024 - kachel.width) // 2, (1024 - kachel.height) // 2), kachel)
    leinwand.save(INNEN)


def leiste_erzeugen() -> None:
    """Menüleiste: nur die Zeichnung, schwarz, Rest durchsichtig (macOS-Vorlage)."""
    with tempfile.TemporaryDirectory() as tmp:
        mono = os.path.join(tmp, "leiste.svg")
        with open(mono, "w", encoding="utf-8") as f:
            f.write(LEISTE_SVG)
        roh = os.path.join(tmp, "leiste-512.png")
        rsvg(mono, roh, 512)
        bild = Image.open(roh).convert("RGBA")
        # Schwarze Silhouette: Alpha ist die Helligkeit der (schwarzen) Zeichnung.
        alpha = bild.split()[3]
        sil = Image.merge("RGBA", (Image.new("L", bild.size, 0),) * 3 + (alpha,))
        box = alpha.point(lambda v: 255 if v > 24 else 0).getbbox()
        if box is None:
            raise SystemExit("leiste: Zeichnung leer")
        sil = sil.crop(box)
        # In ein 44×44-Feld passen (22 pt @2x), etwas Luft lassen.
        ziel = 40
        faktor = min(ziel / sil.width, ziel / sil.height)
        sil = sil.resize(
            (max(1, round(sil.width * faktor)), max(1, round(sil.height * faktor))),
            Image.LANCZOS,
        )
        feld = Image.new("RGBA", (44, 44), (0, 0, 0, 0))
        feld.paste(sil, ((44 - sil.width) // 2, (44 - sil.height) // 2), sil)
        feld.save(LEISTE)


def vorschau_erzeugen() -> None:
    """Ein Bild mit mehreren Größen, damit 32 px prüfbar sind."""
    quelle = Image.open(QUELLE).convert("RGBA")
    groessen = [512, 256, 128, 64, 32, 16]
    zelle = 560
    flaeche = Image.new("RGBA", (zelle * len(groessen), zelle + 60), (24, 26, 34, 255))
    for i, g in enumerate(groessen):
        kachel = Image.new("RGBA", (zelle, zelle), (40, 43, 54, 255))
        klein = quelle.resize((g, g), Image.LANCZOS)
        kachel.paste(klein, ((zelle - g) // 2, (zelle - g) // 2), klein)
        flaeche.paste(kachel, (i * zelle, 0), kachel)
    flaeche.convert("RGB").save(VORSCHAU)


def main() -> None:
    quelle_erzeugen()
    innen_erzeugen()
    leiste_erzeugen()
    vorschau_erzeugen()
    print(f"quelle:   {QUELLE}")
    print(f"innen:    {INNEN}")
    print(f"leiste:   {LEISTE}")
    print(f"vorschau: {VORSCHAU}")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Zeichnet das DictaFlow-Icon (Stempel-Stil, quiver-Farben) als SVG und rendert
assets/icon-dunkel-quelle.png (Achteck, transparente Ecken) und
assets/icon-dunkel-innen.png (randloses Quadrat für macOS). Danach Scripts/icons.py.
"""
import os, subprocess

W = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

DEFS = """<defs>
 <linearGradient id="grund" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#0B1020"/><stop offset="1" stop-color="#1A2242"/></linearGradient>
 <linearGradient id="silber" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#F8FAFC"/><stop offset="1" stop-color="#94A3B8"/></linearGradient>
 <linearGradient id="welle" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#22D3EE"/><stop offset="1" stop-color="#3B82F6"/></linearGradient>
 <linearGradient id="text" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#8B5CF6"/><stop offset="1" stop-color="#A855F7"/></linearGradient>
 <linearGradient id="glut" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#FBBF24"/><stop offset="1" stop-color="#F97316"/></linearGradient>
 <filter id="glow" x="-30%" y="-30%" width="160%" height="160%"><feGaussianBlur stdDeviation="9" result="b"/><feMerge><feMergeNode in="b"/><feMergeNode in="SourceGraphic"/></feMerge></filter>
</defs>"""

MOTIV = """
 <g filter="url(#glow)" fill="none" stroke-linecap="round">
  <path d="M 300 300 A 150 150 0 0 0 300 520" stroke="url(#welle)" stroke-width="30"/>
  <path d="M 232 250 A 230 230 0 0 0 232 570" stroke="url(#welle)" stroke-width="30" opacity="0.85"/>
  <path d="M 734 330 H 846 M 734 410 H 816 M 734 490 H 846" stroke="url(#text)" stroke-width="30"/>
 </g>
 <rect x="410" y="200" width="204" height="320" rx="102" fill="url(#silber)"/>
 <path d="M 438 300 H 586 M 438 420 H 586" stroke="#1E293B" stroke-width="14" stroke-linecap="round"/>
 <circle cx="512" cy="360" r="30" fill="url(#glut)" filter="url(#glow)"/>
 <g fill="none" stroke="#CBD5E1" stroke-width="34" stroke-linecap="round">
  <path d="M 344 420 A 168 168 0 0 0 680 420"/>
  <path d="M 512 588 V 700"/>
  <path d="M 420 712 H 604"/>
 </g>
"""

ACHTECK = "M 160 0 H 864 L 1024 160 V 864 L 864 1024 H 160 L 0 864 V 160 Z"


def svg(form: str) -> str:
    if form == "achteck":
        grund = f'<path d="{ACHTECK}" fill="url(#grund)"/><path d="{ACHTECK}" fill="none" stroke="#FFFFFF" stroke-opacity="0.18" stroke-width="10" transform="translate(5 5) scale(0.99)"/>'
    else:
        grund = '<rect width="1024" height="1024" fill="url(#grund)"/>'
    return f'<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">{DEFS}{grund}<g transform="translate(0 40)">{MOTIV}</g></svg>'


for form, svg_datei, png in [
    ("achteck", "assets/icon.svg", "assets/icon-dunkel-quelle.png"),
    ("voll", "assets/icon-voll.svg", "assets/icon-dunkel-innen.png"),
]:
    with open(os.path.join(W, svg_datei), "w") as f:
        f.write(svg(form))
    subprocess.run(["rsvg-convert", "-w", "1024", "-h", "1024", "-o", os.path.join(W, png), os.path.join(W, svg_datei)], check=True)
print("Icon gezeichnet.")

#!/usr/bin/env python3
"""Zeichnet das Tonfeder-Icon (Federkiel schreibt eine Schallwelle; Stempel-Stil, quiver-Farben) als SVG und rendert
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
 <g transform="translate(40 -50)">
  <g transform="rotate(35 512 470)">
   <path d="M 512 130 C 670 240 680 530 548 650 L 512 700 L 476 650 C 344 530 354 240 512 130 Z" fill="url(#silber)"/>
   <g stroke="#1E293B" stroke-width="16" stroke-linecap="round" fill="none">
    <path d="M 512 290 L 600 232"/><path d="M 512 400 L 624 330"/><path d="M 512 510 L 612 448"/>
    <path d="M 512 345 L 420 288"/><path d="M 512 455 L 410 392"/>
   </g>
   <path d="M 512 160 L 512 820" stroke="#E2E8F0" stroke-width="18" stroke-linecap="round"/>
  </g>
  <path d="M 311 757 q 55 -110 110 0 t 110 0 t 110 0 t 110 0" fill="none" stroke="url(#welle)" stroke-width="40" stroke-linecap="round" filter="url(#glow)"/>
  <circle cx="311" cy="757" r="24" fill="url(#glut)" filter="url(#glow)"/>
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

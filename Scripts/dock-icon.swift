// Rendert das Icon eines App-Bündels so, wie macOS es im Dock zeigt (Form,
// Rand, Schatten) — als Fenstersymbol für eframe, das sonst ein eigenes setzt.
// swift Scripts/dock-icon.swift <App.app> <ziel.png>
import AppKit
let a = CommandLine.arguments
let bild = NSWorkspace.shared.icon(forFile: a[1])
bild.size = NSSize(width: 512, height: 512)
guard let tiff = bild.tiffRepresentation, let rep = NSBitmapImageRep(data: tiff),
      let png = rep.representation(using: .png, properties: [:]) else { exit(1) }
try! png.write(to: URL(fileURLWithPath: a[2]))

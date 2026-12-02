// C-Schnittstelle um PhononCoreML für die Rust-Kiste `erkennung`.
//
// Vertrag (siehe crates/erkennung/src/phonon.rs):
// - Zeichenketten, die hier herausgehen, gehören danach Rust und werden mit
//   `phonon_text_freigeben` zurückgegeben.
// - Ein Griff aus `phonon_laden` wird genau einmal mit `phonon_freigeben`
//   freigegeben. Aufrufe auf einem Griff serialisiert die Rust-Seite.

import Foundation
import PhononCoreML

private func kopie(_ text: String) -> UnsafeMutablePointer<CChar>? {
    strdup(text)
}

private final class Griff {
    let transcriber: Transcriber
    init(_ transcriber: Transcriber) { self.transcriber = transcriber }
}

/// Lädt ein Phonon-Bündel. Beim ersten Mal übersetzt CoreML das Modell für die
/// Neural Engine (dauert); danach etwa eine Sekunde.
/// `fortschritt` wird mit einem Text und einem Wert 0…1 (oder <0) gerufen.
@_cdecl("phonon_laden")
public func phonon_laden(
    _ pfad: UnsafePointer<CChar>,
    _ kontext: UnsafeMutableRawPointer?,
    _ fortschritt: (@convention(c) (UnsafeMutableRawPointer?, UnsafePointer<CChar>, Double) -> Void)?,
    _ fehler: UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>
) -> UnsafeMutableRawPointer? {
    let url = URL(fileURLWithPath: String(cString: pfad), isDirectory: true)
    var options = Transcriber.Options()
    options.computeUnits = .cpuAndNeuralEngine
    // Ein Fenster für alles: die 35-s-Funktion trägt kurze Diktate und lange
    // Dateien gleich gut und kostet nur eine Übersetzung für die Neural Engine.
    options.functions = [35]
    options.eagerFunctions = [35]
    options.loadOrder = [35]
    options.backgroundLoad = false
    options.parallelLoad = false
    if let fortschritt {
        options.progress = { stufe, wert in
            stufe.withCString { fortschritt(kontext, $0, wert) }
        }
    }
    do {
        let transcriber = try Transcriber(bundle: url, options: options)
        transcriber.warm(seconds: 2.0)
        return Unmanaged.passRetained(Griff(transcriber)).toOpaque()
    } catch {
        fehler.pointee = kopie(error.localizedDescription)
        return nil
    }
}

/// Erkennt 16-kHz-Mono-Audio. Gibt 0 zurück und setzt `text`, sonst einen
/// Wert ungleich 0 und `fehler`.
@_cdecl("phonon_erkennen")
public func phonon_erkennen(
    _ griff: UnsafeMutableRawPointer,
    _ samples: UnsafePointer<Float>,
    _ anzahl: Int,
    _ text: UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>,
    _ fehler: UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>
) -> Int32 {
    let g = Unmanaged<Griff>.fromOpaque(griff).takeUnretainedValue()
    let welle = Array(UnsafeBufferPointer(start: samples, count: anzahl))
    do {
        let ergebnis = try g.transcriber.transcribe(welle)
        text.pointee = kopie(ergebnis.text.trimmingCharacters(in: .whitespacesAndNewlines))
        return 0
    } catch {
        fehler.pointee = kopie(error.localizedDescription)
        return 1
    }
}

@_cdecl("phonon_freigeben")
public func phonon_freigeben(_ griff: UnsafeMutableRawPointer) {
    Unmanaged<Griff>.fromOpaque(griff).release()
}

@_cdecl("phonon_text_freigeben")
public func phonon_text_freigeben(_ text: UnsafeMutablePointer<CChar>?) {
    free(text)
}

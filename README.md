# DictaFlow

Lokales Diktat für macOS. Aufnahme vom Mikrofon, Text als Ergebnis — das Modell läuft
als Core-ML-Paket auf der Neural Engine. Kein Python, kein Server, keine Cloud: nach
dem einmaligen Modelldownload spricht die App mit niemandem mehr.

Push-to-Talk: Taste halten, sprechen, loslassen — der Text landet in der App, die den
Fokus hat. Während des Sprechens wächst das Transkript mit.

## Modelle

Drei Pakete stehen im Katalog, alle im selben Bundle-Format (`*.mlpackage` +
`decoder.bin` + `manifest.json` + `SHA256SUMS`), also lädt die Engine jedes davon ohne
Sonderfall:

| Modell | Sprachen | Größe | Anmerkung |
| --- | --- | --- | --- |
| Phonon-2.5 | 25, erkennt die Sprache selbst | 346 MB | Standard, ≈ 6,7 % WER Deutsch |
| Phonon-2.5 English | Englisch | 345 MB | auf Englisch etwas genauer |
| Phonon-2 | Englisch | 345 MB | Vorgänger, auf 6 von 7 Sets schwächer |

Wechseln und laden geht über die Modellkarte unten links oder die Modell-Pille oben
rechts; löschen und den Download verwalten unter Einstellungen › Modelle (⌘,). Ein
laufender Download lässt sich abbrechen und setzt beim nächsten Mal bei der ersten
fehlenden Datei wieder ein. `dictaflow-cli --install <id>` lädt ein Modell ohne UI.

Quelle: [FermionResearch](https://huggingface.co/FermionResearch) (Weights CC-BY-4.0,
abgeleitet von NVIDIA `parakeet-tdt-0.6b-v3`). Prüfsummen werden nach dem Download
gegen `SHA256SUMS` verifiziert; stimmt etwas nicht, wird die Datei verworfen.

## Bauen und starten

```bash
./Scripts/make-app.sh release     # baut build/DictaFlow.app
open build/DictaFlow.app          # nicht das Binary direkt starten (siehe unten)
./Scripts/make-dmg.sh 0.1.0       # baut build/DictaFlow-0.1.0.dmg
```

`./Scripts/test.sh` führt die Unit-Tests aus (Puffer, Pegel, Katalog, WAV).

Kein Xcode nötig — SwiftPM plus Command Line Tools genügen. `make-app.sh` legt das
Core-ML-Runtime-Framework und die SwiftPM-Ressourcen (Schriften, Marke) ins Bundle und
signiert es.

## Aufbau

| Target | Inhalt |
| --- | --- |
| `DictaFlowKit` | Modellkatalog und -download, Aufnahme, Core-ML-Engine, CoreAudio-Geräte, Push-to-Talk, Log |
| `DictaFlowUI` | Theme, Komponenten, `AppModel`, Fenster, Einstellungen, Diktat-HUD |
| `DictaFlowApp` | App-Einstieg, Fenster, Capture-/Aktivierungs-Hilfen für die Entwicklung |
| `dictaflow-cli` | Transkription einer Datei, Modellinstallation, Live-Schleife zum Messen |
| `dictaflow-snapshot` | rendert alle Oberflächenzustände als PNG nach `build/snapshots` |

## Push-to-Talk

- Auslöser wählbar: rechtes ⌥ (Standard), linkes ⌥, Fn oder rechtes ⌘. Esc verwirft.
- Kein Fehlalarm bei Tastenkürzeln: Kommt während des Haltens eine andere Taste oder ein
  weiterer Modifier dazu (⌥L für @ auf deutscher Tastatur), wird die Aufnahme still
  verworfen. Kürzer als 0,3 s gehalten zählt ebenfalls nicht.
- Geht das Loslassen verloren (Ruhezustand, sichere Eingabefelder), merkt ein Wächter
  nach spätestens einer Sekunde, dass die Taste physisch oben ist, und schließt ab.
- Ziel: das aktive Fenster oder eine fest gebundene App. Eine gebundene App wird über
  `open -b <bundle-id>` nach vorn geholt — `NSRunningApplication.activate` und
  `kAXFrontmost` werden aus dem eigenen Prozess heraus ignoriert (gemessen: erst nach
  Prozessende wirksam). Kommt das Ziel nicht nach vorn, wird **nicht** eingefügt.
- „Fokus" gibt den Fokus nach dem Einfügen an die vorherige App zurück.
- Ausgabe: Tippen (Unicode-Tastaturereignisse, für Terminals wie Herdr) oder Einfügen
  über die Zwischenablage, oder automatisch nach Bundle-ID.

## Berechtigungen

Zwei Freigaben, beide an die Bundle-ID `de.weppelmann.phonondiktat` gebunden:

1. **Mikrofon** — beim ersten Aufnehmen.
2. **Bedienungshilfen** — für globale Tastenerkennung und das Einfügen.

`Scripts/make-signing-identity.sh` legt eine stabile, selbstsignierte Identität an
(„DictaFlow Dev"). Ohne sie ist jeder Rebuild ad-hoc signiert, und macOS vergisst die
Bedienungshilfen-Freigabe bei jedem Build, weil TCC an den cdhash bindet.

Die Bundle-ID ist aus historischen Gründen `de.weppelmann.phonondiktat` geblieben:
sie hängt an den erteilten Berechtigungen und am Modellordner. Der sichtbare Name ist
DictaFlow.

Die App muss über `open`/Finder gestartet werden. Ein direkt gestartetes Binary erbt
die Berechtigungen des Terminals, nicht die eigenen.

## Release

`.github/workflows/macos-dmg.yml` baut auf einem Tag `v*` das DMG und hängt es an das
GitHub-Release. Im CI liegt kein Zertifikat, dort wird ad-hoc signiert — beim ersten
Start Rechtsklick → Öffnen.

## Robustheit

- Fehler erscheinen als Banner im Fenster, jeweils mit der Aktion, die sie behebt
  (Mikrofon-Freigabe öffnen, Modell neu laden, Download wiederholen).
- Die Aufnahme sammelt Samples thread-sicher; späte Puffer einer beendeten Aufnahme
  landen nicht in der nächsten. Mikrofon abgezogen → die Aufnahme bis dahin wird
  transkribiert. Obergrenze 20 Minuten.
- Downloads prüfen freien Speicher vorab, Dateigrößen und SHA-256 danach; erst dann wird
  das Modell als geprüft markiert. Ältere Installationen werden einmalig nachgeprüft.
- Der Verlauf wird atomar geschrieben; eine unlesbare `history.json` wird beiseitegelegt
  statt überschrieben. Aufnahmen: die letzten 50 bleiben, abschaltbar.
- Die Zwischenablage wird nach dem Einfügen nur zurückgesetzt, wenn du in der
  Zwischenzeit nichts Neues kopiert hast.

## Fallstricke, die schon Zeit gekostet haben

- `hiddenTitleBar` lässt 32 pt Fensterleiste über dem Inhalt stehen; ohne
  `.ignoresSafeArea(.container, edges: .top)` sitzt die eigene Kopfzeile zu tief.
- NSEvent-Monitore dürfen nicht in einer SwiftUI-Button-Action entfernt werden
  (Absturz) — über `DispatchQueue.main.async` verschieben.
- `NSPasteboardItem.copy()` wirft bei unbekannten Typen `doesNotRecognizeSelector`;
  stattdessen die Rohdaten je Typ sichern und wieder einsetzen.
- `security import` braucht `/usr/bin/openssl` (LibreSSL) und `-f pkcs12`, sonst
  „MAC verification failed".
- Entwicklungs-Instanzen (`--capture`, `--activate-test`) dürfen den Verlauf nicht
  schreiben — sie laufen als zweite App-Instanz und überschreiben sonst die echte
  `history.json`.
- Die Fensterbuttons sitzen bei `hiddenTitleBar` auf der Mittellinie einer 32-pt-Leiste
  (x = 9, Mitte 16 pt von oben) — die 48-pt-Kopfzeile hat ihre Mitte bei 24 pt, das Logo
  „hing“ deshalb daneben. `WindowChrome` setzt die Buttons auf x = 20 und die Mittellinie
  der Kopfzeile und wiederholt das nach Resize, Vollbild und Fokuswechsel, weil AppKit
  sie dann neu legt. `--capture` mit `DF_DEBUG_LIGHTS=1` zeichnet ihre echten Rahmen ein.
- Das SwiftUI-Einstellungsfenster öffnet sich nur über `openSettings`; der alte
  Selektor `showSettingsWindow:` tut auf aktuellem macOS nichts mehr.
- `swift test` findet swift-testing mit reinen Command Line Tools nicht —
  `Scripts/test.sh` setzt die Pfade.

# Tonfeder 0.4.0

**DictaFlow heißt jetzt Tonfeder.** Der Name DictaFlow war von einer fremden
Diktier-App belegt, deshalb heißt die App ab sofort Tonfeder. Beim ersten Start
werden Einstellungen, Verlauf und Modelle übernommen — nichts geht verloren.

Auf macOS bleiben Bündel-ID und Signatur gleich: Mikrofon, Bedienungshilfen
und Autostart bleiben freigegeben. Im Programme-Ordner heißt die App jetzt
Tonfeder.app; die alte DictaFlow.app kann gelöscht werden. Auf Windows ersetzt der neue
Installer die alte Installation (gleiche `AppId`/`UpgradeCode`); unter Linux
wandern die Datenordner automatisch von `dictaflow` nach `tonfeder`.

---

# DictaFlow 0.2.0

Lokales Diktat für macOS, Windows und Linux. Taste halten, sprechen, loslassen —
der Text landet dort, wo der Cursor steht. Die Erkennung läuft komplett lokal,
nicht in einer Cloud.

Neu in 0.2.0: eine gemeinsame Rust/egui-Oberfläche für alle drei Plattformen.
Die Swift-App (macOS) und die GTK-Fassung (Linux) sind in dieser einen Codebasis
aufgegangen — gleicher Look, gleiches Verhalten überall.

## Was drin ist

- **Push-to-Talk überall.** Taste halten (macOS: rechts ⌥, wählbar), sprechen,
  loslassen. Esc verwirft. Funktioniert in jeder App, die Text aufnimmt —
  Terminal, Browser, Editor, Chat. Unter Linux über `dictaflow --toggle` an ein
  Desktop-Kürzel gebunden.
- **Live mitlesen.** Während du sprichst, wächst das Transkript mit; nach ~1,5 s
  Pause wird der Abschnitt festgeschrieben. Kein Warten bis zum Ende.
- **Ziel-App binden (optional).** Ohne Bindung geht der Text an das aktive
  Fenster. Mit Bindung immer an dieselbe App.
- **Einfügen oder tippen.** Einfügen über die Zwischenablage (schnell, überall)
  oder als Tastatureingabe (für Terminals, die fremdes ⌘V ignorieren). Wahlweise
  automatisch nach App-Typ, optional mit Enter danach.
- **Modellwahl** im Dropdown der Modellkarte; Downloads abbrechbar und
  fortsetzbar, Prüfsummen-verifiziert.
- **Verlauf** mit löschbaren Einträgen, Transkript standardmäßig schreibgeschützt.

## Plattformen

| | Erkennung | Paket |
| --- | --- | --- |
| macOS 15+ (Apple Silicon) | Phonon 2.5 (Core ML) auf der Neural Engine | `-macOS-arm64.dmg` |
| Windows 10/11 (x64) | Parakeet TDT 0.6B (sherpa-onnx) auf der CPU | `-Windows-x64-Setup.exe` |
| Linux (x64) | Parakeet TDT 0.6B (sherpa-onnx) auf der CPU | AppImage / `.deb` |

## Modelle

| Modell | Sprachen | Download | Anmerkung |
| --- | --- | --- | --- |
| Phonon-2.5 (Standard, macOS) | 25, erkennt die Sprache selbst | 346 MB | Neural Engine, ≈ 6,7 % WER Deutsch |
| Parakeet v3 (Standard, Linux/Windows) | 25, erkennt die Sprache selbst | 671 MB | CPU (ONNX) |
| Canary 180M Flash | 4 | 207 MB | klein und schnell |
| Whisper Large v3 Turbo | 99 | 1,0 GB | genau, langsamer |
| Qwen3-ASR 0.6B | 30, erkennt die Sprache selbst | 990 MB | CPU (ONNX) |
| Cohere Transcribe | 14 | 2,9 GB | sehr genau, groß und langsam |

Alle Modelle werden nach dem Download gegen `SHA256SUMS` verifiziert (wo der
Anbieter sie veröffentlicht).

## Was „lokal" hier heißt

- Der **einzige** Netzwerkzugriff ist der Modelldownload beim ersten Start (bzw.
  beim Modellwechsel). Danach spricht die App mit niemandem.
- Audio, Transkripte und Verlauf bleiben auf dem Rechner.
- Kein Konto, kein API-Key, keine Telemetrie.

## Installieren

- **macOS:** DMG öffnen, App nach „Programme" ziehen. Beim ersten Start
  Rechtsklick → „Öffnen" (das DMG ist ad-hoc signiert). Mikrofon und
  Bedienungshilfen erlauben.
- **Windows:** Installer ausführen; warnt SmartScreen, „Trotzdem ausführen".
- **Linux:** AppImage ausführbar machen und starten, oder `.deb` per
  `sudo dpkg -i` installieren. Push-to-Talk über ein Desktop-Kürzel auf
  `dictaflow --toggle`.

## Lizenzen

Quellcode MIT. Modellgewichte CC-BY-4.0 (Fermion Research, abgeleitet von
NVIDIA `parakeet-tdt-0.6b-v3`), Laufzeit Apache-2.0. Schriften unter SIL OFL.
Details in `NOTICE` und `LICENSE` im Repo.

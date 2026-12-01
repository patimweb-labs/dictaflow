# Phonon Diktat

Lokale Diktat-App für macOS. Aufnahme vom Mikrofon, Text als Ergebnis — Phonon-2.5
läuft als Core-ML-Paket auf der Neural Engine. Kein Python, kein Server, keine Cloud:
nach dem einmaligen Modelldownload spricht die App mit niemandem mehr.

Name und Icon kommen aus dem Branding: **VoiceForge**. Das Markenzeichen und das
App-Icon werden von `Scripts/make-icon.sh` aus dem Branding-Sheet geschnitten
(`build/AppIcon.icns`, `Sources/PhononUI/Resources/Brand/logo.png`).

Die Oberfläche folgt `design/index.html` (Design v1) — Tokens, Abstände, Komponenten
und die Zustände (bereit, Aufnahme, dekodiert, fertig, ohne Modell) sind von dort
übernommen. Abweichend vom Mockup gilt **eine Schriftfamilie für die ganze App**
(Inter Tight, auch für Transkript und Zahlen); das Mockup mischte Inter Tight,
Instrument Serif und JetBrains Mono. Umstellen lässt sich das an genau einer Stelle —
`FontBook.serif` und `FontBook.mono` in `Sources/PhononUI/Theme.swift`.

## Bauen und starten

```bash
./Scripts/make-app.sh release          # baut build/VoiceForge.app
open build/VoiceForge.app
```

Kein Xcode nötig — SwiftPM plus Command Line Tools genügen. Das Skript baut das
Bundle, legt den Core-ML-Runtime-Framework und den SwiftPM-Ressourcenbundle
(Schriften) hinein und signiert ad-hoc.

## Aufbau

| Target | Inhalt |
|---|---|
| `PhononKit` | Modellverwaltung, Download, Aufnahme, Engine, CoreAudio-Geräte |
| `PhononUI` | Design-Tokens, Komponenten, `AppModel`, `ContentView` |
| `PhononDiktat` | Die App (Fenster, Menübefehle) |
| `phonon-cli` | Headless-Test der Pipeline auf Audiodateien |
| `phonon-snapshot` | Rendert jeden UI-Zustand als PNG nach `build/snapshots` |

```bash
.build/release/phonon-cli "$HOME/Library/Application Support/PhononDiktat/Models/Phonon-2.5-CoreML" TestKit/1089-134686-0000.flac
.build/release/phonon-snapshot build/snapshots      # alle UI-Zustände als PNG
```

Das eigene Fenster lässt sich ohne Bildschirmaufnahme-Berechtigung aufnehmen — wichtig,
weil dieser Rechner keine hat und Layoutfehler sonst nur geraten werden können:

```bash
./build/VoiceForge.app/Contents/MacOS/PhononDiktat --capture /tmp/window.png   # 2× PNG
```

## Wo was liegt

- Modell: `~/Library/Application Support/PhononDiktat/Models/Phonon-2.5-CoreML`
  (346 MB, einmalig geladen, jede Datei gegen `SHA256SUMS` geprüft)
- Aufnahmen: `~/Library/Application Support/PhononDiktat/Recordings`
- Log: `~/Library/Logs/PhononDiktat.log` (Ladezeiten, Geräte, Transkriptionen)
- ANE-Kompilat: `~/Library/Caches/de.weppelmann.phonondiktat` (1,2 GB, wird vom
  System verwaltet)

## Live-Diktat

Während der Aufnahme dekodiert die App das aktuelle Segment alle 500 ms neu und zeigt
den Text wortweise mit Cursor. Nach ~1,5 s Sprechpause wird das Segment festgeschrieben
und ein neues begonnen; beim Stoppen läuft eine finale Dekodierung über die ganze
Aufnahme und ersetzt den Live-Text. Ein Tick kostet ~120 ms Dekodierung auf der ANE (gemessen: 30–46 ms mit den kleinen
Encoder-Fenstern, 120 ms mit dem einen 35-s-Fenster, das die App benutzt). Die App lädt
nur dieses eine Fenster: eine Kompilierung beim ersten Start statt vier, und ein
Live-Tick kann nie auf ein noch nicht kompiliertes Fenster warten. Lange Dateien
bleiben davon unberührt — 60 s Audio in 0,72 s (83×).

## Push-to-Talk in jede App

Taste halten (Standard: rechte ⌥, wählbar), sprechen, loslassen — der Text wird in das
Feld getippt, das gerade den Fokus hat. Während des Sprechens zeigt ein schwebendes,
nicht aktivierendes Panel den Live-Text; Esc verwirft die Aufnahme.

Zwei Voraussetzungen:

1. **Bedienungshilfen** (Systemeinstellungen › Datenschutz & Sicherheit): nötig, um
   Modifier-Tasten systemweit zu hören und ⌘V synthetisch zu senden. Ohne das Recht
   feuert der globale Monitor einfach nie — deshalb zeigt die Pille den Status.
2. Das Modell muss geladen sein (Fenster einmal geöffnet).

Eingefügt wird auf zwei Wegen, wählbar im Popover (Automatisch / ⌘V / Tippen):

- **⌘V**: Transkript auf die Zwischenablage, synthetisches ⌘V, alter Inhalt nach
  0,6 s zurück. Schnell, funktioniert in Editor, Browser, Electron.
- **Tippen**: zeichenweise als Unicode-Key-Events. Nötig für Herdr (`dev.herdr.app`)
  und andere Terminals, die ein fremdes ⌘V nicht annehmen. Läuft abseits des
  Main Threads, sonst friert das Fenster ein.
- **Automatisch** (Standard): Tippen für eine Liste bekannter Terminals, sonst ⌘V.

Ist VoiceForge selbst im Vordergrund, wird nicht eingefügt — der Text steht dann
ohnehin im Fenster.

### Signatur und Berechtigungen

`make-app.sh` signiert mit der Identität **VoiceForge Dev**, sobald sie existiert
(`Scripts/make-signing-identity.sh`, einmalig). Ad-hoc-Signaturen binden die
Bedienungshilfen-Freigabe an den `cdhash` — nach jedem Neubau wäre sie wertlos, obwohl
der Haken in den Systemeinstellungen stehen bleibt. Mit Zertifikat bleibt sie gültig.

## Fallstricke, die schon einmal Zeit gekostet haben

- **Titelbar 32 pt zu tief**: `.hiddenTitleBar` hält Apples Titelbar-Streifen frei.
  `ignoresSafeArea(.container, edges: .top)` im Scene-Inhalt behebt es; im Log steht
  `layout: root h=680` gegen `contentLayout` 648, wenn es noch fehlt.
- **Absturz „message sent to deallocated object"**: NSEvent-Monitore dürfen nicht aus
  einer SwiftUI-Button-Action heraus entfernt werden. Immer einen Runloop-Tick später.
- **Popover schließt sich nicht / stürzt ab**: Zustand erst ändern, wenn das Popover
  zu ist (`open = false`, dann `DispatchQueue.main.async { … }`).
- **`security import` scheitert mit „MAC verification failed"**: Homebrew-OpenSSL
  erzeugt PKCS#12, das macOS nicht liest. `/usr/bin/openssl` (LibreSSL) plus
  `-P … -f pkcs12` benutzen.

## Verhalten

- **Sprache**: Phonon-2.5 erkennt sie selbst, das Paket kennt keinen Sprachparameter.
  Die Auswahl im Chip ist deshalb ein Etikett (mit dem WER der Sprache), kein Schalter.
- **Mikrofon**: CoreAudio-Auswahl, gespeichert über die Geräte-UID, wird vor dem
  Start der Engine in das Audio Unit gesetzt.
- **Pegel**: RMS → dBFS, auf −55 … −3 dB normiert, schnelle Attack, langsame Release.
- **Erster Start**: Das Core-ML-Paket wird einmal für die ANE kompiliert (~80 s,
  Fortschritt mit Sekundenzähler im Onboarding). Danach lädt es in unter einer Sekunde.
- **Text**: read-only, markierbar; „Bearbeiten" schaltet den Editor frei und markiert
  das Transkript als „von Hand bearbeitet".

## Lizenzen

Gewichte: Phonon-2.5 Core ML von Fermion Research, CC-BY-4.0, abgeleitet von
NVIDIA `parakeet-tdt-0.6b-v3`. Runtime: Apache-2.0. Schriften: Inter Tight,
Instrument Serif, JetBrains Mono (SIL OFL). `NOTICE` und die Lizenztexte liegen im
App-Bundle unter `Contents/Resources`.

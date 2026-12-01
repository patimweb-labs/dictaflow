# DictaFlow 0.1.0

Lokales Diktat für macOS. Taste halten, sprechen, loslassen — der Text landet dort, wo
der Cursor steht. Die Erkennung läuft auf der Neural Engine des Macs, nicht in einer
Cloud.

## Was drin ist

- **Push-to-Talk überall.** Rechte ⌥ halten (wählbar: linke ⌥, Fn, rechte ⌘), sprechen,
  loslassen. Esc verwirft. Funktioniert in jeder App, die Text aufnimmt — Terminal,
  Browser, Editor, Chat.
- **Live mitlesen.** Während du sprichst, wächst das Transkript mit; nach ~1,5 s Pause
  wird der Abschnitt festgeschrieben. Kein Warten bis zum Ende.
- **Ziel-App binden (optional).** Ohne Bindung geht der Text an das aktive Fenster. Mit
  Bindung immer an dieselbe App — sie wird dafür kurz nach vorn geholt, und der Fokus
  springt danach zurück, wenn du willst.
- **Einfügen oder tippen.** Einfügen über die Zwischenablage (schnell, überall) oder als
  Tastatureingabe (für Terminals, die fremdes ⌘V ignorieren). Wahlweise automatisch nach
  App-Typ. Optional mit Enter danach.
- **Drei Modelle zur Auswahl**, umschaltbar im Dropdown der Modellkarte.
- **Verlauf** mit löschbaren Einträgen, Transkript standardmäßig schreibgeschützt
  („Bearbeiten" schaltet frei und markiert Handarbeit).

## Modelle

| Modell | Sprachen | Download | Gemessen |
| --- | --- | --- | --- |
| Phonon-2.5 (Standard) | 25, erkennt die Sprache selbst | 346 MB | 6,67 % WER (FLEURS, Deutsch) |
| Phonon-2.5 English | Englisch | 345 MB | auf Englisch etwas genauer |
| Phonon-2 | Englisch | 345 MB | Vorgänger, auf 6 von 7 Sets schwächer |

Alle drei teilen dasselbe Bundle-Format (`*.mlpackage` + `decoder.bin` + `manifest.json`
+ `SHA256SUMS`), werden nach dem Download gegen die Prüfsummen verifiziert und laufen
über dieselbe Engine.

Eigene Messungen auf einem MacBook (M-Serie, 35-s-Encoder-Fenster): 10,4 s Audio in
0,24 s erkannt (≈ 41× Echtzeit), Modellstart nach dem ersten Kompilieren in 0,35 s.

## Was „lokal" hier heißt

- Der **einzige** Netzwerkzugriff ist der Modelldownload beim ersten Start (bzw. wenn du
  ein anderes Modell wählst). Danach spricht die App mit niemandem.
- Audio, Transkripte und Verlauf bleiben auf dem Rechner:
  `~/Library/Application Support/PhononDiktat/` (Modelle, Aufnahmen, `history.json`).
- Kein Konto, kein API-Key, keine Telemetrie.

## Vergleich mit den üblichen Verdächtigen

Stand der Recherche: Dezember 2026, öffentliche Preislisten. Preise ändern sich — die
Spalte „lokal" ist der Punkt, der sich nicht ändert.

| | Wo rechnet es | Preis | Plattformen | Deutsche UI |
| --- | --- | --- | --- | --- |
| **DictaFlow** | auf dem Mac (Core ML / Neural Engine) | kostenlos, quelloffen | macOS 15+ (Apple Silicon) | ja |
| Wispr Flow | Cloud | Free 2.000 Wörter/Woche, Pro 15 $/Monat (12 $ jährlich) | macOS, Windows | nein |
| Superwhisper | lokal (Whisper) möglich, Cloud-Modelle in Pro | Free mit lokalen Modellen; Pro 8,49 $/Monat, 84,99 $/Jahr, 249,99 $ einmalig | macOS, Windows, iOS, Android | nein |
| MacWhisper | lokal (Whisper) | Free; Pro 65 € einmalig | macOS | nein |
| Apple Diktierfunktion | je nach Gerät, Sprache und Feld lokal **oder** auf Apple-Servern | im System enthalten | macOS, iOS | ja |

Wo DictaFlow anders ist:

- **Keine Cloud-Option, keine Wortgrenze.** Bei Wispr Flow läuft die Erkennung laut
  eigener Datenschutzseite in der Cloud, die freie Stufe ist auf 2.000 Wörter pro Woche
  begrenzt. DictaFlow hat beides nicht — es gibt keinen Server, an den es könnte.
- **Kein Whisper-Ballast.** Whisper lohnt erst ab large-v3 (1,3–3,1 GB). DictaFlow setzt
  auf Parakeet-TDT-0.6B: 346 MB, für Deutsch messbar besser als Whisper in kleinen
  Größen, und es läuft auf der Neural Engine statt auf der CPU.
- **Push-to-Talk ist der Hauptweg, nicht ein Extra.** Taste halten, sprechen, loslassen.
- **Eine Sache, die die anderen besser können:** Apple liefert die Diktierfunktion ohne
  Download und in mehr Sprachen mit; MacWhisper ist beim Transkribieren vorhandener
  Dateien (Untertitel, Export, Sprechererkennung) deutlich reicher. DictaFlow diktiert,
  es verwaltet keine Aufnahmen.

## Installieren

1. `DictaFlow-0.1.0.dmg` öffnen, App nach „Programme" ziehen.
2. **Erster Start:** Rechtsklick → Öffnen. Das DMG ist ad-hoc signiert (im CI liegt kein
   Zertifikat), macOS fragt deshalb einmal nach.
3. **Berechtigungen:** Mikrofon und Bedienungshilfen erlauben (Systemeinstellungen →
   Datenschutz & Sicherheit). Ohne Bedienungshilfen hört die App die Push-to-Talk-Taste
   nicht.
4. Beim ersten Start lädt die App das Modell (346 MB) und kompiliert es einmal für die
   Neural Engine.

Voraussetzungen: macOS 15 oder neuer, Apple Silicon (die Engine nutzt die Neural Engine
über ein Core-ML-Framework für arm64).

## Bekannte Grenzen

- Nur macOS. Eine Linux-Fassung wurde gebaut und wieder entfernt — sie hätte anders
  ausgesehen als die Mac-App, und das war die falsche Richtung.
- Ein Modellverbund (Parakeet-Familie); kein Whisper, kein Cloud-Modell.
- Der Verlauf liegt als JSON auf der Platte, nicht in einer Datenbank.

## Lizenzen

Quellcode MIT. Die Modellgewichte sind CC-BY-4.0 (Fermion Research, abgeleitet von
NVIDIA `parakeet-tdt-0.6b-v3`), die Laufzeit Apache-2.0. Schriften unter SIL OFL.
Details in `NOTICE` und `LICENSE` im Repo.

Prüfsumme: siehe `DictaFlow-0.1.0.dmg.sha256` neben dem Download.

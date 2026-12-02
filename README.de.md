<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/marke/logo-dark.svg">
    <img alt="DictaFlow" src="docs/marke/logo-light.svg" width="560">
  </picture>
</p>

# DictaFlow

**English:** [README.md](README.md)

**Taste halten, sprechen, loslassen — der erkannte Text landet in der App, die
den Fokus hat.** DictaFlow erkennt komplett auf deinem Rechner: kein Server,
kein Konto, keine Wortgrenze.

- [Was es ist](#was-es-ist)
- [Was es kann](#was-es-kann)
- [Modelle](#modelle)
- [Im Vergleich](#im-vergleich)
- [Installieren](#installieren)
- [Datenschutz](#datenschutz)
- [Bauen aus dem Quellcode](#bauen-aus-dem-quellcode)
- [Lizenz und Dank](#lizenz-und-dank)

| Hell | Dunkel |
| --- | --- |
| ![DictaFlow, helles Design](docs/bilder/dictaflow-light.png) | ![DictaFlow, dunkles Design](docs/bilder/dictaflow-dark.png) |

## Was es ist

DictaFlow ist lokales Diktat für macOS, Windows und Linux. Taste halten,
sprechen, loslassen — der erkannte Text wird in die App eingefügt, die gerade
den Fokus hat. Die Spracherkennung läuft auf dem Gerät: deine Stimme verlässt
den Rechner nicht, und es gibt nichts, wofür du dich anmelden müsstest.

Eine Codebasis, ein Look, ein Verhalten. Die Oberfläche ist auf allen drei
Plattformen identisch: eine Rust-App, gebaut mit egui.

## Was es kann

- **Push-to-Talk überall.** Taste halten — auf macOS standardmäßig rechts ⌥ —
  oder eine Maustaste, sprechen, loslassen. Esc verwirft. Funktioniert in jeder
  App, die Text aufnimmt: Terminal, Browser, Editor, Chat.
- **Feste Ziel-App.** Ohne Bindung geht der Text an das aktive Fenster, mit
  Bindung immer an dieselbe App — egal, was gerade vorn liegt.
- **Live mitlesen.** Während du sprichst, wächst das Transkript mit; nach
  ~1,5 s Pause wird der Abschnitt festgeschrieben. Kein Warten bis zum Satzende.
- **Verlauf, der sich selbst aufräumt.** Jedes Diktat landet mit Zeitstempel und
  Dauer im Verlauf. Alte Aufnahmen und Einträge werden nach einer einstellbaren
  Zahl von Tagen automatisch entfernt.
- **Menüleiste / Infobereich.** DictaFlow läuft mit geschlossenem Fenster
  weiter: ein Menüleisten-Symbol auf macOS, ein Infobereich-Symbol unter Linux
  und Windows, startet bzw. stoppt das Diktat, zeigt das Fenster oder beendet
  die App. Beim Diktieren in eine andere App zeigt eine kleine Einblendung, dass
  DictaFlow zuhört.

## Modelle

Alle Modelle werden beim ersten Gebrauch (bzw. beim Wechsel) geladen und, wo
der Anbieter sie veröffentlicht, gegen `SHA256SUMS` geprüft. Downloads lassen
sich fortsetzen.

| Modell | Wo | Sprachen | Größe | Genauigkeit · Tempo |
| --- | --- | --- | --- | --- |
| Phonon-2.5 *(Standard auf macOS)* | nur macOS — Neural Engine | 25, erkennt die Sprache selbst | ~346 MB | sehr genau · sehr schnell |
| Parakeet v3 *(Standard auf Windows/Linux)* | CPU (ONNX), überall | 25, erkennt die Sprache selbst | ~671 MB | genau · schnell |
| Canary 180M Flash | CPU (ONNX) | 4 (de, en, es, fr) | ~207 MB | solide · am schnellsten |
| Whisper Large v3 Turbo | CPU (ONNX) | 99 | ~1,0 GB | genau · langsamer |
| Whisper Small | CPU (ONNX) | 99 | ~375 MB | ordentlich · mittel |
| Qwen3-ASR 0.6B | CPU (ONNX) | 30, erkennt die Sprache selbst | ~990 MB | genau · langsamer |
| Cohere Transcribe | CPU (ONNX) | 14 | ~2,9 GB | am genauesten · am langsamsten |

Größe ist die heruntergeladene Modell-Datei. Genauigkeit und Tempo sind eine
grobe Einordnung, kein Benchmark — zur Orientierung: Phonon-2.5 misst auf
deutschem FLEURS ≈ 6,7 % WER. Auf macOS rechnet der Standard auf der Neural
Engine, alles andere auf der CPU. Die Gewichte stammen von
[Fermion Research](https://huggingface.co/FermionResearch) (CC-BY-4.0,
abgeleitet von NVIDIA `parakeet-tdt-0.6b-v3`) sowie aus der `sherpa-onnx`-
Modellsammlung auf Hugging Face.

## Im Vergleich

- **gegenüber macOS-Diktat.** Apples eingebautes Diktat braucht die Freigabe des
  Systems, schickt Audio ohne ausdrückliche Umschaltung aus dem Haus, und das
  Bearbeitungsmodell ist Apples Sache. DictaFlow behält das Audio auf dem Gerät,
  verhält sich auf Windows und Linux genauso und fügt Text so ein, wie du es
  willst (Einfügen oder tippen).
- **gegenüber Cloud-Diensten.** Whisper-as-a-Service und firmeneigene
  ASR-APIs brauchen ein Konto, einen API-Key und für jedes Wort einen Weg ins
  Netz. DictaFlow hat kein Konto und keinen API-Key; der einzige Netzzugriff ist
  ein einmaliger Modelldownload.
- **gegenüber anderen Whisper-Apps.** Die meisten lokalen
  Transkriptions-Apps verschriften eine Aufnahme, die du woanders gemacht hast.
  DictaFlow ist zuerst Push-to-Talk: halten, sprechen, und der Text landet live
  in der fokussierten App — keine Datei, kein Umweg.

## Installieren

Die aktuelle Version liegt unter
[GitHub Releases](https://github.com/patimweb-labs/dictaflow/releases/latest).

### macOS

1. `DictaFlow-<version>-macOS-arm64.dmg` öffnen, App nach „Programme" ziehen.
2. **Erster Start:** Rechtsklick auf die App → „Öffnen". Das DMG ist ad-hoc
   signiert (im CI liegt kein Zertifikat), Gatekeeper fragt deshalb einmal nach.
3. **Berechtigungen:** Mikrofon und Bedienungshilfen erlauben
   (Systemeinstellungen → Datenschutz & Sicherheit). Ohne Bedienungshilfen hört
   die App die Push-to-Talk-Taste nicht.

### Windows

1. `DictaFlow-<version>-Windows-x64-Setup.exe` ausführen.
2. Warnt SmartScreen, „Weitere Informationen" → „Trotzdem ausführen" (der
   Installer ist nicht codesigniert).
3. Mikrofonzugriff erlauben, wenn gefragt wird.

### Linux

Entweder das AppImage oder das `.deb` laden:

```bash
# AppImage
chmod +x DictaFlow-<version>-x86_64.AppImage
./DictaFlow-<version>-x86_64.AppImage

# .deb
sudo dpkg -i DictaFlow-<version>-x86_64.deb
```

**Push-to-Talk unter Linux:** Es gibt keine universelle API für globale Tasten.
Bietet der Desktop eine an (KDE, GNOME 48+), meldet DictaFlow sie dort an;
sonst legst du selbst ein Kürzel an. Die App stellt `dictaflow --toggle`
bereit: ein Desktop-Kürzel oder eine eigene Tastenkombination darauf startet
bzw. stoppt das Diktat. Unter GNOME kannst du die Taste auch unter „Tastatur →
Tastenkombinationen" vergeben.

## Datenschutz

- Der **einzige** Netzwerkzugriff ist der Modelldownload beim ersten Start (bzw.
  beim Modellwechsel), von Hugging Face. Danach spricht die App mit niemandem.
- Audio, Transkripte und Verlauf bleiben auf dem Gerät:
  - macOS: `~/Library/Application Support/PhononDiktat/`
  - Windows: `%APPDATA%\DictaFlow`
  - Linux: `~/.local/share/dictaflow` (bzw. `$XDG_DATA_HOME/dictaflow`)
- Kein Konto, kein API-Key, keine Telemetrie.

## Bauen aus dem Quellcode

Voraussetzung ist eine aktuelle Rust-Toolchain (stable) und auf macOS die
Command Line Tools oder Xcode (für die Swift-Brücke um PhononCoreML). Befehle
und Projektaufbau stehen in [AGENTS.md](AGENTS.md).

```bash
# alles prüfen (vor jedem Commit)
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Vorschaubilder aller Zustände nach target/vorschau/
cargo test -p dictaflow-fenster --test vorschau

# macOS-App bauen (build/DictaFlow.app)
Scripts/bundle-macos.sh
```

Die Release-Abläufe (`.github/workflows/`) bauen auf jedem Tag `v*` das DMG,
das AppImage, das `.deb` und den Windows-Installer und hängen sie ans
GitHub-Release.

## Lizenz und Dank

Quellcode MIT. Modellgewichte CC-BY-4.0 (Fermion Research, abgeleitet von
NVIDIA `parakeet-tdt-0.6b-v3`), Laufzeit Apache-2.0. Schriften unter SIL OFL.

Gebaut auf:

- [Phonon](https://huggingface.co/FermionResearch) und der `sherpa-onnx`-
  Modellsammlung — die Sprachmodelle
- [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) — die ONNX-Laufzeit
- [Inter Tight](https://rsms.me/inter/) — die Schrift
- [Lucide](https://lucide.dev/) — die Icons

Details in `NOTICE` und `LICENSE` im Repo.

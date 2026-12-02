# DictaFlow für Linux

Lokales Diktat mit GTK4/libadwaita. Das Sprachmodell (Parakeet TDT 0.6B, int8)
läuft **in-process** über die offiziellen `sherpa-onnx`-Rust-Bindings — kein
Hilfsprozess, kein Nutzer-Setup außer dem Modelldownload. Der Text landet per
Tippen oder Zwischenablage in der fokussierten Anwendung.

## Bauen

```bash
# Abhängigkeiten (Debian/Ubuntu):
sudo apt-get install -y build-essential pkg-config \
    libgtk-4-dev libadwaita-1-dev libglib2.0-dev \
    libasound2-dev libxkbcommon-dev libwayland-dev

cd linux
cargo build --release
```

Die sherpa-onnx-Bindings laden beim ersten Build vorkompilierte statische
Bibliotheken von GitHub herunter (ca. 23 MB) und linken sie ein. Dafür ist beim
ersten Build eine Netzverbindung nötig; danach ist die App vollständig offline.

**Im Container prüfen** (Docker Desktop, nativ für `linux/arm64` reicht als
Compile-Check):

```bash
docker build -t dictaflow-linux -f linux/Dockerfile.build linux
docker run --rm -v "$PWD/linux":/src \
    -v dictaflow-cargo:/usr/local/cargo/registry \
    dictaflow-linux cargo build --release
```

**Fedora** (baut, prüft und testet in einem Lauf, mit Fedoras eigenem
GTK/libadwaita und Rust):

```bash
docker build -t dictaflow-fedora -f linux/Dockerfile.fedora linux
docker run --rm -v "$PWD/linux":/src dictaflow-fedora
```

Lint und Tests:

```bash
docker run --rm -v "$PWD/linux":/src \
    -v dictaflow-cargo:/usr/local/cargo/registry \
    dictaflow-linux cargo clippy --release -- -D warnings

docker run --rm -v "$PWD/linux":/src \
    -v dictaflow-cargo:/usr/local/cargo/registry \
    dictaflow-linux cargo test --release
```

## Erster Start

1. `dictaflow-gtk` starten.
2. In der Seitenleiste das Modell wählen (Standard: **Parakeet TDT 0.6B v3**,
   25 Sprachen, ≈ 671 MB; alternativ **v2**, nur Englisch).
3. „Modell laden“ — der Download zeigt Fortschritt, lässt sich abbrechen und
   prüft vorher den freien Speicherplatz. Ablage: `$XDG_DATA_HOME/dictaflow/models`.
4. Auf den runden Knopf klicken (oder **Leertaste**/**Strg+R**) und sprechen.
   Der zweite Druck beendet die Aufnahme und fügt den Text ein.

Während der Aufnahme wird laufend ein Live-Transkript gezeigt. **Esc** verwirft
eine laufende Aufnahme.

## Push-to-Talk / globaler Hotkey

Wayland verbietet globales Mithören der Tastatur, daher gibt es zwei Wege:

1. **xdg-desktop-portal GlobalShortcuts** (bevorzugt, KDE Plasma ≥ 6.2, GNOME
   ≥ 48): Die App registriert beim Start automatisch einen „toggle“-Shortcut
   über den Portal-Dienst. Funktioniert der Portal-Dienst nicht, wird still auf
   Weg 2 zurückgefallen (siehe Log unter `$XDG_CACHE_HOME/dictaflow/dictaflow.log`).
2. **CLI-Befehl als Tastenkürzel**: In den Systemeinstellungen ein Kürzel auf
   `dictaflow-gtk --toggle` legen. Die laufende Instanz empfängt den Befehl über
   D-Bus (Single-Instance).

   - **GNOME**: *Einstellungen → Tastatur → Tastenkürzel anzeigen/anpassen →
     Eigene Tastenkürzel → +* — Befehl `dictaflow-gtk --toggle`.
   - **KDE**: *Systemeinstellungen → Tastenkürzel → Benutzerdefinierte
     Tastenkürzel* — Befehl `dictaflow-gtk --toggle`.
   - **Sway**: in `~/.config/sway/config`:
     `bindsym --release $mod+d exec dictaflow-gtk --toggle`.

   Flatpak: `flatpak run com.patimweb.DictaFlow --toggle`.

Ein Druck startet, der zweite beendet und fügt ein. Esc (oder ein weiterer
Druck während der Aufnahme) verwirft **nicht** versehentlich.

## Text einfügen

Die Ausgabeart ist einstellbar (*Einstellungen → Ausgabe*):

| Modus | Verhalten |
|-------|-----------|
| Automatisch | Tippen, wenn ein Werkzeug da ist, sonst Zwischenablage + Einfügen |
| Einfügen (Tippen) | Zeichenweise über `wtype`/`ydotool` (Wayland) bzw. `xdotool` (X11) |
| Einfügen (Zwischenablage) | Zwischenablage setzen, Strg+V, alte Zwischenablage wiederherstellen |

Fehlende Werkzeuge werden erkannt und in der UI benannt. Installieren:

- Wayland: `wtype` (Tippen) + `wl-clipboard` (`wl-copy`/`wl-paste`)
- X11: `xdotool` + `xclip` oder `xsel`

Die alte Zwischenablage wird nur wiederhergestellt, wenn sie sich zwischendurch
nicht geändert hat.

## Modelle & Daten

- Modelle: `$XDG_DATA_HOME/dictaflow/models`
- Einstellungen: `$XDG_CONFIG_HOME/dictaflow/config.json`
- Verlauf (max. 30): `$XDG_DATA_HOME/dictaflow/history.json`
- Aufnahmen (optional): `$XDG_DATA_HOME/dictaflow/recordings/`
- Log (rotierend): `$XDG_CACHE_HOME/dictaflow/dictaflow.log`

## CLI

```bash
dictaflow --list                 # Modelle anzeigen
dictaflow --install parakeet-0.6b-v3   # Modell laden
dictaflow transcribe aufnahme.flac     # Datei transkribieren (wav/flac/mp3/ogg)
dictaflow --toggle               # Aufnahme in der laufenden GUI umschalten
```

## Bekannte Grenzen

- Das 0.6B-Modell ist groß (≈ 671 MB). Der Download wird verifiziert, aber es
  gibt keine SHA256-Prüfung, weil das sherpa-Repo keine Summen veröffentlicht
  (Größenprüfung + atomares Umbenennen statt dessen).
- Die Erkennung läuft auf der CPU (ONNX Runtime). Das ist langsamer als die
  Neural-Engine-Version auf macOS, reicht für Diktat aber aus (typisch ein
  Vielfaches der Echtzeit).
- Der globale Hotkey hängt an der Portal-Unterstützung des Desktops; ohne sie
  ist der CLI-Weg (`dictaflow-gtk --toggle`) der verlässliche Fallback.
- Audio-Decodierung für Drag&Drop unterstützt wav/flac/mp3/ogg (Symphonia).

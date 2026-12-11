# AGENTS.md — Tonfeder

> Verbindliche Arbeitsanweisung für Menschen und Agenten, nach der Vorlage aller
> Weppelmann-Projekte (mcp-quiver). Abweichungen nur mit Vermerk hier.

## 1. Worum es geht

Diktieren, komplett lokal: Taste halten, sprechen, loslassen — der Text landet in
der App mit dem Fokus. Eine Rust/egui-App für macOS und Linux, die auf beiden
Systemen gleich aussieht und gleich funktioniert.

## 2. Nicht verhandelbar

1. **Datenorientiert.** `fenster::modell::Modell` ist die einzige Wahrheit, die
   Ansichten sind `zeichnen(modell) → Vec<Aktion>`. Kein Zustand in der Darstellung.
2. **Zustände als Summentypen** (`MotorStatus`, `Bildschirm`, `Offen`, `ptt::Zustand`).
3. **Keine Logik in der Darstellung.** Rechnen in `domain` (mit Unit-Tests),
   Geräte und Dateien in `kern`, Ausführen in `fenster::logik`.
4. **Keine Farben, Größen oder Abstände im Code** — nur Tokens aus `tokens/`.
5. **Drei Themes:** hell, dunkel, mono (dazu „System“ folgt hell/dunkel).
6. **Hand-Cursor und Namen** auf allem Klickbaren (`bausteine::klickbar`); der
   Vorschau-Test prüft fehlende Namen und fehlende Schriftzeichen.
7. **Plattformneutral in der Oberfläche.** `cfg(target_os)` nur in `kern::system`,
   `erkennung` und `main.rs`. Unterschiede kommen als Daten (`Plattform`, `Motor`).
8. **Robust:** kein `unwrap`/`expect` außerhalb von Tests; jedes Ergebnis eines
   Arbeitsthreads trägt die Nummer seiner Aufnahme/seines Ladevorgangs und wird
   verworfen, wenn es veraltet ist.
9. **Tests sind Teil der Lieferung.** Ein Fix ohne Test ist ein Fix auf Probe.

## 3. Struktur

```
crates/domain        Katalog, Einstellungen, Verlauf (Swift-kompatibel), PTT-Zustandsmaschine
crates/erkennung     Phonon über Swift-Brücke (macOS, Neural Engine) · sherpa-onnx (Linux, CPU)
  phonon-bruecke/    die einzige Swift-Datei: C-Schnittstelle um PhononCoreML
crates/kern          Aufnahme (cpal, Resampler im Strom), Download+Prüfsummen, Speicher, MCP-Server (127.0.0.1:29813),
                     Selbst-Aktualisieren (aktualisierung.rs: GitHub, SHA256SUMS, Selbsttest, Tausch mit Rückfall),
                     system/{mac,linux}.rs: Einfügen, globale Taste, Freigaben
crates/oberflaeche   Themes aus Tokens, Inter Tight, Lucide-Icons, Bausteine
crates/fenster       eframe-App: modell, ansicht/*, logik, vorschau (Szenen für Tests)
tokens/              Design-Tokens (aus der Swift-Fassung übernommen)
```

Abhängigkeiten: `domain ← kern`, `domain ← erkennung`, `oberflaeche`, alle ← `fenster`.

## 4. Befehle

```bash
# alles prüfen (vor jedem Commit)
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace

# Vorschaubilder aller Zustände nach target/vorschau/ (auch 1× für Nicht-Retina)
cargo test -p tonfeder-fenster --test vorschau

# macOS-App bauen: build/Tonfeder.app (Bündel-ID bleibt `de.weppelmann.phonondiktat` → Freigaben bleiben)
Scripts/bundle-macos.sh

# Linux im Container
docker build -t tonfeder-egui -f packaging/linux/Dockerfile .
```

Auf dem Mac überdeckt Homebrews älteres `cargo` rustup — `~/.rustup/toolchains/stable-*/bin`
vorn in den `PATH`.

Entwicklerhilfen: `TONFEDER_DATEI=<audio>` transkribiert nach dem Start,
`TONFEDER_BILD=<png>` (+ `TONFEDER_BILD_NACH=<s>`) speichert ein Bild des Fensters
und beendet, `TONFEDER_DATEN=<ordner>` lenkt alle Daten um (Tests).
`TONFEDER_UPDATE=aus` schaltet das Selbst-Aktualisieren ab, `TONFEDER_UPDATE_BASIS=<url>`
fragt einen anderen Server als GitHub. Ende-zu-Ende mit echtem DMG:
`TONFEDER_E2E_APP=build/Tonfeder.app cargo test -p tonfeder-kern -- --ignored echtes_dmg`.

## 5. Definition of Done

- [ ] Tests grün, clippy sauber, fmt
- [ ] Vorschaubilder hell/dunkel angesehen, auch 1×
- [ ] auf macOS **und** Linux gebaut
- [ ] keine Tokens umgangen, keine neuen Abhängigkeiten ohne Begründung

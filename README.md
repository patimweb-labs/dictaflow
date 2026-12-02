<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/marke/logo-dark.svg">
    <img alt="DictaFlow" src="docs/marke/logo-light.svg" width="560">
  </picture>
</p>

# DictaFlow

**Deutsch:** [README.de.md](README.de.md)

**Hold a key, speak, release — the recognized text lands in whatever app has
focus.** DictaFlow runs recognition entirely on your machine: no server, no
account, no word limit.

- [What it is](#what-it-is)
- [What it can do](#what-it-can-do)
- [Models](#models)
- [In comparison](#in-comparison)
- [Installation](#installation)
- [Privacy](#privacy)
- [Building from source](#building-from-source)
- [License and thanks](#license-and-thanks)

| Light | Dark |
| --- | --- |
| ![DictaFlow, light theme](docs/bilder/dictaflow-light.png) | ![DictaFlow, dark theme](docs/bilder/dictaflow-dark.png) |

## What it is

DictaFlow is local dictation for macOS, Windows and Linux. Hold a trigger,
speak, release — the recognized text is inserted into the app that currently
has focus. Speech recognition runs on the device: your voice never leaves the
machine, and there is nothing to sign up for.

One codebase, one look, one behaviour. The interface is identical on all three
platforms: a Rust app built with egui.

## What it can do

- **Push-to-talk everywhere.** Hold a key — right ⌥ (Option) by default on
  macOS — or a mouse button, speak, release. Esc discards. It works in any app
  that accepts text: terminal, browser, editor, chat.
- **Fixed target app.** Without a binding the text goes to the focused window;
  with one it always goes to the same app, no matter what is in front.
- **Live transcript.** The text grows while you speak; after about 1.5 s of
  silence the segment is committed. No waiting until the end of a sentence.
- **History that cleans up after itself.** Every dictation lands in the history
  with a timestamp and duration. Old recordings and entries are removed
  automatically after a configurable number of days.
- **Menu bar / tray.** DictaFlow keeps running with the window closed: a
  menu-bar item on macOS, a tray icon on Linux and Windows, toggles dictation,
  shows the window, or quits. While you dictate into another app, a small
  overlay shows that DictaFlow is listening.

## Models

All models are downloaded on first use (or when you switch) and verified
against `SHA256SUMS` where the publisher provides them. Downloads are
resumable.

| Model | Where | Languages | Size | Accuracy · speed |
| --- | --- | --- | --- | --- |
| Phonon-2.5 *(default on macOS)* | macOS only — Neural Engine | 25, auto-detected | ~346 MB | very accurate · very fast |
| Parakeet v3 *(default on Windows/Linux)* | CPU (ONNX), all platforms | 25, auto-detected | ~671 MB | accurate · fast |
| Canary 180M Flash | CPU (ONNX) | 4 (de, en, es, fr) | ~207 MB | solid · fastest |
| Whisper Large v3 Turbo | CPU (ONNX) | 99 | ~1.0 GB | accurate · slower |
| Whisper Small | CPU (ONNX) | 99 | ~375 MB | modest · medium |
| Qwen3-ASR 0.6B | CPU (ONNX) | 30, auto-detected | ~990 MB | accurate · slower |
| Cohere Transcribe | CPU (ONNX) | 14 | ~2.9 GB | most accurate · slowest |

Sizes are the downloaded model files. The accuracy and speed column is a rough
order, not a benchmark — for orientation Phonon-2.5 measures ≈ 6.7 % WER on
German FLEURS. On macOS the default runs on the Neural Engine; everything else
runs on the CPU. Model weights come from
[Fermion Research](https://huggingface.co/FermionResearch) (CC-BY-4.0, derived
from NVIDIA `parakeet-tdt-0.6b-v3`) and the `sherpa-onnx` model collection on
Hugging Face.

## In comparison

- **vs. macOS Dictation.** Apple's built-in dictation needs the operating
  system's approval, sends audio off-device unless explicitly switched, and its
  editing model is Apple's. DictaFlow keeps audio on the machine, works the same
  on Windows and Linux, and inserts text the way you choose (paste or typed).
- **vs. cloud services.** Whisper-as-a-service and company ASR APIs need an
  account, an API key, and a network round trip for every word. DictaFlow has
  no account and no API key; the only network access is a one-time model
  download.
- **vs. other Whisper apps.** Most local transcription apps transcribe a
  recording you made somewhere else. DictaFlow is push-to-talk first: hold,
  speak, and the text lands live in the focused app — no file, no round trip.

## Installation

Download the latest build from
[GitHub Releases](https://github.com/patimweb-labs/dictaflow/releases/latest).

### macOS

1. Open `DictaFlow-<version>-macOS-arm64.dmg` and drag the app to
   *Applications*.
2. **First start:** right-click the app → *Open*. The DMG is ad-hoc signed (no
   certificate in CI), so Gatekeeper asks once.
3. **Permissions:** allow *Microphone* and *Accessibility* (System Settings →
   Privacy & Security). Without Accessibility the app cannot hear the
   push-to-talk key.

### Windows

1. Run `DictaFlow-<version>-Windows-x64-Setup.exe`.
2. If SmartScreen warns, click *More info* → *Run anyway* (the installer is not
   code-signed).
3. Allow microphone access when asked.

### Linux

Download either the AppImage or the `.deb`:

```bash
# AppImage
chmod +x DictaFlow-<version>-x86_64.AppImage
./DictaFlow-<version>-x86_64.AppImage

# .deb
sudo dpkg -i DictaFlow-<version>-x86_64.deb
```

**Push-to-talk on Linux:** there is no universal global hotkey API. Where the
desktop offers one (KDE, GNOME 48+), DictaFlow registers it; otherwise bind a
shortcut yourself. The app exposes `dictaflow --toggle`: point a desktop
shortcut or a custom keybinding at it, and tapping it starts or stops dictation.
On GNOME you can assign the trigger under *Keyboard → Shortcuts*.

## Privacy

- The **only** network access is the model download on first use (or when you
  switch models), from Hugging Face. After that the app talks to nobody.
- Audio, transcripts and history stay on the device:
  - macOS: `~/Library/Application Support/PhononDiktat/`
  - Windows: `%APPDATA%\DictaFlow`
  - Linux: `~/.local/share/dictaflow` (or `$XDG_DATA_HOME/dictaflow`)
- No account, no API key, no telemetry.

## Building from source

Requires a recent Rust toolchain (stable) and, on macOS, the Command Line Tools
or Xcode (for the Swift bridge around PhononCoreML). The commands and the
project layout are documented in [AGENTS.md](AGENTS.md).

```bash
# check everything (before committing)
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# preview images of all states into target/vorschau/
cargo test -p dictaflow-fenster --test vorschau

# macOS app bundle (build/DictaFlow.app)
Scripts/bundle-macos.sh
```

The release workflows (`.github/workflows/`) build the DMG, the AppImage, the
`.deb` and the Windows installer on every tag `v*` and attach them to the
GitHub release.

## License and thanks

Source code MIT. Model weights CC-BY-4.0 (Fermion Research, derived from NVIDIA
`parakeet-tdt-0.6b-v3`), inference runtime Apache-2.0. Fonts under SIL OFL.

Built on top of:

- [Phonon](https://huggingface.co/FermionResearch) and the `sherpa-onnx` model
  collection — the speech models
- [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) — the ONNX runtime
- [Inter Tight](https://rsms.me/inter/) — the interface font
- [Lucide](https://lucide.dev/) — the icons

Details in `NOTICE` and `LICENSE` in the repo.

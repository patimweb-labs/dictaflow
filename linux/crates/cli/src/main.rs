//! `dictaflow` — the command line for DictaFlow on Linux.
//!
//! `--toggle` forwards to the already-running GUI through GApplication's remote
//! action mechanism, which is what lets a desktop keyboard shortcut start and
//! stop dictation from anywhere.

use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use gio::prelude::*;

use dictaflow_core::asr::Recognizer;
use dictaflow_core::catalog;
use dictaflow_core::config::Config;
use dictaflow_core::decode::decode_audio_file;
use dictaflow_core::download::{self, Cancelled};
use dictaflow_core::models_root;

const APP_ID: &str = "com.patimweb.DictaFlow";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("--help") | Some("help") | Some("-h") => {
            usage();
            Ok(())
        }
        Some("--list") | Some("list") => list(),
        Some("--install") | Some("install") => {
            let id = args
                .get(1)
                .context("--install <id> — z. B. --install parakeet-0.6b-v3")?;
            install(id)
        }
        Some("transcribe") => {
            let path = args.get(1).context("transcribe <datei>")?;
            transcribe(PathBuf::from(path))
        }
        Some("--toggle") | Some("toggle") => toggle(),
        Some("--version") | Some("version") => {
            println!("dictaflow {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some(other) => {
            usage();
            bail!("unbekannter Befehl {other}")
        }
    }
}

fn usage() {
    println!(
        "dictaflow — lokales Diktat für Linux

  dictaflow --list                  Modelle anzeigen
  dictaflow --install <id>          Modell herunterladen und aktivieren
  dictaflow transcribe <datei>      Audiodatei transkribieren (wav/flac/mp3/ogg)
  dictaflow --toggle                Aufnahme in der laufenden GUI starten/stoppen
"
    );
}

fn list() -> Result<()> {
    let config = Config::load();
    let root = models_root();
    for spec in catalog::all() {
        let installed = if spec.is_installed(&root) {
            "geladen"
        } else {
            "—"
        };
        let active = if config.model_id == spec.id { "*" } else { " " };
        println!(
            "{active} {:<20} {:>4} MB  {:<9} {}",
            spec.id,
            spec.megabytes(),
            installed,
            spec.title
        );
    }
    Ok(())
}

fn install(id: &str) -> Result<()> {
    let spec = catalog::named(id).with_context(|| {
        format!(
            "unbekanntes Modell {id}; bekannt: {}",
            catalog::all()
                .iter()
                .map(|s| s.id)
                .collect::<Vec<_>>()
                .join(", ")
        )
    })?;
    let root = models_root();
    if spec.is_installed(&root) {
        println!("{} ist bereits geladen.", spec.title);
        return Ok(());
    }

    let cancelled = Cancelled::new();
    let mut last = 0u32;
    download::install(spec, &root, &cancelled, |progress| {
        let percent = (progress.fraction() * 100.0) as u32;
        if percent >= last + 2 {
            last = percent;
            println!("{percent:>3} %  {}", progress.file);
        }
    })?;

    let mut config = Config::load();
    config.model_id = spec.id.to_string();
    config.save()?;
    println!("fertig: {}", spec.dir(&root).display());
    Ok(())
}

fn transcribe(path: PathBuf) -> Result<()> {
    let config = Config::load();
    let recognizer = Recognizer::load(config.model(), &models_root())?;
    let started = std::time::Instant::now();

    let decoded = decode_audio_file(&path)?;
    let text = recognizer.transcribe(&decoded.samples)?;
    let elapsed = started.elapsed();

    println!("{text}");
    eprintln!(
        "({:.1} s Audio in {:.2} s · {:.0}× Echtzeit)",
        decoded.samples.len() as f32 / 16_000.0,
        elapsed.as_secs_f32(),
        (decoded.samples.len() as f32 / 16_000.0) / elapsed.as_secs_f32().max(0.001)
    );
    Ok(())
}

/// Forwards the "toggle" action to the running GUI instance.
fn toggle() -> Result<()> {
    let app = gio::Application::builder().application_id(APP_ID).build();
    app.register(None::<&gio::Cancellable>)?;
    app.activate_action("toggle", None);
    // Give the D-Bus message a moment to be delivered before we exit.
    std::thread::sleep(std::time::Duration::from_millis(250));
    Ok(())
}

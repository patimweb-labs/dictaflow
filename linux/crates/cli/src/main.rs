use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};

use dictaflow_core::asr::Recognizer;
use dictaflow_core::audio::{self, Capture, TARGET_RATE};
use dictaflow_core::catalog;
use dictaflow_core::config::{models_root, Config};
use dictaflow_core::download;
use dictaflow_core::insert;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("--help") | Some("help") => {
            usage();
            Ok(())
        }
        Some("model") => model_command(&args[1..]),
        Some("doctor") => doctor(),
        Some("file") => transcribe_file(&args[1..]),
        Some("listen") => listen(&args[1..]),
        Some("install-sherpa") => install_sherpa(),
        Some(other) => {
            usage();
            bail!("unknown command {other}")
        }
    }
}

fn usage() {
    println!(
        "dictaflow — lokales Diktat fuer Linux

  dictaflow model list              Katalog anzeigen
  dictaflow model install <id>      Modell laden
  dictaflow model use <id>          Modell aktivieren
  dictaflow install-sherpa          sherpa-onnx nach ~/.local/share/dictaflow laden
  dictaflow doctor                  Werkzeuge pruefen
  dictaflow file <wav>              Datei transkribieren
  dictaflow listen [--seconds N]    aufnehmen, erkennen, einfuegen
"
    );
}

fn model_command(args: &[String]) -> Result<()> {
    let mut config = Config::load();
    let root = models_root();
    match args.first().map(String::as_str) {
        Some("list") | None => {
            for spec in catalog::all() {
                let installed = if spec.is_installed(&root) { "geladen" } else { "—" };
                let active = if config.model_id == spec.id { "*" } else { " " };
                println!(
                    "{active} {:<22} {:>4} MB  {:<12} {}",
                    spec.id,
                    spec.megabytes(),
                    installed,
                    spec.title
                );
            }
            Ok(())
        }
        Some("install") => {
            let id = args.get(1).context("model install <id>")?;
            let spec = catalog::named(id).with_context(|| {
                format!("unbekanntes Modell {id}; bekannt: {}", catalog::all().iter().map(|s| s.id).collect::<Vec<_>>().join(", "))
            })?;
            let mut last = 0;
            download::install(spec, &root, |progress| {
                let percent = (progress.fraction() * 100.0) as u32;
                if percent >= last + 2 {
                    last = percent;
                    println!("{percent:>3} %  {}", progress.file);
                }
            })?;
            config.model_id = spec.id.to_string();
            config.save()?;
            println!("fertig: {}", spec.dir(&root).display());
            Ok(())
        }
        Some("use") => {
            let id = args.get(1).context("model use <id>")?;
            let spec = catalog::named(id).with_context(|| format!("unbekanntes Modell {id}"))?;
            if !spec.is_installed(&root) {
                bail!("{} ist nicht geladen — erst `dictaflow model install {}`", spec.id, spec.id);
            }
            config.model_id = spec.id.to_string();
            config.save()?;
            println!("aktiv: {}", spec.title);
            Ok(())
        }
        Some(other) => bail!("unbekannter model-Befehl {other}"),
    }
}

fn transcribe_file(args: &[String]) -> Result<()> {
    let path = PathBuf::from(args.first().context("file <wav>")?);
    let config = Config::load();
    let recognizer = Recognizer::new(config.model(), &models_root());
    let started = std::time::Instant::now();
    let text = recognizer.transcribe(&path)?;
    let elapsed = started.elapsed();
    println!("{text}");
    eprintln!("({:.2} s)", elapsed.as_secs_f32());
    Ok(())
}

fn listen(args: &[String]) -> Result<()> {
    let seconds: Option<f32> = args
        .iter()
        .position(|arg| arg == "--seconds")
        .and_then(|index| args.get(index + 1))
        .and_then(|value| value.parse().ok());

    let config = Config::load();
    let capture = Capture::start(None)?;
    eprintln!(
        "aufnahme laeuft ({} Hz) — Enter beendet{}",
        capture.sample_rate,
        seconds.map(|s| format!(", sonst nach {s} s")).unwrap_or_default()
    );

    if let Some(limit) = seconds {
        let started = std::time::Instant::now();
        while started.elapsed().as_secs_f32() < limit {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    } else {
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
    }

    let rate = capture.sample_rate;
    let samples = capture.stop();
    let samples = audio::resample(&samples, rate, TARGET_RATE);

    let wav = std::env::temp_dir().join("dictaflow-listen.wav");
    audio::write_wav(&samples, TARGET_RATE, &wav)?;

    let recognizer = Recognizer::new(config.model(), &models_root());
    let text = recognizer.transcribe(&wav)?;
    println!("{text}");

    match insert::deliver(&text, config.insert_mode) {
        insert::Delivered::Typed(tool) => eprintln!("eingefuegt ({tool})"),
        insert::Delivered::Copied(tool) => {
            eprintln!("in der Zwischenablage ({tool}) — bitte einfuegen")
        }
        insert::Delivered::NotPossible(reason) => eprintln!("{reason}"),
    }
    if config.press_return_after_insert {
        insert::press_return();
    }
    Ok(())
}

fn doctor() -> Result<()> {
    println!("Sitzung: {:?}", insert::session());
    match insert::typing_tool() {
        Some((name, path)) => println!("tippen: {name} ({})", path.display()),
        None => println!("tippen: kein Werkzeug (wtype, ydotool oder xdotool installieren)"),
    }
    println!(
        "sherpa: {}",
        dictaflow_core::asr::binary().display()
    );
    let root = models_root();
    for spec in catalog::all() {
        println!(
            "modell {}: {}",
            spec.id,
            if spec.is_installed(&root) { "geladen" } else { "fehlt" }
        );
    }
    println!("konfiguration: {}", Config::path().display());
    Ok(())
}

/// Fetches the sherpa-onnx release tarball and unpacks it next to the app data.
/// Doing it here keeps the packages free of a 30 MB binary that most users will
/// download once and never look at.
fn install_sherpa() -> Result<()> {
    const VERSION: &str = "v2.0.3";
    const ASSET: &str = "sherpa-onnx-v2.0.3-linux-x64-shared-no-tts.tar.bz2";
    let target = dirs::data_dir()
        .context("no data dir")?
        .join("dictaflow")
        .join("sherpa");
    std::fs::create_dir_all(&target)?;

    let url = format!("https://github.com/k2-fsa/sherpa-onnx/releases/download/{VERSION}/{ASSET}");
    println!("lade {url}");
    let agent = ureq::AgentBuilder::new()
        .user_agent(concat!("DictaFlow/", env!("CARGO_PKG_VERSION")))
        .build();
    let response = agent.get(&url).call()?;
    let archive = target.join("sherpa.tar.bz2");
    let mut reader = response.into_reader();
    let mut file = std::fs::File::create(&archive)?;
    std::io::copy(&mut reader, &mut file)?;

    let status = Command::new("tar")
        .arg("-xjf")
        .arg(&archive)
        .arg("-C")
        .arg(&target)
        .status()
        .context("tar not found")?;
    if !status.success() {
        bail!("tar failed");
    }
    let _ = std::fs::remove_file(&archive);

    let binaries = find_dir(&target, "bin")?;
    println!("sherpa liegt in {}", binaries.display());
    println!(
        "setze DICTAFLOW_SHERPA={}",
        first_binary(&binaries)?.display()
    );
    Ok(())
}

fn find_dir(root: &Path, name: &str) -> Result<PathBuf> {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir)?.flatten() {
            if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                if entry.file_name() == name {
                    return Ok(entry.path());
                }
                stack.push(entry.path());
            }
        }
    }
    bail!("no {name} directory below {}", root.display())
}

fn first_binary(dir: &Path) -> Result<PathBuf> {
    for entry in std::fs::read_dir(dir)?.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.contains("sherpa-onnx-offline") || name.contains("non-streaming-asr") {
            return Ok(entry.path());
        }
    }
    bail!("no sherpa binary in {}", dir.display())
}

//! Speech recognition, driven through the sherpa-onnx command line.
//!
//! Why a subprocess instead of FFI: the sherpa-onnx project publishes a self-contained
//! binary per platform, it links cleanly inside a Flatpak sandbox, and it keeps this
//! crate free of a C++ build step. The cost is one process per decode, which at
//! ~0.2 s for a 10 s clip is not worth optimising away.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};

use crate::catalog::ModelSpec;

/// Where the bundled binary sits: next to the app in release builds, on PATH in a
/// development checkout (`cargo run`, `sherpa-onnx` installed by hand).
pub fn binary() -> PathBuf {
    if let Ok(explicit) = std::env::var("DICTAFLOW_SHERPA") {
        return PathBuf::from(explicit);
    }
    let candidates = [
        "sherpa-onnx-non-streaming-asr",
        "sherpa-onnx-offline",
    ];
    for name in candidates {
        if let Ok(exe) = std::env::current_exe() {
            let sibling = exe.parent().unwrap_or(Path::new(".")).join(name);
            if sibling.is_file() {
                return sibling;
            }
        }
        if which(name).is_some() {
            return PathBuf::from(name);
        }
    }
    PathBuf::from(candidates[0])
}

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

pub struct Recognizer {
    pub model: &'static ModelSpec,
    pub model_dir: PathBuf,
    pub threads: usize,
}

impl Recognizer {
    pub fn new(model: &'static ModelSpec, models_root: &Path) -> Self {
        let threads = std::thread::available_parallelism()
            .map(|count| count.get().min(4))
            .unwrap_or(2);
        Self {
            model,
            model_dir: model.dir(models_root),
            threads,
        }
    }

    /// Transcribes a 16 kHz mono WAV file.
    pub fn transcribe(&self, wav: &Path) -> Result<String> {
        if !self.model.is_installed(self.model_dir.parent().unwrap_or(Path::new("."))) {
            bail!("model {} is not downloaded", self.model.id);
        }
        let binary = binary();
        if which(binary.to_str().unwrap_or_default()).is_none() && !binary.is_file() {
            bail!(
                "sherpa-onnx not found — install it or set DICTAFLOW_SHERPA to the binary"
            );
        }

        let output = Command::new(&binary)
            .arg(format!(
                "--tokens={}",
                self.model_dir.join("tokens.txt").display()
            ))
            .arg(format!(
                "--encoder={}",
                self.model_dir.join("encoder.int8.onnx").display()
            ))
            .arg(format!(
                "--decoder={}",
                self.model_dir.join("decoder.int8.onnx").display()
            ))
            .arg(format!(
                "--joiner={}",
                self.model_dir.join("joiner.int8.onnx").display()
            ))
            .arg("--model-type=nemo_transducer")
            .arg(format!("--num-threads={}", self.threads))
            .arg(wav)
            .output()
            .with_context(|| format!("running {}", binary.display()))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            bail!("sherpa-onnx failed: {}", stderr.trim());
        }

        // The CLI prints a JSON result per file; fall back to the plain line if the
        // build in use only prints text.
        let stdout = String::from_utf8_lossy(&output.stdout);
        Ok(extract_text(&stdout))
    }
}

fn extract_text(stdout: &str) -> String {
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix('{') {
            let candidate = format!("{{{}", rest);
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&candidate) {
                if let Some(text) = value.get("text").and_then(|t| t.as_str()) {
                    return text.trim().to_string();
                }
            }
        }
    }
    stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.trim())
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

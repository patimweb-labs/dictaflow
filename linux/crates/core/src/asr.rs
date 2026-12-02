//! Speech recognition, in-process, through the official `sherpa-onnx` crate.
//!
//! No helper binary, no network at decode time. The recogniser loads the model
//! once and is reused for every take — loading the 650 MB encoder is the slow
//! part (~1–3 s) and happens only when the model is switched.
//!
//! The model family is the NeMo transducer (parakeet-tdt-0.6b), the same model
//! the macOS build's Phonon engine is derived from. Decoding runs on the CPU.

use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::{bail, Result};
use sherpa_onnx::{OfflineRecognizer, OfflineRecognizerConfig, OfflineTransducerModelConfig};

use crate::catalog::ModelSpec;
use crate::text;

/// A loaded recogniser, safe to share across worker threads. Decodes are
/// serialised through a mutex so the underlying session is never used from two
/// threads at once.
#[derive(Clone)]
pub struct Recognizer {
    inner: Arc<Mutex<OfflineRecognizer>>,
    pub model_id: &'static str,
}

impl Recognizer {
    /// Loads the model from the catalogue. Returns an error with a German
    /// message when the model files are missing or the engine cannot start.
    pub fn load(model: &'static ModelSpec, models_root: &Path) -> Result<Self> {
        if !model.is_installed(models_root) {
            bail!(
                "Modell „{}“ ist nicht geladen — bitte zuerst herunterladen.",
                model.title
            );
        }

        let dir = model.dir(models_root);
        let threads = std::thread::available_parallelism()
            .map(|count| count.get().min(4) as i32)
            .unwrap_or(2);

        let mut config = OfflineRecognizerConfig::default();
        config.model_config.transducer = OfflineTransducerModelConfig {
            encoder: Some(path(&dir, "encoder.int8.onnx")),
            decoder: Some(path(&dir, "decoder.int8.onnx")),
            joiner: Some(path(&dir, "joiner.int8.onnx")),
        };
        config.model_config.tokens = Some(path(&dir, "tokens.txt"));
        config.model_config.model_type = Some("nemo_transducer".to_string());
        config.model_config.num_threads = threads;
        // The transducer expects 16 kHz feature frames.
        config.feat_config.sample_rate = 16_000;

        let inner = OfflineRecognizer::create(&config).ok_or_else(|| {
            anyhow::anyhow!(
                "Das Modell „{}“ konnte nicht geladen werden. Die Dateien sind \
                 möglicherweise beschädigt — löschen und neu laden hilft.",
                model.title
            )
        })?;

        Ok(Self {
            inner: Arc::new(Mutex::new(inner)),
            model_id: model.id,
        })
    }

    /// Whether this recogniser has the given model loaded.
    pub fn is(&self, model_id: &str) -> bool {
        self.model_id == model_id
    }

    /// Transcribes 16 kHz mono `f32` samples.
    pub fn transcribe(&self, samples: &[f32]) -> Result<String> {
        if samples.is_empty() {
            return Ok(String::new());
        }
        let recognizer = self
            .inner
            .lock()
            .map_err(|_| anyhow::anyhow!("Der Recognizer ist gerade blockiert."))?;
        let stream = recognizer.create_stream();
        stream.accept_waveform(16_000, samples);
        recognizer.decode(&stream);
        let text = stream
            .get_result()
            .map(|result| result.text)
            .unwrap_or_default();
        Ok(text::normalize(&text))
    }

    /// Transcribes an already-decoded 16 kHz mono buffer (convenience for the
    /// live path, which holds samples directly).
    pub fn transcribe_segment(&self, samples: &[f32]) -> Result<String> {
        self.transcribe(samples)
    }
}

fn path(dir: &Path, file: &str) -> String {
    dir.join(file).to_string_lossy().into_owned()
}

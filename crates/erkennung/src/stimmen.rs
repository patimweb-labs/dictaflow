//! Stimm-Signaturen für die Sprechertrennung im Gespräch: ein kleines,
//! frei ladbares Modell (3D-Speaker CAM++, sherpa-onnx) macht aus einer
//! Äußerung einen Vektor; ähnliche Vektoren heißen: dieselbe Person. Die
//! Zuordnung selbst ist rein und liegt in `domain::gespraech::Stimmen`.

use std::path::Path;

/// Kürzer (Proben, 16 kHz) gibt es keine brauchbare Signatur.
const MIN_PROBEN: usize = 16_000 * 2 / 5;

pub struct Stimmerkennung {
    ex: sherpa_onnx::SpeakerEmbeddingExtractor,
}

impl Stimmerkennung {
    /// Lädt das Modell; `None`, wenn die Datei fehlt oder nicht lesbar ist.
    pub fn laden(datei: &Path) -> Option<Stimmerkennung> {
        if !datei.exists() {
            return None;
        }
        let config = sherpa_onnx::SpeakerEmbeddingExtractorConfig {
            model: Some(datei.to_string_lossy().into_owned()),
            num_threads: 1,
            ..Default::default()
        };
        sherpa_onnx::SpeakerEmbeddingExtractor::create(&config).map(|ex| Stimmerkennung { ex })
    }

    /// Die Signatur einer Äußerung (16 kHz mono); `None`, wenn sie zu kurz ist.
    pub fn signatur(&self, proben: &[f32]) -> Option<Vec<f32>> {
        if proben.len() < MIN_PROBEN {
            return None;
        }
        let strom = self.ex.create_stream()?;
        strom.accept_waveform(16_000, proben);
        strom.input_finished();
        if !self.ex.is_ready(&strom) {
            return None;
        }
        self.ex.compute(&strom)
    }
}

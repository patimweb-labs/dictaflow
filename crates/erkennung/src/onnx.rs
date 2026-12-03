//! ONNX-Modelle über sherpa-onnx auf der CPU: Phonon-2.5 als NeMo-Transducer
//! (die sherpa-onnx-Graphen von Parakeet TDT 0.6B mit Fermions Gewichten).

use std::path::Path;
use std::sync::Mutex;

use sherpa_onnx::{OfflineRecognizer, OfflineRecognizerConfig, OfflineTransducerModelConfig};

pub struct Innen {
    erkenner: Mutex<OfflineRecognizer>,
}

impl Innen {
    pub fn laden(
        ordner: &Path,
        fortschritt: &mut dyn FnMut(&str, Option<f32>),
    ) -> Result<Self, String> {
        fortschritt("Modell wird geladen …", None);
        let datei = |name: &str| Some(ordner.join(name).to_string_lossy().into_owned());
        // Gemessen auf einem M2 und in Containern: vier Threads sind schneller
        // als alle Kerne (die Effizienzkerne bremsen die Matrixarbeit).
        let threads = std::thread::available_parallelism()
            .map(|n| n.get().min(4) as i32)
            .unwrap_or(2);
        let mut c = OfflineRecognizerConfig::default();
        let mc = &mut c.model_config;
        mc.transducer = OfflineTransducerModelConfig {
            encoder: datei("encoder.int8.onnx"),
            decoder: datei("decoder.int8.onnx"),
            joiner: datei("joiner.int8.onnx"),
        };
        mc.tokens = datei("tokens.txt");
        mc.model_type = Some("nemo_transducer".into());
        mc.num_threads = threads;
        c.feat_config.sample_rate = crate::RATE as i32;
        let erkenner = OfflineRecognizer::create(&c)
            .ok_or_else(|| "Die Modelldateien sind unvollständig oder beschädigt.".to_string())?;
        fortschritt("Warmlaufen …", None);
        let s = erkenner.create_stream();
        s.accept_waveform(crate::RATE as i32, &vec![0.0; crate::RATE as usize]);
        erkenner.decode(&s);
        Ok(Self {
            erkenner: Mutex::new(erkenner),
        })
    }

    pub fn erkennen(&self, samples: &[f32]) -> Result<String, String> {
        let e = self
            .erkenner
            .lock()
            .map_err(|_| "Erkenner blockiert".to_string())?;
        let s = e.create_stream();
        s.accept_waveform(crate::RATE as i32, samples);
        e.decode(&s);
        Ok(s.get_result().map(|r| r.text).unwrap_or_default())
    }
}

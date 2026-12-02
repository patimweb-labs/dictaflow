//! ONNX-Modelle über sherpa-onnx auf der CPU: Parakeet (Transducer), Canary,
//! Whisper, Qwen3-ASR und Cohere Transcribe.

use std::path::Path;
use std::sync::Mutex;

use dictaflow_domain::katalog::{Bauart, Modell};
use sherpa_onnx::{
    OfflineCanaryModelConfig, OfflineCohereTranscribeModelConfig, OfflineQwen3ASRModelConfig,
    OfflineRecognizer, OfflineRecognizerConfig, OfflineTransducerModelConfig,
    OfflineWhisperModelConfig,
};

pub struct Innen {
    erkenner: Mutex<OfflineRecognizer>,
}

impl Innen {
    pub fn laden(
        modell: &Modell,
        ordner: &Path,
        sprache: &str,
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
        match modell.bauart {
            Bauart::Transducer => {
                mc.transducer = OfflineTransducerModelConfig {
                    encoder: datei("encoder.int8.onnx"),
                    decoder: datei("decoder.int8.onnx"),
                    joiner: datei("joiner.int8.onnx"),
                };
                mc.tokens = datei("tokens.txt");
                mc.model_type = Some("nemo_transducer".into());
            }
            Bauart::Canary => {
                mc.canary = OfflineCanaryModelConfig {
                    encoder: datei("encoder.int8.onnx"),
                    decoder: datei("decoder.int8.onnx"),
                    src_lang: Some(sprache.into()),
                    tgt_lang: Some(sprache.into()),
                    use_pnc: true,
                };
                mc.tokens = datei("tokens.txt");
            }
            Bauart::Whisper(praefix) => {
                mc.whisper = OfflineWhisperModelConfig {
                    encoder: datei(&format!("{praefix}-encoder.int8.onnx")),
                    decoder: datei(&format!("{praefix}-decoder.int8.onnx")),
                    language: Some(sprache.into()),
                    task: Some("transcribe".into()),
                    tail_paddings: -1,
                    ..Default::default()
                };
                mc.tokens = datei(&format!("{praefix}-tokens.txt"));
            }
            Bauart::Qwen3 => {
                mc.qwen3_asr = OfflineQwen3ASRModelConfig {
                    conv_frontend: datei("conv_frontend.onnx"),
                    encoder: datei("encoder.int8.onnx"),
                    decoder: datei("decoder.int8.onnx"),
                    tokenizer: datei("tokenizer"),
                    max_new_tokens: 512,
                    ..Default::default()
                };
            }
            Bauart::Cohere => {
                mc.cohere_transcribe = OfflineCohereTranscribeModelConfig {
                    encoder: datei("encoder.int8.onnx"),
                    decoder: datei("decoder.int8.onnx"),
                    language: Some(sprache.into()),
                    use_punct: true,
                    use_itn: true,
                };
                mc.tokens = datei("tokens.txt");
            }
            Bauart::Phonon => return Err("Phonon läuft nicht über ONNX.".into()),
        }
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

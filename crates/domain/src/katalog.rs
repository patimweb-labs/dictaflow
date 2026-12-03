//! Die Sprachmodelle, die DictaFlow laden kann.
//!
//! Auf dem Mac rechnet Phonon (CoreML, Neural Engine), auf Linux dasselbe
//! Grundmodell — NVIDIA Parakeet TDT 0.6B — als ONNX über sherpa-onnx auf der
//! CPU. Welcher Katalog gilt, entscheidet der Motor, nicht ein `cfg` hier.

/// Die Laufzeit, die ein Modell ausführt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motor {
    /// PhononCoreML auf der Neural Engine (macOS).
    Phonon,
    /// sherpa-onnx auf der CPU (Linux).
    Onnx,
}

impl Motor {
    /// Wie die Oberfläche den Rechenort nennt.
    pub fn rechenort(self) -> &'static str {
        match self {
            Motor::Phonon => "Neural Engine",
            Motor::Onnx => "CPU",
        }
    }
}

/// Wie ein ONNX-Modell aufgebaut ist — bestimmt, wie sherpa-onnx es lädt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bauart {
    Phonon,
    /// NeMo-Transducer (Parakeet).
    Transducer,
    /// NeMo Canary: Sprache muss angegeben werden.
    Canary,
    /// Whisper; der Präfix der Dateien (`small`, `turbo`).
    Whisper(&'static str),
    /// Qwen3-ASR (Encoder + LLM-Decoder), erkennt die Sprache selbst.
    Qwen3,
    /// Cohere Transcribe: Sprache muss angegeben werden.
    Cohere,
}

/// Eine Datei eines Modells mit ihrer veröffentlichten Größe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Datei {
    pub pfad: &'static str,
    pub bytes: u64,
    /// Muss vorhanden sein, damit das Modell startet (Lizenztexte nicht).
    pub noetig: bool,
}

const fn d(pfad: &'static str, bytes: u64) -> Datei {
    Datei {
        pfad,
        bytes,
        noetig: true,
    }
}

const fn beiwerk(pfad: &'static str, bytes: u64) -> Datei {
    Datei {
        pfad,
        bytes,
        noetig: false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Modell {
    pub id: &'static str,
    pub motor: Motor,
    pub titel: &'static str,
    pub beschreibung: &'static str,
    /// Hugging-Face-Repo (`eigentuemer/name`) oder eine volle Basis-URL
    /// (`https://…`), z. B. eine GitHub-Release mit den Modelldateien.
    pub repo: &'static str,
    /// Ordner unter dem Modellverzeichnis.
    pub ordner: &'static str,
    /// Sprachen-IDs; leer heißt nichts, mehrere heißt: erkennt selbst.
    pub sprachen: &'static [&'static str],
    pub sprachen_text: &'static str,
    pub empfohlen: bool,
    pub dateien: &'static [Datei],
    /// Ob `SHA256SUMS` veröffentlicht ist und geprüft wird.
    pub pruefsummen: bool,
    pub bauart: Bauart,
    /// Grobe Einordnung 1–5 (eigene Messung, siehe docs/modelle.md).
    pub genauigkeit: u8,
    pub tempo: u8,
    /// Muss die Sprache vorgegeben werden (statt sie selbst zu erkennen)?
    pub sprache_vorgeben: bool,
}

impl Modell {
    pub fn bytes(&self) -> u64 {
        self.dateien.iter().map(|d| d.bytes).sum()
    }

    pub fn megabytes(&self) -> u64 {
        (self.bytes() as f64 / 1_000_000.0).round() as u64
    }

    pub fn url(&self, datei: &str) -> String {
        if self.repo.starts_with("https://") {
            return format!("{}/{}", self.repo.trim_end_matches('/'), datei);
        }
        format!(
            "https://huggingface.co/{}/resolve/main/{}",
            self.repo, datei
        )
    }

    pub fn mehrsprachig(&self) -> bool {
        self.sprachen.len() > 1
    }

    pub fn kann(&self, sprache: &str) -> bool {
        self.sprachen.contains(&sprache)
    }

    /// Die Sprache, in der das Modell erkennen soll: die gewählte, wenn es sie
    /// kann, sonst Englisch (das können alle).
    pub fn sprache_fuer(&self, gewaehlt: &str) -> &'static str {
        self.sprachen
            .iter()
            .find(|s| **s == gewaehlt)
            .copied()
            .unwrap_or("en")
    }
}

/// Die 25 Sprachen von Phonon-2.5 und Parakeet v3, mit der Wortfehlerrate von
/// Phonon-2.5 auf FLEURS in Prozent. Das Modell wählt die Sprache selbst; die
/// Liste ist eine Beschriftung, kein Schalter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sprache {
    pub id: &'static str,
    pub name: &'static str,
    pub wer: f32,
}

pub const SPRACHEN: &[Sprache] = &[
    Sprache {
        id: "en",
        name: "Englisch",
        wer: 6.58,
    },
    Sprache {
        id: "de",
        name: "Deutsch",
        wer: 6.67,
    },
    Sprache {
        id: "fr",
        name: "Französisch",
        wer: 8.12,
    },
    Sprache {
        id: "es",
        name: "Spanisch",
        wer: 4.80,
    },
    Sprache {
        id: "it",
        name: "Italienisch",
        wer: 5.21,
    },
    Sprache {
        id: "pt",
        name: "Portugiesisch",
        wer: 6.53,
    },
    Sprache {
        id: "nl",
        name: "Niederländisch",
        wer: 9.21,
    },
    Sprache {
        id: "pl",
        name: "Polnisch",
        wer: 10.20,
    },
    Sprache {
        id: "ru",
        name: "Russisch",
        wer: 8.67,
    },
    Sprache {
        id: "uk",
        name: "Ukrainisch",
        wer: 7.89,
    },
    Sprache {
        id: "ro",
        name: "Rumänisch",
        wer: 11.88,
    },
    Sprache {
        id: "cs",
        name: "Tschechisch",
        wer: 10.40,
    },
    Sprache {
        id: "sk",
        name: "Slowakisch",
        wer: 8.89,
    },
    Sprache {
        id: "bg",
        name: "Bulgarisch",
        wer: 13.34,
    },
    Sprache {
        id: "hr",
        name: "Kroatisch",
        wer: 12.24,
    },
    Sprache {
        id: "sv",
        name: "Schwedisch",
        wer: 14.53,
    },
    Sprache {
        id: "da",
        name: "Dänisch",
        wer: 18.20,
    },
    Sprache {
        id: "fi",
        name: "Finnisch",
        wer: 12.02,
    },
    Sprache {
        id: "et",
        name: "Estnisch",
        wer: 11.91,
    },
    Sprache {
        id: "lv",
        name: "Lettisch",
        wer: 14.92,
    },
    Sprache {
        id: "lt",
        name: "Litauisch",
        wer: 17.94,
    },
    Sprache {
        id: "hu",
        name: "Ungarisch",
        wer: 15.45,
    },
    Sprache {
        id: "sl",
        name: "Slowenisch",
        wer: 18.53,
    },
    Sprache {
        id: "mt",
        name: "Maltesisch",
        wer: 17.91,
    },
    Sprache {
        id: "el",
        name: "Griechisch",
        wer: 20.83,
    },
];

const ALLE_SPRACHEN: &[&str] = &[
    "en", "de", "fr", "es", "it", "pt", "nl", "pl", "ru", "uk", "ro", "cs", "sk", "bg", "hr", "sv",
    "da", "fi", "et", "lv", "lt", "hu", "sl", "mt", "el",
];

pub fn sprache(id: &str) -> Option<&'static Sprache> {
    SPRACHEN.iter().find(|s| s.id == id)
}

pub const PHONON_25: Modell = Modell {
    id: "phonon-2.5",
    motor: Motor::Phonon,
    titel: "Phonon-2.5",
    beschreibung: "25 Sprachen, erkennt die Sprache selbst",
    repo: "FermionResearch/Phonon-2.5-CoreML",
    ordner: "Phonon-2.5-CoreML",
    sprachen: ALLE_SPRACHEN,
    sprachen_text: "25 Sprachen",
    empfohlen: true,
    pruefsummen: true,
    bauart: Bauart::Phonon,
    genauigkeit: 4,
    tempo: 5,
    sprache_vorgeben: false,
    dateien: &[
        d("manifest.json", 577),
        d("decoder.bin", 13_301_279),
        beiwerk("SHA256SUMS", 1_982),
        beiwerk("NOTICE", 1_908),
        beiwerk("LICENSE-WEIGHTS-CC-BY-4.0.txt", 0),
        beiwerk("LICENSE-RUNTIME-Apache-2.0.txt", 0),
        d("Phonon-2.5.mlpackage/Manifest.json", 617),
        d(
            "Phonon-2.5.mlpackage/Data/com.apple.CoreML/model.mlmodel",
            2_500_522,
        ),
        d(
            "Phonon-2.5.mlpackage/Data/com.apple.CoreML/weights/weight.bin",
            330_118_656,
        ),
    ],
};

pub const PHONON_25_EN: Modell = Modell {
    id: "phonon-2.5-en",
    motor: Motor::Phonon,
    titel: "Phonon-2.5 English",
    beschreibung: "Nur Englisch, dafür auf Englisch etwas genauer",
    repo: "FermionResearch/Phonon-2.5-English-CoreML",
    ordner: "Phonon-2.5-English-CoreML",
    sprachen: &["en"],
    sprachen_text: "Englisch",
    empfohlen: false,
    pruefsummen: true,
    bauart: Bauart::Phonon,
    genauigkeit: 4,
    tempo: 5,
    sprache_vorgeben: false,
    dateien: &[
        d("manifest.json", 597),
        d("decoder.bin", 13_301_279),
        beiwerk("SHA256SUMS", 2_006),
        beiwerk("NOTICE", 1_901),
        beiwerk("LICENSE-WEIGHTS-CC-BY-4.0.txt", 0),
        beiwerk("LICENSE-RUNTIME-Apache-2.0.txt", 0),
        d("Phonon-2.5-English.mlpackage/Manifest.json", 617),
        d(
            "Phonon-2.5-English.mlpackage/Data/com.apple.CoreML/model.mlmodel",
            2_500_482,
        ),
        d(
            "Phonon-2.5-English.mlpackage/Data/com.apple.CoreML/weights/weight.bin",
            329_432_768,
        ),
    ],
};

pub const PHONON_2: Modell = Modell {
    id: "phonon-2",
    motor: Motor::Phonon,
    titel: "Phonon-2",
    beschreibung: "Vorgänger, nur Englisch — auf sechs von sieben Sets schwächer als 2.5",
    repo: "FermionResearch/Phonon-2-CoreML",
    ordner: "Phonon-2-CoreML",
    sprachen: &["en"],
    sprachen_text: "Englisch",
    empfohlen: false,
    pruefsummen: true,
    bauart: Bauart::Phonon,
    genauigkeit: 3,
    tempo: 5,
    sprache_vorgeben: false,
    dateien: &[
        d("manifest.json", 1_428),
        d("decoder.bin", 13_301_279),
        beiwerk("SHA256SUMS", 1_598),
        beiwerk("NOTICE", 3_084),
        beiwerk("LICENSE-WEIGHTS-CC-BY-4.0.txt", 0),
        beiwerk("LICENSE-CODE-Apache-2.0.txt", 0),
        d("Phonon-2.mlpackage/Manifest.json", 617),
        d(
            "Phonon-2.mlpackage/Data/com.apple.CoreML/model.mlmodel",
            2_500_482,
        ),
        d(
            "Phonon-2.mlpackage/Data/com.apple.CoreML/weights/weight.bin",
            329_186_560,
        ),
    ],
};

pub const PARAKEET_V3: Modell = Modell {
    id: "parakeet-0.6b-v3",
    motor: Motor::Onnx,
    titel: "Parakeet v3",
    beschreibung: "25 Sprachen, erkennt die Sprache selbst",
    repo: "csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8",
    ordner: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8",
    sprachen: ALLE_SPRACHEN,
    sprachen_text: "25 Sprachen",
    empfohlen: false,
    pruefsummen: false,
    bauart: Bauart::Transducer,
    genauigkeit: 4,
    tempo: 4,
    sprache_vorgeben: false,
    dateien: &[
        d("encoder.int8.onnx", 652_282_294),
        d("decoder.int8.onnx", 11_845_274),
        d("joiner.int8.onnx", 6_355_277),
        d("tokens.txt", 93_939),
    ],
};

/// Phonon-2.5 als sherpa-onnx-Modell (int8) für Windows und Linux; auf dem
/// Mac läuft die CoreML-Fassung ([`PHONON_25`]). Die Gewichte sind Fermions,
/// eingesetzt in den sherpa-onnx-Graphen von Parakeet v3 (gleiche Bauart),
/// Verfahren in `Scripts/phonon-onnx.py`. Liegt als eigene Release im
/// DictaFlow-Repository, frei ladbar, CC-BY-4.0. Gemessen (11 Proben): DE 3,1 %
/// WER wie das CoreML-Original, Parakeet v3 int8 6,2 %.
pub const PHONON_25_ONNX: Modell = Modell {
    id: "phonon-2.5-onnx",
    motor: Motor::Onnx,
    titel: "Phonon-2.5",
    beschreibung: "25 Sprachen, erkennt die Sprache selbst · genauer als Parakeet",
    repo: "https://github.com/patimweb-labs/dictaflow/releases/download/modell-phonon-2.5-onnx-1",
    ordner: "sherpa-onnx-phonon-2.5-int8",
    sprachen: ALLE_SPRACHEN,
    sprachen_text: "25 Sprachen",
    empfohlen: false,
    pruefsummen: true,
    bauart: Bauart::Transducer,
    genauigkeit: 5,
    tempo: 3,
    sprache_vorgeben: false,
    dateien: &[
        d("encoder.int8.onnx", 652_200_642),
        d("decoder.int8.onnx", 11_845_274),
        d("joiner.int8.onnx", 6_352_027),
        d("tokens.txt", 93_939),
        d("SHA256SUMS", 328),
        beiwerk("LICENSE.txt", 0),
    ],
};

pub const PARAKEET_V2: Modell = Modell {
    id: "parakeet-0.6b-v2",
    motor: Motor::Onnx,
    titel: "Parakeet v2",
    beschreibung: "Nur Englisch, dafür auf Englisch etwas genauer",
    repo: "csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8",
    ordner: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8",
    sprachen: &["en"],
    sprachen_text: "Englisch",
    empfohlen: false,
    pruefsummen: false,
    bauart: Bauart::Transducer,
    genauigkeit: 4,
    tempo: 4,
    sprache_vorgeben: false,
    dateien: &[
        d("encoder.int8.onnx", 652_282_309),
        d("decoder.int8.onnx", 7_257_753),
        d("joiner.int8.onnx", 1_739_080),
        d("tokens.txt", 9_384),
    ],
};

const WHISPER_SPRACHEN: &[&str] = &[
    "en", "de", "fr", "es", "it", "pt", "nl", "pl", "ru", "uk", "ro", "cs", "sk", "bg", "hr", "sv",
    "da", "fi", "et", "lv", "lt", "hu", "sl", "mt", "el",
];

pub const CANARY_FLASH: Modell = Modell {
    id: "canary-180m-flash",
    motor: Motor::Onnx,
    titel: "Canary 180M Flash",
    beschreibung: "Sehr schnell und klein · Deutsch, Englisch, Spanisch, Französisch",
    repo: "csukuangfj/sherpa-onnx-nemo-canary-180m-flash-en-es-de-fr-int8",
    ordner: "sherpa-onnx-nemo-canary-180m-flash-en-es-de-fr-int8",
    sprachen: &["en", "de", "es", "fr"],
    sprachen_text: "4 Sprachen",
    empfohlen: false,
    pruefsummen: false,
    bauart: Bauart::Canary,
    genauigkeit: 3,
    tempo: 5,
    sprache_vorgeben: true,
    dateien: &[
        d("encoder.int8.onnx", 132_678_643),
        d("decoder.int8.onnx", 74_437_848),
        d("tokens.txt", 53_555),
    ],
};

pub const WHISPER_SMALL: Modell = Modell {
    id: "whisper-small",
    motor: Motor::Onnx,
    titel: "Whisper Small",
    beschreibung: "OpenAI Whisper, 99 Sprachen · solide, mittelschnell",
    repo: "csukuangfj/sherpa-onnx-whisper-small",
    ordner: "sherpa-onnx-whisper-small",
    sprachen: WHISPER_SPRACHEN,
    sprachen_text: "99 Sprachen",
    empfohlen: false,
    pruefsummen: false,
    bauart: Bauart::Whisper("small"),
    genauigkeit: 2,
    tempo: 3,
    sprache_vorgeben: true,
    dateien: &[
        d("small-encoder.int8.onnx", 112_442_483),
        d("small-decoder.int8.onnx", 262_226_114),
        d("small-tokens.txt", 816_730),
    ],
};

pub const WHISPER_TURBO: Modell = Modell {
    id: "whisper-turbo",
    motor: Motor::Onnx,
    titel: "Whisper Large v3 Turbo",
    beschreibung: "OpenAI Whisper, 99 Sprachen · genau, aber langsamer",
    repo: "csukuangfj/sherpa-onnx-whisper-turbo",
    ordner: "sherpa-onnx-whisper-turbo",
    sprachen: WHISPER_SPRACHEN,
    sprachen_text: "99 Sprachen",
    empfohlen: false,
    pruefsummen: false,
    bauart: Bauart::Whisper("turbo"),
    genauigkeit: 4,
    tempo: 2,
    sprache_vorgeben: true,
    dateien: &[
        d("turbo-encoder.int8.onnx", 674_716_297),
        d("turbo-decoder.int8.onnx", 361_080_764),
        d("turbo-tokens.txt", 816_730),
    ],
};

pub const QWEN3: Modell = Modell {
    id: "qwen3-asr-0.6b",
    motor: Motor::Onnx,
    titel: "Qwen3-ASR 0.6B",
    beschreibung: "Alibaba Qwen, 30 Sprachen · erkennt die Sprache selbst",
    repo: "csukuangfj2/sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25",
    ordner: "sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25",
    sprachen: &[
        "en", "de", "fr", "es", "it", "pt", "nl", "pl", "ru", "cs", "ro", "hu", "sv", "da", "fi",
        "el",
    ],
    sprachen_text: "30 Sprachen",
    empfohlen: false,
    pruefsummen: false,
    bauart: Bauart::Qwen3,
    genauigkeit: 4,
    tempo: 2,
    sprache_vorgeben: false,
    dateien: &[
        d("conv_frontend.onnx", 44_148_281),
        d("encoder.int8.onnx", 182_491_662),
        d("decoder.int8.onnx", 755_914_231),
        d("tokenizer/merges.txt", 1_671_853),
        d("tokenizer/tokenizer_config.json", 12_487),
        d("tokenizer/vocab.json", 2_776_833),
    ],
};

pub const COHERE: Modell = Modell {
    id: "cohere-transcribe",
    motor: Motor::Onnx,
    titel: "Cohere Transcribe",
    beschreibung: "Cohere, 14 Sprachen · sehr genau, groß und langsam",
    repo: "csukuangfj2/sherpa-onnx-cohere-transcribe-14-lang-int8-2026-04-01",
    ordner: "sherpa-onnx-cohere-transcribe-14-lang-int8-2026-04-01",
    sprachen: &["en", "de", "fr", "it", "es", "pt", "el", "nl", "pl"],
    sprachen_text: "14 Sprachen",
    empfohlen: false,
    pruefsummen: false,
    bauart: Bauart::Cohere,
    genauigkeit: 5,
    tempo: 1,
    sprache_vorgeben: true,
    dateien: &[
        d("encoder.int8.onnx", 3_090_822),
        d("encoder.int8.onnx.data", 2_731_503_072),
        d("decoder.int8.onnx", 153_250_705),
        d("tokens.txt", 207_437),
    ],
};

/// Die Modelle einer Plattform; das erste ist die Voreinstellung. Mit Phonon
/// (macOS) stehen die ONNX-Modelle zusätzlich zur Wahl.
pub fn alle(motor: Motor) -> &'static [Modell] {
    match motor {
        Motor::Phonon => &[
            PHONON_25,
            PARAKEET_V3,
            CANARY_FLASH,
            WHISPER_TURBO,
            WHISPER_SMALL,
            QWEN3,
            COHERE,
            PHONON_25_EN,
        ],
        Motor::Onnx => &[
            PARAKEET_V3,
            CANARY_FLASH,
            WHISPER_TURBO,
            WHISPER_SMALL,
            QWEN3,
            COHERE,
            PHONON_25_ONNX,
            PARAKEET_V2,
        ],
    }
}

/// Das Modell mit dieser ID, falls es zum Motor gehört.
pub fn finden(motor: Motor, id: &str) -> Option<&'static Modell> {
    alle(motor).iter().find(|m| m.id == id)
}

/// Das empfohlene Modell einer Plattform: das erste der Liste
/// (Mac: Phonon-2.5 auf der Neural Engine, Linux: Parakeet v3).
pub fn standard(motor: Motor) -> &'static Modell {
    &alle(motor)[0]
}

pub fn ist_empfohlen(motor: Motor, m: &Modell) -> bool {
    standard(motor).id == m.id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jeder_motor_hat_genau_ein_empfohlenes_modell() {
        for motor in [Motor::Phonon, Motor::Onnx] {
            assert_eq!(
                alle(motor)
                    .iter()
                    .filter(|m| ist_empfohlen(motor, m))
                    .count(),
                1
            );
        }
        // Linux kann kein Phonon.
        assert!(alle(Motor::Onnx).iter().all(|m| m.motor == Motor::Onnx));
    }

    #[test]
    fn alle_koennen_deutsch_und_englisch_ausser_den_englischen() {
        for m in alle(Motor::Phonon).iter().chain(alle(Motor::Onnx)) {
            assert!(m.kann("en"), "{}", m.id);
            if m.mehrsprachig() {
                assert!(m.kann("de"), "{}", m.id);
            }
            assert!((1..=5).contains(&m.genauigkeit) && (1..=5).contains(&m.tempo));
        }
        assert_eq!(CANARY_FLASH.sprache_fuer("de"), "de");
        assert_eq!(CANARY_FLASH.sprache_fuer("pl"), "en");
    }

    #[test]
    fn ids_sind_eindeutig_und_ordner_auch() {
        let mut alle: Vec<_> = [Motor::Phonon, Motor::Onnx]
            .iter()
            .flat_map(|m| alle(*m).iter())
            .collect();
        alle.sort_by_key(|m| m.id);
        alle.dedup_by_key(|m| m.id);
        for (i, a) in alle.iter().enumerate() {
            for b in &alle[i + 1..] {
                assert_ne!(a.id, b.id);
                assert_ne!(a.ordner, b.ordner);
            }
        }
    }

    #[test]
    fn groessen_passen_zu_den_veroeffentlichten_summen() {
        // Swift-Katalog: Phonon-2.5 lädt 345 925 541 Bytes.
        assert_eq!(PHONON_25.bytes(), 345_925_541);
        assert_eq!(PHONON_25.megabytes(), 346);
        assert_eq!(PARAKEET_V3.megabytes(), 671);
    }

    #[test]
    fn fremde_ids_gehoeren_nicht_zum_motor() {
        assert!(finden(Motor::Onnx, "phonon-2.5").is_none());
        assert!(finden(Motor::Phonon, "cohere-transcribe").is_some());
        assert_eq!(standard(Motor::Onnx).id, "parakeet-0.6b-v3");
        assert_eq!(standard(Motor::Phonon).id, "phonon-2.5");
    }

    #[test]
    fn sprachen_haben_namen_und_25_stueck() {
        assert_eq!(SPRACHEN.len(), 25);
        for id in ALLE_SPRACHEN {
            assert!(sprache(id).is_some(), "{id}");
        }
    }

    #[test]
    fn url_zeigt_auf_eine_github_release() {
        assert_eq!(
            PHONON_25_ONNX.url("tokens.txt"),
            "https://github.com/patimweb-labs/dictaflow/releases/download/modell-phonon-2.5-onnx-1/tokens.txt"
        );
    }

    #[test]
    fn phonon_onnx_nur_ohne_neural_engine() {
        assert!(!alle(Motor::Phonon)
            .iter()
            .any(|m| m.id == PHONON_25_ONNX.id));
        assert!(alle(Motor::Onnx).iter().any(|m| m.id == PHONON_25_ONNX.id));
    }

    #[test]
    fn url_zeigt_auf_hugging_face() {
        assert_eq!(
            PHONON_25.url("decoder.bin"),
            "https://huggingface.co/FermionResearch/Phonon-2.5-CoreML/resolve/main/decoder.bin"
        );
    }
}

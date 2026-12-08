//! Das Sprachmodell, das DictaFlow lädt.
//!
//! Auf dem Mac rechnet Phonon-2.5 (CoreML, Neural Engine), auf Windows und
//! Linux dasselbe Grundmodell — NVIDIA Parakeet TDT 0.6B mit Fermions
//! Phonon-2.5-Gewichten — als ONNX über sherpa-onnx auf der CPU. Welcher
//! Katalog gilt, entscheidet der Motor, nicht ein `cfg` hier. Beide Fassungen
//! kommen aus dem eigenen Spiegel `patimweb/phonon-2.5` auf Hugging Face.

/// Die Laufzeit, die das Modell ausführt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motor {
    /// PhononCoreML auf der Neural Engine (macOS).
    Phonon,
    /// sherpa-onnx auf der CPU (Windows, Linux).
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
    /// Eine volle Basis-URL (`https://…`), unter der die Modelldateien liegen.
    pub repo: &'static str,
    /// Ordner unter dem Modellverzeichnis.
    pub ordner: &'static str,
    /// Beschriftung der Sprachen (z. B. „25 Sprachen“); das Modell erkennt
    /// die Sprache selbst.
    pub sprachen_text: &'static str,
    pub dateien: &'static [Datei],
    /// Ob `SHA256SUMS` veröffentlicht ist und geprüft wird.
    pub pruefsummen: bool,
}

impl Modell {
    pub fn bytes(&self) -> u64 {
        self.dateien.iter().map(|d| d.bytes).sum()
    }

    pub fn megabytes(&self) -> u64 {
        (self.bytes() as f64 / 1_000_000.0).round() as u64
    }

    pub fn url(&self, datei: &str) -> String {
        format!("{}/{}", self.repo.trim_end_matches('/'), datei)
    }
}

/// Die 25 Sprachen von Phonon-2.5, mit der Wortfehlerrate auf FLEURS in
/// Prozent. Das Modell wählt die Sprache selbst; die Liste ist eine
/// Beschriftung, kein Schalter.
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

pub fn sprache(id: &str) -> Option<&'static Sprache> {
    SPRACHEN.iter().find(|s| s.id == id)
}

pub const PHONON_25: Modell = Modell {
    id: "phonon-2.5",
    motor: Motor::Phonon,
    titel: "Phonon-2.5",
    beschreibung: "25 Sprachen, erkennt die Sprache selbst",
    repo: "https://huggingface.co/patimweb/phonon-2.5/resolve/main/coreml",
    ordner: "Phonon-2.5-CoreML",
    sprachen_text: "25 Sprachen",
    pruefsummen: true,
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

/// Phonon-2.5 als sherpa-onnx-Modell (int8) für Windows und Linux; auf dem
/// Mac läuft die CoreML-Fassung ([`PHONON_25`]). Die Gewichte sind Fermions,
/// eingesetzt in die sherpa-onnx-Graphen des Parakeet-TDT-Transducers,
/// Verfahren in `Scripts/phonon-onnx.py`. Liegt im Spiegel
/// `patimweb/phonon-2.5` (Ordner `onnx/`), frei ladbar, CC-BY-4.0.
pub const PHONON_25_ONNX: Modell = Modell {
    id: "phonon-2.5-onnx",
    motor: Motor::Onnx,
    titel: "Phonon-2.5",
    beschreibung: "25 Sprachen, erkennt die Sprache selbst",
    repo: "https://huggingface.co/patimweb/phonon-2.5/resolve/main/onnx",
    ordner: "sherpa-onnx-phonon-2.5-int8",
    sprachen_text: "25 Sprachen",
    pruefsummen: true,
    dateien: &[
        d("encoder.int8.onnx", 652_200_642),
        d("decoder.int8.onnx", 11_845_274),
        d("joiner.int8.onnx", 6_352_027),
        d("tokens.txt", 93_939),
        d("SHA256SUMS", 328),
        beiwerk("LICENSE.txt", 0),
    ],
};

/// Datei des Stimmenmodells (Sprechertrennung im Gespräch).
pub const STIMMEN_DATEI: &str = "3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx";
/// Veröffentlichte SHA-256-Summe von [`STIMMEN_DATEI`] (GitHub-Release).
pub const STIMMEN_SHA256: &str = "53cab20ba8f2eb2f6e2d89ecc18e88ef3222169b61b4419cbc13666744a4574b";

/// Stimm-Signaturen für die Sprechertrennung im Gespräch: 3D-Speaker CAM++
/// (Apache-2.0), frei ladbar aus den sherpa-onnx-Releases, 28 MB. Auf allen
/// Plattformen gleich (sherpa-onnx, CPU); wird beim ersten Gespräch geladen.
pub const STIMMEN: Modell = Modell {
    id: "stimmen-campplus",
    motor: Motor::Onnx,
    titel: "Stimmen",
    beschreibung: "Erkennt, wer im Gespräch spricht",
    repo: "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models",
    ordner: "stimmen-campplus",
    sprachen_text: "",
    pruefsummen: true,
    dateien: &[d(STIMMEN_DATEI, 28_281_165)],
};

/// Die Modelle einer Plattform: je Motor genau eines.
pub fn alle(motor: Motor) -> &'static [Modell] {
    match motor {
        Motor::Phonon => &[PHONON_25],
        Motor::Onnx => &[PHONON_25_ONNX],
    }
}

/// Das Modell mit dieser ID, falls es zum Motor gehört.
pub fn finden(motor: Motor, id: &str) -> Option<&'static Modell> {
    alle(motor).iter().find(|m| m.id == id)
}

/// Das (einzige) Modell einer Plattform.
pub fn standard(motor: Motor) -> &'static Modell {
    &alle(motor)[0]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jeder_motor_hat_genau_ein_modell() {
        assert_eq!(alle(Motor::Phonon).len(), 1);
        assert_eq!(alle(Motor::Onnx).len(), 1);
        assert_eq!(alle(Motor::Phonon)[0].id, "phonon-2.5");
        assert_eq!(alle(Motor::Onnx)[0].id, "phonon-2.5-onnx");
        assert!(alle(Motor::Onnx).iter().all(|m| m.motor == Motor::Onnx));
        assert!(alle(Motor::Phonon).iter().all(|m| m.motor == Motor::Phonon));
    }

    #[test]
    fn ids_und_ordner_sind_eindeutig() {
        let katalog: Vec<_> = [Motor::Phonon, Motor::Onnx]
            .iter()
            .flat_map(|m| alle(*m))
            .collect();
        for (i, a) in katalog.iter().enumerate() {
            for b in &katalog[i + 1..] {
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
        assert_eq!(PHONON_25_ONNX.megabytes(), 670);
    }

    #[test]
    fn fremde_ids_gehoeren_nicht_zum_motor() {
        assert!(finden(Motor::Onnx, "phonon-2.5").is_none());
        assert!(finden(Motor::Phonon, "phonon-2.5-onnx").is_none());
        assert_eq!(standard(Motor::Onnx).id, "phonon-2.5-onnx");
        assert_eq!(standard(Motor::Phonon).id, "phonon-2.5");
    }

    #[test]
    fn motor_und_modell_passen_zusammen() {
        assert_eq!(PHONON_25.motor, Motor::Phonon);
        assert_eq!(PHONON_25_ONNX.motor, Motor::Onnx);
        assert!(!alle(Motor::Phonon)
            .iter()
            .any(|m| m.id == PHONON_25_ONNX.id));
        assert!(alle(Motor::Onnx).iter().any(|m| m.id == PHONON_25_ONNX.id));
    }

    #[test]
    fn sprachen_haben_namen_und_25_stueck() {
        assert_eq!(SPRACHEN.len(), 25);
        for s in SPRACHEN {
            assert!(!s.name.is_empty(), "{}", s.id);
            assert!(s.wer > 0.0, "{}", s.id);
        }
    }

    #[test]
    fn url_zeigt_auf_unser_hugging_face_repo() {
        assert_eq!(
            PHONON_25.url("decoder.bin"),
            "https://huggingface.co/patimweb/phonon-2.5/resolve/main/coreml/decoder.bin"
        );
        assert_eq!(
            PHONON_25_ONNX.url("tokens.txt"),
            "https://huggingface.co/patimweb/phonon-2.5/resolve/main/onnx/tokens.txt"
        );
    }
}

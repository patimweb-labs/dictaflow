//! The speech models the Linux build can use.
//!
//! The macOS build runs Phonon Core ML on the Neural Engine; there is no Core ML
//! on Linux. The same underlying model — NVIDIA parakeet-tdt-0.6b-v3, the base
//! Phonon-2.5 is derived from — is published as ONNX for sherpa-onnx, which we
//! run in-process on the CPU. Same 25 languages, same audio, different runtime.

use std::path::{Path, PathBuf};

/// The spoken languages a model understands. Like on macOS this is a label, not
/// a switch: the multilingual model decides the language itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpokenLanguage {
    pub id: &'static str,
    pub name: &'static str,
}

pub const LANGUAGES: &[SpokenLanguage] = &[
    SpokenLanguage {
        id: "de",
        name: "Deutsch",
    },
    SpokenLanguage {
        id: "en",
        name: "Englisch",
    },
    SpokenLanguage {
        id: "fr",
        name: "Französisch",
    },
    SpokenLanguage {
        id: "es",
        name: "Spanisch",
    },
    SpokenLanguage {
        id: "it",
        name: "Italienisch",
    },
    SpokenLanguage {
        id: "pt",
        name: "Portugiesisch",
    },
    SpokenLanguage {
        id: "nl",
        name: "Niederländisch",
    },
    SpokenLanguage {
        id: "pl",
        name: "Polnisch",
    },
    SpokenLanguage {
        id: "ru",
        name: "Russisch",
    },
    SpokenLanguage {
        id: "uk",
        name: "Ukrainisch",
    },
    SpokenLanguage {
        id: "ro",
        name: "Rumänisch",
    },
    SpokenLanguage {
        id: "cs",
        name: "Tschechisch",
    },
    SpokenLanguage {
        id: "sk",
        name: "Slowakisch",
    },
    SpokenLanguage {
        id: "bg",
        name: "Bulgarisch",
    },
    SpokenLanguage {
        id: "hr",
        name: "Kroatisch",
    },
    SpokenLanguage {
        id: "sv",
        name: "Schwedisch",
    },
    SpokenLanguage {
        id: "da",
        name: "Dänisch",
    },
    SpokenLanguage {
        id: "fi",
        name: "Finnisch",
    },
    SpokenLanguage {
        id: "et",
        name: "Estnisch",
    },
    SpokenLanguage {
        id: "lv",
        name: "Lettisch",
    },
    SpokenLanguage {
        id: "lt",
        name: "Litauisch",
    },
    SpokenLanguage {
        id: "hu",
        name: "Ungarisch",
    },
    SpokenLanguage {
        id: "sl",
        name: "Slowenisch",
    },
    SpokenLanguage {
        id: "zh",
        name: "Chinesisch",
    },
    SpokenLanguage {
        id: "ja",
        name: "Japanisch",
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub detail: &'static str,
    pub repo: &'static str,
    pub folder: &'static str,
    pub languages: &'static str,
    /// Whether this is the default model for a fresh install.
    pub recommended: bool,
    /// Files that have to be on disk, relative to the model folder.
    pub files: &'static [&'static str],
    /// Published sizes, in bytes, for progress and for spotting a truncated download.
    pub sizes: &'static [(&'static str, u64)],
}

impl ModelSpec {
    pub fn download_bytes(&self) -> u64 {
        self.sizes.iter().map(|(_, size)| size).sum()
    }

    pub fn megabytes(&self) -> u64 {
        (self.download_bytes() as f64 / 1_000_000.0).round() as u64
    }

    pub fn url(&self, file: &str) -> String {
        format!("https://huggingface.co/{}/resolve/main/{}", self.repo, file)
    }

    pub fn dir(&self, models_root: &Path) -> PathBuf {
        models_root.join(self.folder)
    }

    /// A model is usable when every file is there *and* has the published size.
    pub fn is_installed(&self, models_root: &Path) -> bool {
        let dir = self.dir(models_root);
        self.files.iter().all(|file| {
            let path = dir.join(file);
            let expected = self
                .sizes
                .iter()
                .find(|(name, _)| *name == *file)
                .map(|(_, size)| *size);
            match (path.metadata(), expected) {
                (Ok(meta), Some(size)) => meta.len() == size,
                (Ok(_), None) => true,
                _ => false,
            }
        })
    }

    /// The size of `file` as published in the catalogue, if known.
    pub fn size_of(&self, file: &str) -> Option<u64> {
        self.sizes
            .iter()
            .find(|(name, _)| *name == file)
            .map(|(_, size)| *size)
    }
}

pub const MULTILINGUAL: ModelSpec = ModelSpec {
    id: "parakeet-0.6b-v3",
    title: "Parakeet TDT 0.6B v3",
    detail: "25 Sprachen, erkennt die Sprache selbst",
    repo: "csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8",
    folder: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8",
    languages: "25 Sprachen, automatisch",
    recommended: true,
    files: &[
        "encoder.int8.onnx",
        "decoder.int8.onnx",
        "joiner.int8.onnx",
        "tokens.txt",
    ],
    sizes: &[
        ("encoder.int8.onnx", 652_282_294),
        ("decoder.int8.onnx", 11_845_274),
        ("joiner.int8.onnx", 6_355_277),
        ("tokens.txt", 93_939),
    ],
};

pub const ENGLISH: ModelSpec = ModelSpec {
    id: "parakeet-0.6b-v2",
    title: "Parakeet TDT 0.6B v2",
    detail: "Nur Englisch, dafür auf Englisch etwas genauer als v3",
    repo: "csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8",
    folder: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8",
    languages: "Englisch",
    recommended: false,
    files: &[
        "encoder.int8.onnx",
        "decoder.int8.onnx",
        "joiner.int8.onnx",
        "tokens.txt",
    ],
    sizes: &[
        ("encoder.int8.onnx", 652_282_309),
        ("decoder.int8.onnx", 7_257_753),
        ("joiner.int8.onnx", 1_739_080),
        ("tokens.txt", 9_384),
    ],
};

pub fn all() -> &'static [ModelSpec] {
    &[MULTILINGUAL, ENGLISH]
}

pub fn named(id: &str) -> Option<&'static ModelSpec> {
    all().iter().find(|spec| spec.id == id)
}

/// The catalogue default: the first entry marked `recommended`.
pub fn default_spec() -> &'static ModelSpec {
    all()
        .iter()
        .find(|spec| spec.recommended)
        .unwrap_or(&MULTILINGUAL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multilingual_is_the_recommended_default() {
        assert_eq!(default_spec().id, MULTILINGUAL.id);
    }

    #[test]
    fn sizes_and_files_line_up() {
        for spec in all() {
            for file in spec.files {
                assert!(
                    spec.size_of(file).is_some(),
                    "{} has no published size for {file}",
                    spec.id
                );
            }
            assert!(!spec.files.is_empty());
            assert!(spec.download_bytes() > 0);
        }
    }

    #[test]
    fn named_resolves_known_ids() {
        assert_eq!(
            named("parakeet-0.6b-v3").map(|s| s.id),
            Some(MULTILINGUAL.id)
        );
        assert_eq!(named("parakeet-0.6b-v2").map(|s| s.id), Some(ENGLISH.id));
        assert_eq!(named("does-not-exist"), None);
    }

    #[test]
    fn megabytes_is_rounded() {
        // 670_576_784 bytes -> 671 MB
        let bytes: u64 = MULTILINGUAL.sizes.iter().map(|(_, s)| s).sum();
        assert_eq!(MULTILINGUAL.megabytes(), 671);
        assert!(bytes > 670_000_000 && bytes < 671_000_000);
    }
}

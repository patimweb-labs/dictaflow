//! Spracherkennung: 16-kHz-Mono-Audio rein, Text raus.
//!
//! Ein `Erkenner` hält ein geladenes Modell und ist zwischen Threads teilbar;
//! Aufrufe werden intern nacheinander abgearbeitet. Welche Laufzeit rechnet,
//! steht in [`MOTOR`] — die Oberfläche fragt das ab, statt selbst `cfg` zu
//! benutzen.

use std::path::Path;
use std::sync::Arc;

use dictaflow_domain::katalog::{Modell, Motor};

mod onnx;
#[cfg(target_os = "macos")]
mod phonon;

/// Die geladene Laufzeit eines Modells.
enum Innen {
    #[cfg(target_os = "macos")]
    Phonon(phonon::Innen),
    Onnx(onnx::Innen),
}

impl Innen {
    fn erkennen(&self, samples: &[f32]) -> Result<String, String> {
        match self {
            #[cfg(target_os = "macos")]
            Innen::Phonon(p) => p.erkennen(samples),
            Innen::Onnx(o) => o.erkennen(samples),
        }
    }
}

/// Die Hauptlaufzeit dieses Builds (macOS: Phonon, dazu ONNX).
#[cfg(target_os = "macos")]
pub const MOTOR: Motor = Motor::Phonon;
#[cfg(not(target_os = "macos"))]
pub const MOTOR: Motor = Motor::Onnx;

/// Abtastrate, die jedes Modell erwartet.
pub const RATE: u32 = 16_000;

#[derive(Debug, thiserror::Error)]
pub enum Fehler {
    #[error("Das Modell „{0}“ gehört nicht zu dieser Laufzeit.")]
    FalscherMotor(&'static str),
    #[error("Das Modell „{titel}“ startet nicht: {grund}")]
    Laden { titel: &'static str, grund: String },
    #[error("Erkennen fehlgeschlagen: {0}")]
    Erkennen(String),
}

#[derive(Clone)]
pub struct Erkenner {
    innen: Arc<Innen>,
    modell: &'static Modell,
    sprache: &'static str,
}

impl std::fmt::Debug for Erkenner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Erkenner")
            .field("modell", &self.modell.id)
            .finish()
    }
}

impl Erkenner {
    /// Lädt `modell` aus `ordner` (dem Modellordner selbst). Kann beim ersten
    /// Mal lange dauern (Phonon übersetzt für die Neural Engine) — nie auf dem
    /// Oberflächen-Thread aufrufen. `sprache` gilt für Modelle, die sie
    /// vorgegeben brauchen (Canary, Whisper, Cohere); `fortschritt` bekommt
    /// Stufe und 0…1.
    pub fn laden(
        modell: &'static Modell,
        ordner: &Path,
        sprache: &str,
        fortschritt: &mut dyn FnMut(&str, Option<f32>),
    ) -> Result<Self, Fehler> {
        let sprache = modell.sprache_fuer(sprache);
        let laden_fehler = |grund| Fehler::Laden {
            titel: modell.titel,
            grund,
        };
        let innen = match modell.motor {
            #[cfg(target_os = "macos")]
            Motor::Phonon => {
                Innen::Phonon(phonon::Innen::laden(ordner, fortschritt).map_err(laden_fehler)?)
            }
            #[cfg(not(target_os = "macos"))]
            Motor::Phonon => return Err(Fehler::FalscherMotor(modell.titel)),
            Motor::Onnx => Innen::Onnx(
                onnx::Innen::laden(modell, ordner, sprache, fortschritt).map_err(laden_fehler)?,
            ),
        };
        Ok(Self {
            innen: Arc::new(innen),
            modell,
            sprache,
        })
    }

    /// Die Sprache, mit der das Modell geladen wurde (bei Modellen, die sie
    /// vorgegeben brauchen; sonst die gewählte oder „en“).
    pub fn sprache(&self) -> &'static str {
        self.sprache
    }

    pub fn modell(&self) -> &'static Modell {
        self.modell
    }

    /// Erkennt Text in 16-kHz-Mono-Audio. Leeres Audio ergibt leeren Text.
    pub fn erkennen(&self, samples: &[f32]) -> Result<String, Fehler> {
        if samples.is_empty() {
            return Ok(String::new());
        }
        self.innen
            .erkennen(samples)
            .map(|t| glaetten(&t))
            .map_err(Fehler::Erkennen)
    }
}

/// Leerraum zusammenfassen, Ränder abschneiden und kein Leerzeichen vor
/// Satzzeichen (Canary liefert „sein .“).
fn glaetten(text: &str) -> String {
    let mut aus = String::with_capacity(text.len());
    for wort in text.split_whitespace() {
        let nur_zeichen = wort
            .chars()
            .all(|c| matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | '…'));
        if !aus.is_empty() && !nur_zeichen {
            aus.push(' ');
        }
        aus.push_str(wort);
    }
    aus
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glaetten_fasst_leerraum_zusammen() {
        assert_eq!(glaetten("  Hallo \n Welt  "), "Hallo Welt");
        assert_eq!(
            glaetten("zu sein . Und dann , gut ?"),
            "zu sein. Und dann, gut?"
        );
    }

    #[test]
    fn fehlende_dateien_ergeben_einen_ladefehler() {
        let k = &dictaflow_domain::katalog::CANARY_FLASH;
        let fehler = Erkenner::laden(k, Path::new("/nirgends"), "de", &mut |_, _| {}).unwrap_err();
        assert!(matches!(fehler, Fehler::Laden { .. }));
    }
}

//! Gespräche (Teams-Calls u. ä.) mitschreiben: das Datenmodell und die reine
//! Zusammenführ-Logik. Keine Ein- und Ausgabe — hier wird nur gerechnet.
//!
//! Ein Gespräch ist eine Folge von [`Abschnitt`]en, geordnet nach Zeit. Zwei
//! Spuren liefern sie: das Mikrofon („Ich“) und der Systemton („Andere“).
//! [`zusammenfuehren`] ordnet beide Spuren nach Startzeit und verwirft
//! Echo-Duplikate: Kommt das, was über die Boxen läuft, auch ins Mikrofon,
//! entsteht derselbe Text zweimal — der „Ich“-Abschnitt ist dann nur das Echo
//! des „Andere“-Abschnitts und fällt weg.
//!
//! Das Dateiformat ist versioniert (`format: 1`) und rückwärts-tolerant: ein
//! Leser nimmt unbekannte oder fehlende Felder an, statt zu scheitern. Die
//! Beschreibung steht in `docs/gespraech-format.md` — sie wird von einem
//! externen MCP-Werkzeug gelesen, also bitte nicht ohne Anpassung dort ändern.

use serde::{Deserialize, Serialize};

/// Version des Dateiformats. Bleibt 1, bis sich die Felder inkompatibel ändern.
pub const FORMAT: u32 = 1;

/// Sprecher-Kennung „Ich“ (das eigene Mikrofon).
pub const ICH: &str = "ich";
/// Sprecher-Kennung „Andere“ (der Systemton) — Etappe 2 benennt sie.
pub const ANDERE: &str = "andere";

/// Eine Person im Gespräch. In Etappe 1 gibt es genau zwei: „Ich“ und
/// „Andere“; die Sprechererkennung (Person 1, 2, …) folgt in Etappe 2.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sprecher {
    /// Eindeutige Kennung; in Etappe 1 `"ich"` und `"andere"`.
    pub id: String,
    /// Anzeigename; `None` heißt: noch nicht benannt (Etappe 2).
    #[serde(default)]
    pub name: Option<String>,
    /// Ist das der Nutzer selbst (das Mikrofon)?
    pub ist_ich: bool,
    /// Index in die Personenfarben 0…6 (0 = Akzentfarbe „Ich“).
    pub farbe_index: u8,
}

/// Ein fertig erkannter Abschnitt einer Spur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Abschnitt {
    /// Beginn in Millisekunden seit `Gespraech::beginn`.
    pub start_ms: u64,
    /// Ende in Millisekunden seit `Gespraech::beginn`.
    pub ende_ms: u64,
    /// Verweis auf `Sprecher::id`.
    pub sprecher_id: String,
    pub text: String,
}

/// Ein mitgeschriebenes Gespräch, wie es auf der Platte liegt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gespraech {
    /// Formatversion (aktuell [`FORMAT`]).
    pub format: u32,
    /// Eindeutige Kennung (UUID).
    pub id: String,
    pub titel: String,
    /// Beginn in Sekunden seit 1970-01-01 (Unix-Zeit).
    pub beginn: u64,
    /// Gesamtdauer in Millisekunden.
    pub dauer: u64,
    /// Beschreibt, was mitgeschrieben wurde (z. B. „Alles“).
    pub quelle: String,
    pub abschnitte: Vec<Abschnitt>,
    pub sprecher: Vec<Sprecher>,
}

impl Default for Gespraech {
    fn default() -> Self {
        Self {
            format: FORMAT,
            id: String::new(),
            titel: String::new(),
            beginn: 0,
            dauer: 0,
            quelle: String::new(),
            abschnitte: Vec::new(),
            sprecher: standard_sprecher(),
        }
    }
}

/// Die beiden Sprecher der Etappe 1.
pub fn standard_sprecher() -> Vec<Sprecher> {
    vec![
        Sprecher {
            id: ICH.into(),
            name: Some("Ich".into()),
            ist_ich: true,
            farbe_index: 0,
        },
        Sprecher {
            id: ANDERE.into(),
            name: None,
            ist_ich: false,
            farbe_index: 1,
        },
    ]
}

impl Gespraech {
    /// Liest JSON; fehlende oder unbekannte Felder nehmen die Voreinstellung an.
    pub fn aus_json(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|e| e.to_string())
    }

    pub fn als_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".into())
    }

    /// Der Anzeigename eines Sprechers: „Ich“, der gesetzte Name oder
    /// „Andere“ als Rückfall der Etappe 1.
    pub fn sprecher_name(&self, id: &str) -> String {
        self.sprecher
            .iter()
            .find(|s| s.id == id)
            .and_then(|s| s.name.clone())
            .unwrap_or_else(|| {
                if id == ANDERE {
                    "Andere".into()
                } else {
                    id.to_string()
                }
            })
    }
}

/// Schwelle der normalisierten Wortähnlichkeit, ab der zwei Abschnitte als
/// „fast gleich“ gelten (Echo).
pub const ECHO_SCHWELLE: f32 = 0.8;

/// Normalisierte Wortähnlichkeit zweier Texte, 0…1. Gezählt werden Wörter
/// (kleingeschrieben, Satzzeichen abgetrennt); das Maß ist der Sørensen-Dice-
/// Koeffizient über Wort-Häufigkeiten: `2 · |A ∩ B| / (|A| + |B|)`.
pub fn wortaenlichkeit(a: &str, b: &str) -> f32 {
    use std::collections::HashMap;
    let woerter = |t: &str| -> HashMap<String, u32> {
        let mut h = HashMap::new();
        for w in t
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
        {
            *h.entry(w.to_string()).or_insert(0) += 1;
        }
        h
    };
    let (x, y) = (woerter(a), woerter(b));
    let (na, nb): (u32, u32) = (x.values().sum(), y.values().sum());
    if na == 0 && nb == 0 {
        return 1.0;
    }
    if na == 0 || nb == 0 {
        return 0.0;
    }
    let gemeinsam: u32 = x.iter().map(|(w, c)| c.min(y.get(w).unwrap_or(&0))).sum();
    2.0 * gemeinsam as f32 / (na + nb) as f32
}

/// Liegen zwei Abschnitte zeitlich übereinander (mindestens eine Millisekunde)?
fn ueberlappen(a: &Abschnitt, b: &Abschnitt) -> bool {
    a.start_ms < b.ende_ms && b.start_ms < a.ende_ms
}

/// Führt die Abschnitte zweier Spuren zusammen: nach Startzeit geordnet, und
/// Echo-Duplikate verworfen. Ein „Ich“-Abschnitt, der zeitlich über einem
/// „Andere“-Abschnitt liegt und dessen Text fast gleich ist (Wortähnlichkeit
/// ≥ [`ECHO_SCHWELLE`]), gilt als Echo und fällt weg — der „Andere“-Abschnitt
/// ist die Quelle, das Mikrofon hat ihn nur mitgehört.
pub fn zusammenfuehren(mikro: Vec<Abschnitt>, system: Vec<Abschnitt>) -> Vec<Abschnitt> {
    let mut alle = mikro;
    let andere = system.clone();
    alle.extend(system);
    alle.sort_by_key(|a| a.start_ms);
    alle.into_iter()
        .filter(|a| {
            if a.sprecher_id != ICH {
                return true;
            }
            !andere
                .iter()
                .any(|b| ueberlappen(a, b) && wortaenlichkeit(&a.text, &b.text) >= ECHO_SCHWELLE)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(sprecher: &str, start: u64, ende: u64, text: &str) -> Abschnitt {
        Abschnitt {
            start_ms: start,
            ende_ms: ende,
            sprecher_id: sprecher.into(),
            text: text.into(),
        }
    }

    #[test]
    fn rundlauf_durch_json() {
        let g = Gespraech {
            id: "ABC".into(),
            titel: "Jour fixe".into(),
            beginn: 1_700_000_000,
            dauer: 42_000,
            quelle: "Alles".into(),
            abschnitte: vec![a(ICH, 0, 1_000, "Hallo")],
            ..Default::default()
        };
        let zurueck = Gespraech::aus_json(&g.als_json()).unwrap();
        assert_eq!(zurueck, g);
        assert_eq!(zurueck.format, 1);
    }

    #[test]
    fn fehlende_felder_nehmen_die_voreinstellung() {
        let g = Gespraech::aus_json(r#"{ "id": "X", "titel": "T" }"#).unwrap();
        assert_eq!(g.format, FORMAT);
        assert_eq!(g.dauer, 0);
        assert_eq!(g.sprecher, standard_sprecher());
        assert!(g.abschnitte.is_empty());
    }

    #[test]
    fn kaputtes_json_ist_ein_fehler() {
        assert!(Gespraech::aus_json("{ nein").is_err());
    }

    #[test]
    fn wortaenlichkeit_misst_normalisiert() {
        assert!((wortaenlichkeit("das ist ein Test", "Das ist ein Test!") - 1.0).abs() < 1e-6);
        assert_eq!(wortaenlichkeit("", ""), 1.0);
        assert_eq!(wortaenlichkeit("hallo", ""), 0.0);
        // 2·1/3 ≈ 0,667
        let teil = wortaenlichkeit("hallo welt", "hallo");
        assert!((teil - 2.0 / 3.0).abs() < 1e-3, "{teil}");
        // Verschiedene Wörter: 0
        assert_eq!(wortaenlichkeit("eins zwei", "drei vier"), 0.0);
    }

    #[test]
    fn zusammenfuehren_ordnet_nach_startzeit() {
        let mikro = vec![a(ICH, 0, 500, "eins"), a(ICH, 2_000, 3_000, "drei")];
        let system = vec![a(ANDERE, 800, 1_800, "zwei")];
        let aus = zusammenfuehren(mikro, system);
        let folge: Vec<&str> = aus.iter().map(|a| a.text.as_str()).collect();
        assert_eq!(folge, vec!["eins", "zwei", "drei"]);
    }

    #[test]
    fn echo_duplikat_des_ich_wird_verworfen() {
        // Derselbe Text als „Andere“ (Quelle) und als „Ich“ (Echo), zeitlich
        // überlappend: das Echo fällt weg, die Quelle bleibt.
        let system = vec![a(
            ANDERE,
            1_000,
            4_000,
            "Gut dann fangen wir mit dem Release an",
        )];
        let mikro = vec![a(
            ICH,
            1_200,
            4_200,
            "gut dann fangen wir mit dem release an",
        )];
        let aus = zusammenfuehren(mikro, system);
        assert_eq!(aus.len(), 1);
        assert_eq!(aus[0].sprecher_id, ANDERE);
    }

    #[test]
    fn ich_bleibt_wenn_der_text_anders_ist() {
        let system = vec![a(ANDERE, 1_000, 4_000, "Gut dann fangen wir an")];
        let mikro = vec![a(ICH, 1_200, 4_200, "Ich hätte da noch eine Frage")];
        let aus = zusammenfuehren(mikro, system);
        assert_eq!(aus.len(), 2);
        assert!(aus.iter().any(|a| a.sprecher_id == ICH));
    }

    #[test]
    fn ich_bleibt_ohne_zeitliche_ueberlappung() {
        // Fast gleicher Text, aber kein Überlappen: beides bleibt.
        let system = vec![a(ANDERE, 0, 1_000, "Hallo zusammen")];
        let mikro = vec![a(ICH, 1_500, 2_500, "Hallo zusammen")];
        let aus = zusammenfuehren(mikro, system);
        assert_eq!(aus.len(), 2);
    }

    #[test]
    fn standard_sprecher_hat_ich_und_andere() {
        let s = standard_sprecher();
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].id, ICH);
        assert!(s[0].ist_ich);
        assert_eq!(s[1].id, ANDERE);
        assert!(!s[1].ist_ich);
    }
}

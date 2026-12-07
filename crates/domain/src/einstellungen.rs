//! Was der Nutzer einstellt. Unbekannte oder fehlende Felder nehmen die
//! Voreinstellung an, eine kaputte Datei ergibt nur Voreinstellungen.

use serde::{Deserialize, Serialize};

use crate::katalog::{self, Motor};

/// Welche Taste Push-to-Talk auslöst: eine der vier empfohlenen
/// Modifikatortasten (tippen nichts), eine beliebige Taste oder eine
/// Maustaste ab der mittleren (links/rechts braucht man zum Klicken).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Taste {
    #[default]
    WahlRechts,
    WahlLinks,
    BefehlRechts,
    Fn,
    /// Virtueller Tastencode (macOS).
    Tastatur(u16),
    /// Maustaste, 2 = mittlere, 3/4 = Seitentasten.
    Maus(u16),
}

/// Modifikatortasten nach virtuellem Code (macOS) mit ihrem Namen.
pub const MODIFIKATOREN: &[(u16, &str)] = &[
    (54, "Rechte Befehlstaste ⌘"),
    (55, "Linke Befehlstaste ⌘"),
    (56, "Linke Umschalttaste ⇧"),
    (57, "Feststelltaste ⇪"),
    (58, "Linke Wahltaste ⌥"),
    (59, "Linke ctrl-Taste ⌃"),
    (60, "Rechte Umschalttaste ⇧"),
    (61, "Rechte Wahltaste ⌥"),
    (62, "Rechte ctrl-Taste ⌃"),
    (63, "Fn / Globus"),
];

/// Namen weiterer Tasten nach virtuellem Code (macOS, ANSI/ISO).
const NAMEN: &[(u16, &str)] = &[
    (122, "F1"),
    (120, "F2"),
    (99, "F3"),
    (118, "F4"),
    (96, "F5"),
    (97, "F6"),
    (98, "F7"),
    (100, "F8"),
    (101, "F9"),
    (109, "F10"),
    (103, "F11"),
    (111, "F12"),
    (105, "F13"),
    (107, "F14"),
    (113, "F15"),
    (106, "F16"),
    (64, "F17"),
    (79, "F18"),
    (80, "F19"),
    (90, "F20"),
    (49, "Leertaste"),
    (36, "Return ↩"),
    (48, "Tab ⇥"),
    (51, "Rückschritt ⌫"),
    (117, "Entf ⌦"),
    (115, "Pos1"),
    (119, "Ende"),
    (116, "Bild ↑"),
    (121, "Bild ↓"),
    (114, "Hilfe"),
    (123, "Pfeil ←"),
    (124, "Pfeil →"),
    (125, "Pfeil ↓"),
    (126, "Pfeil ↑"),
    (10, "Zirkumflex ^"),
    (50, "Akzent `"),
];

/// Namen weiterer Tasten nach virtuellem Tastencode (Windows).
const WINDOWS_NAMEN: &[(u16, &str)] = &[
    (0x70, "F1"),
    (0x71, "F2"),
    (0x72, "F3"),
    (0x73, "F4"),
    (0x74, "F5"),
    (0x75, "F6"),
    (0x76, "F7"),
    (0x77, "F8"),
    (0x78, "F9"),
    (0x79, "F10"),
    (0x7A, "F11"),
    (0x7B, "F12"),
    (0x20, "Leertaste"),
    (0x0D, "Enter ↩"),
    (0x09, "Tab ⇥"),
    (0x08, "Rückschritt ⌫"),
    (0x2E, "Entf ⌦"),
    (0x24, "Pos1"),
    (0x23, "Ende"),
    (0x21, "Bild ↑"),
    (0x22, "Bild ↓"),
    (0x2D, "Einfg"),
    (0x25, "Pfeil ←"),
    (0x27, "Pfeil →"),
    (0x28, "Pfeil ↓"),
    (0x26, "Pfeil ↑"),
    (0x1B, "Esc"),
    (0x14, "Feststelltaste ⇪"),
    (0x90, "Num ⇧"),
    (0x13, "Pause"),
    (0xA0, "Linke Umschalttaste ⇧"),
    (0xA1, "Rechte Umschalttaste ⇧"),
    (0xA2, "Linke Strg-Taste"),
    (0xA3, "Rechte Strg-Taste"),
    (0xA4, "Linke Alt-Taste"),
    (0xA5, "Rechte Alt-Taste"),
    (0x5B, "Linke Windows-Taste"),
    (0x5C, "Rechte Windows-Taste"),
];

impl Taste {
    pub const ALLE: [Taste; 4] = [
        Taste::WahlRechts,
        Taste::WahlLinks,
        Taste::BefehlRechts,
        Taste::Fn,
    ];

    /// Virtueller Code der Taste, falls es eine Tastaturtaste ist.
    pub fn code(self) -> Option<u16> {
        match self {
            Taste::WahlLinks => Some(58),
            Taste::WahlRechts => Some(61),
            Taste::Fn => Some(63),
            Taste::BefehlRechts => Some(54),
            Taste::Tastatur(c) => Some(c),
            Taste::Maus(_) => None,
        }
    }

    /// Aus einem Tastencode; die empfohlenen Tasten bekommen ihren eigenen Wert.
    pub fn aus_code(c: u16) -> Taste {
        Taste::ALLE
            .into_iter()
            .find(|t| t.code() == Some(c))
            .unwrap_or(Taste::Tastatur(c))
    }

    /// Ist es eine Modifikatortaste (meldet sich über „Flags“, tippt nichts)?
    pub fn ist_modifikator(self) -> bool {
        self.code()
            .is_some_and(|c| MODIFIKATOREN.iter().any(|(m, _)| *m == c))
    }

    /// Die Tasten, die eine fremde App beim Drücken auch selbst sieht.
    pub fn tippt_mit(self) -> bool {
        !self.ist_modifikator()
    }

    pub fn titel(self) -> String {
        match self {
            Taste::Maus(2) => "Mittlere Maustaste".into(),
            Taste::Maus(3) => "Maustaste 4 (zurück)".into(),
            Taste::Maus(4) => "Maustaste 5 (vor)".into(),
            Taste::Maus(b) => format!("Maustaste {}", b + 1),
            t => {
                let c = t.code().unwrap_or(0);
                MODIFIKATOREN
                    .iter()
                    .chain(NAMEN)
                    .find(|(m, _)| *m == c)
                    .map(|(_, n)| n.to_string())
                    .unwrap_or_else(|| format!("Taste {c}"))
            }
        }
    }

    /// Anzeigename für die gewählte Plattform. `plattform` ist `"macos"`,
    /// `"linux"` oder `"windows"` — die Oberfläche reicht ihre Kennung herein.
    /// macOS und Linux behalten die gewohnten Namen; Windows bekommt eigene,
    /// weil es weder ⌥ noch ⌘ noch Fn gibt. An den macOS-Namen ändert sich nichts.
    pub fn titel_fuer(self, plattform: &str) -> String {
        if plattform == "windows" {
            return self.titel_windows();
        }
        self.titel()
    }

    fn titel_windows(self) -> String {
        match self {
            Taste::WahlRechts => "Rechte Alt-Taste (AltGr)".into(),
            Taste::WahlLinks => "Linke Alt-Taste".into(),
            Taste::BefehlRechts => "Rechte Strg-Taste".into(),
            Taste::Fn => "Rechte Windows-Taste".into(),
            Taste::Maus(2) => "Mittlere Maustaste".into(),
            Taste::Maus(3) => "Maustaste 4 (zurück)".into(),
            Taste::Maus(4) => "Maustaste 5 (vor)".into(),
            Taste::Maus(b) => format!("Maustaste {}", b + 1),
            Taste::Tastatur(c) => WINDOWS_NAMEN
                .iter()
                .find(|(m, _)| *m == c)
                .map(|(_, n)| n.to_string())
                .unwrap_or_else(|| format!("Taste {c}")),
        }
    }

    pub fn kurz(self) -> String {
        match self {
            Taste::WahlRechts => "⌥ rechts".into(),
            Taste::WahlLinks => "⌥ links".into(),
            Taste::BefehlRechts => "⌘ rechts".into(),
            Taste::Fn => "fn".into(),
            Taste::Maus(2) => "Mittlere Maustaste".into(),
            Taste::Maus(b) => format!("Maustaste {}", b + 1),
            t => t.titel(),
        }
    }

    /// Kurzform für die gewählte Plattform (siehe [`Taste::titel_fuer`]).
    pub fn kurz_fuer(self, plattform: &str) -> String {
        if plattform == "windows" {
            return match self {
                Taste::WahlRechts => "AltGr".into(),
                Taste::WahlLinks => "Alt links".into(),
                Taste::BefehlRechts => "Strg rechts".into(),
                Taste::Fn => "Win rechts".into(),
                Taste::Maus(2) => "Mittlere Maustaste".into(),
                Taste::Maus(b) => format!("Maustaste {}", b + 1),
                t => t.titel_windows(),
            };
        }
        self.kurz()
    }
}

/// Wie der Text in die fremde App kommt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Einfuegen {
    /// Terminals bekommen getippte Zeichen, alle anderen die Zwischenablage.
    #[default]
    Automatisch,
    Einfuegen,
    Tippen,
}

impl Einfuegen {
    pub const ALLE: [Einfuegen; 3] = [
        Einfuegen::Automatisch,
        Einfuegen::Einfuegen,
        Einfuegen::Tippen,
    ];

    pub fn titel(self) -> &'static str {
        match self {
            Einfuegen::Automatisch => "Automatisch",
            Einfuegen::Einfuegen => "Einfügen",
            Einfuegen::Tippen => "Tippen",
        }
    }
}

/// Voreinstellung „nach N Tagen löschen“.
fn behalten_tage() -> Option<u32> {
    Some(2)
}

/// Voreinstellung für Gespräche: 30 Tage, `None` = nie löschen.
fn gespraeche_tage() -> Option<u32> {
    Some(30)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Einstellungen {
    pub modell: String,
    /// Nur Beschriftung: das Modell erkennt die Sprache selbst.
    pub sprache: String,
    /// Name des Eingabegeräts; `None` heißt Systemvorgabe.
    pub mikrofon: Option<String>,
    /// Eingabegerät für den Gesprächs-Mitschnitt; `None` heißt: das
    /// Diktat-Mikrofon (Vorgabe). `Some(name)` wählt ein eigenes Gerät.
    pub gespraech_mikrofon: Option<String>,
    pub ptt_an: bool,
    pub ptt_taste: Taste,
    pub einfuegen: Einfuegen,
    pub enter_danach: bool,
    /// Feste Ziel-App (Bundle-ID); `None` heißt: wo der Fokus ist.
    pub ziel_app: Option<String>,
    /// Anzeigename der Ziel-App (auch wenn sie gerade nicht läuft).
    pub ziel_name: Option<String>,
    /// Kurzer Ton bei Start und Stopp einer Aufnahme.
    pub ton: bool,
    /// Beim Diktat den Ton der Boxen aus dem Mikrofon herausrechnen (AEC).
    pub echo_filtern: bool,
    pub fokus_zurueck: bool,
    pub aufnahmen_behalten: bool,
    /// Nach wie vielen Tagen Aufnahmen (WAVs) gelöscht werden; `None` = nie.
    #[serde(default = "behalten_tage")]
    pub aufnahmen_behalten_tage: Option<u32>,
    /// Nach wie vielen Tagen Verlaufseinträge gelöscht werden; `None` = nie.
    #[serde(default = "behalten_tage")]
    pub verlauf_behalten_tage: Option<u32>,
    /// Nach wie vielen Tagen Gespräche gelöscht werden; `None` oder `Some(0)` = nie.
    #[serde(default = "gespraeche_tage")]
    pub gespraeche_behalten_tage: Option<u32>,
    pub anzeige_beim_diktieren: bool,
    /// `dark`, `light`, `mono` oder `system`.
    pub thema: String,
}

impl Default for Einstellungen {
    fn default() -> Self {
        Self {
            modell: String::new(),
            sprache: "de".into(),
            mikrofon: None,
            gespraech_mikrofon: None,
            ptt_an: false,
            ptt_taste: Taste::WahlRechts,
            einfuegen: Einfuegen::Automatisch,
            enter_danach: false,
            ziel_app: None,
            ziel_name: None,
            ton: true,
            echo_filtern: true,
            fokus_zurueck: true,
            aufnahmen_behalten: true,
            aufnahmen_behalten_tage: Some(2),
            verlauf_behalten_tage: Some(2),
            gespraeche_behalten_tage: Some(30),
            anzeige_beim_diktieren: true,
            thema: "system".into(),
        }
    }
}

impl Einstellungen {
    /// Liest JSON; alles Unlesbare ergibt die Voreinstellung.
    pub fn aus_json(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }

    pub fn als_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".into())
    }

    /// Kennt der Motor die gespeicherte Modell-ID nicht mehr (Modell entfernt,
    /// leere Voreinstellung oder falscher Motor), wird stillschweigend auf das
    /// eine Modell des Motors umgestellt — kein Fehler, kein Datenverlust.
    /// Beim allerersten Start: Push-to-Talk gleich einschalten, wo dafür keine
    /// Freigabe nötig ist (Windows). Sonst stand nach der Installation „aus“
    /// da, ohne dass etwas danach fragte — die Taste tat einfach nichts.
    pub fn erster_start(&mut self, braucht_freigabe: bool) {
        if !braucht_freigabe {
            self.ptt_an = true;
        }
    }

    pub fn modell_bereinigen(&mut self, motor: Motor) {
        if katalog::finden(motor, &self.modell).is_none() {
            self.modell = katalog::standard(motor).id.to_string();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rundlauf() {
        let e = Einstellungen {
            modell: "phonon-2.5".into(),
            ptt_an: true,
            ptt_taste: Taste::Fn,
            einfuegen: Einfuegen::Tippen,
            ..Default::default()
        };
        assert_eq!(Einstellungen::aus_json(&e.als_json()), Some(e));
    }

    #[test]
    fn erster_start_schaltet_ptt_nur_ohne_freigabe_ein() {
        let mut ohne = Einstellungen::default();
        ohne.erster_start(false);
        assert!(ohne.ptt_an);
        let mut mit = Einstellungen::default();
        mit.erster_start(true);
        assert!(!mit.ptt_an);
    }

    #[test]
    fn fehlende_felder_nehmen_die_voreinstellung() {
        let e = Einstellungen::aus_json(r#"{ "ptt_an": true }"#).unwrap();
        assert!(e.ptt_an);
        assert_eq!(e.sprache, "de");
        assert!(e.aufnahmen_behalten);
        // Alte Dateien ohne die neuen Felder bekommen die Voreinstellung.
        assert_eq!(e.aufnahmen_behalten_tage, Some(2));
        assert_eq!(e.verlauf_behalten_tage, Some(2));
        assert_eq!(e.gespraeche_behalten_tage, Some(30));
        assert!(e.gespraech_mikrofon.is_none());
        // Echo-Filter ist standardmäßig an, auch in alten Dateien ohne das Feld.
        assert!(e.echo_filtern);
    }

    #[test]
    fn tasten_rundlauf_und_namen() {
        for t in [Taste::Fn, Taste::Tastatur(105), Taste::Maus(3)] {
            let e = Einstellungen {
                ptt_taste: t,
                ..Default::default()
            };
            assert_eq!(Einstellungen::aus_json(&e.als_json()).unwrap().ptt_taste, t);
        }
        assert_eq!(Taste::aus_code(61), Taste::WahlRechts);
        assert_eq!(Taste::aus_code(105), Taste::Tastatur(105));
        assert_eq!(Taste::Tastatur(105).titel(), "F13");
        assert_eq!(Taste::Tastatur(62).titel(), "Rechte ctrl-Taste ⌃");
        assert!(Taste::Tastatur(62).ist_modifikator());
        assert!(!Taste::Tastatur(105).ist_modifikator());
        assert_eq!(Taste::Maus(3).titel(), "Maustaste 4 (zurück)");
        // Alte Einstellungsdateien bleiben lesbar.
        assert_eq!(
            Einstellungen::aus_json(r#"{"ptt_taste":"wahl-rechts"}"#)
                .unwrap()
                .ptt_taste,
            Taste::WahlRechts
        );
    }

    #[test]
    fn kaputtes_json_ist_none() {
        assert!(Einstellungen::aus_json("{ nein").is_none());
        assert!(Einstellungen::aus_json(r#"{ "ptt_taste": "kaese" }"#).is_none());
    }

    #[test]
    fn entfernte_modell_ids_werden_umgestellt() {
        let mut e = Einstellungen {
            modell: "parakeet-0.6b-v3".into(),
            ..Default::default()
        };
        e.modell_bereinigen(Motor::Onnx);
        assert_eq!(e.modell, "phonon-2.5-onnx");

        let mut e = Einstellungen {
            modell: "canary-180m-flash".into(),
            ..Default::default()
        };
        e.modell_bereinigen(Motor::Phonon);
        assert_eq!(e.modell, "phonon-2.5");

        // Die gültige ID bleibt unangetastet.
        let mut e = Einstellungen {
            modell: "phonon-2.5".into(),
            ..Default::default()
        };
        e.modell_bereinigen(Motor::Phonon);
        assert_eq!(e.modell, "phonon-2.5");

        // Eine ID des falschen Motors wird ebenfalls umgestellt.
        let mut e = Einstellungen {
            modell: "phonon-2.5-onnx".into(),
            ..Default::default()
        };
        e.modell_bereinigen(Motor::Phonon);
        assert_eq!(e.modell, "phonon-2.5");
    }
}

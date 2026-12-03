//! Das Datenmodell des Fensters — die einzige Wahrheit (AGENTS.md §2.1).
//! Die Ansichten lesen es und liefern Aktionen; was sichtbar ist, folgt aus
//! diesen Feldern, nicht aus Schaltern in der Darstellung.

use std::collections::{HashSet, VecDeque};

use dictaflow_domain::einstellungen::Einstellungen;
use dictaflow_domain::katalog::{self, Modell as KModell, Motor};
use dictaflow_domain::verlauf::Verlauf;

/// Balken der Pegelanzeige.
pub const BALKEN: usize = 72;

/// Was das Hauptfenster zeigt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bildschirm {
    KeinModell,
    Vorbereiten,
    Bereit,
    Aufnahme,
    Erkennt,
    Fertig,
}

/// Wo das gewählte Modell steht.
#[derive(Debug, Clone, PartialEq)]
pub enum MotorStatus {
    /// Nicht auf der Platte.
    Fehlt,
    /// Wird geladen (Download).
    Download {
        anteil: f32,
        text: String,
    },
    /// Prüfsummen werden kontrolliert.
    Pruefen,
    /// Auf der Platte, wird gestartet (beim ersten Mal übersetzt).
    Startet {
        stufe: String,
        seit_s: u64,
    },
    Bereit,
    /// Download oder Prüfung ging schief.
    LadenFehler(String),
    /// Das Modell liegt da, startet aber nicht.
    StartFehler(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProblemAktion {
    MikrofonEinstellungen,
    Bedienungshilfen,
    ErneutStarten,
    NeuLaden,
}

impl ProblemAktion {
    pub fn titel(self) -> &'static str {
        match self {
            ProblemAktion::MikrofonEinstellungen => "Einstellungen öffnen",
            ProblemAktion::Bedienungshilfen => "Erlauben …",
            ProblemAktion::ErneutStarten => "Erneut versuchen",
            ProblemAktion::NeuLaden => "Neu laden",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub text: String,
    pub aktion: Option<ProblemAktion>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Statistik {
    pub audio_s: f64,
    pub dekodier_ms: f64,
    pub faktor: f64,
}

/// Welches Popover oder welcher Dialog offen ist — immer höchstens eines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Offen {
    #[default]
    Nichts,
    PttSchnell,
    ModellKopf,
    ModellKarte,
    Sprache,
    Mikrofon,
    VerlaufMenue,
    VerlaufLeeren,
    ModellLoeschen(&'static str),
    Einstellungen(Reiter),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Reiter {
    #[default]
    Allgemein,
    PushToTalk,
    Modelle,
    Daten,
}

impl Reiter {
    pub const ALLE: [Reiter; 4] = [
        Reiter::Allgemein,
        Reiter::PushToTalk,
        Reiter::Modelle,
        Reiter::Daten,
    ];
    pub fn titel(self) -> &'static str {
        match self {
            Reiter::Allgemein => "Allgemein",
            Reiter::PushToTalk => "Push-to-Talk",
            Reiter::Modelle => "Modelle",
            Reiter::Daten => "Daten",
        }
    }
}

/// Wie das System heißt, auf dem wir laufen — für Texte und Fensterknöpfe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plattform {
    Mac,
    Linux,
    Windows,
}

impl Plattform {
    /// Kurzkennung für die Oberfläche; reicht sie z. B. an
    /// `Taste::titel_fuer` durch.
    pub fn kennung(self) -> &'static str {
        match self {
            Plattform::Mac => "macos",
            Plattform::Linux => "linux",
            Plattform::Windows => "windows",
        }
    }

    /// Zeichnet die Fensterknöpfe selbst statt native (Linux, Windows).
    pub fn eigene_fensterknoepfe(self) -> bool {
        matches!(self, Plattform::Linux | Plattform::Windows)
    }

    /// Die Push-to-Talk-Taste ist hier selbst wählbar (macOS, Windows; unter
    /// Linux vergibt sie der Desktop).
    pub fn waehlt_taste(self) -> bool {
        matches!(self, Plattform::Mac | Plattform::Windows)
    }
}

#[derive(Debug, Clone)]
pub struct Modell {
    pub plattform: Plattform,
    pub motor: Motor,
    pub einstellungen: Einstellungen,
    pub verlauf: Verlauf,
    /// IDs der Modelle, die vollständig auf der Platte liegen.
    pub installiert: HashSet<&'static str>,
    pub status: MotorStatus,
    /// Modell, dessen Download gerade läuft.
    pub laedt: Option<&'static str>,
    pub bildschirm_aufnahme: bool,
    pub erkennt: bool,
    pub live: bool,
    /// Push-to-Talk-Taste wird gehalten (Aufnahme für eine fremde App).
    pub ptt_gehalten: bool,
    pub ptt_freigabe: bool,
    /// Laufende Apps (Name, Kennung) für die feste Ziel-App.
    pub laufende_apps: Vec<(String, String)>,
    pub beim_anmelden: bool,
    /// Gibt es ein Symbol in der Menüleiste (dann versteckt Schließen nur)?
    pub leiste: bool,
    /// „Taste aufnehmen“ wartet auf die nächste Taste.
    pub taste_aufnehmen: bool,
    /// Die Anzeige für das Diktieren in andere Apps ist sichtbar.
    pub hud: bool,
    pub sekunden: f64,
    pub pegel: VecDeque<f32>,
    pub transkript: String,
    pub bearbeiten: bool,
    pub statistik: Option<Statistik>,
    pub aktueller_eintrag: Option<String>,
    pub geraete: Vec<String>,
    pub standardgeraet: Option<String>,
    pub problem: Option<Problem>,
    pub hinweis: Option<String>,
    pub offen: Offen,
    pub ziehen: bool,
    pub aufnahmen_groesse: String,
    /// Alte Modellordner (Name, Bytes), die zu keinem Katalog-Modell gehören.
    pub alte_modelle: Vec<(String, u64)>,
    /// Anzeige der Gesamtgröße dieser Ordner (leer = keine).
    pub alte_modelle_text: String,
    /// Sekunden seit Start, für Blinken und Pulsieren.
    pub zeit: f64,
}

impl Modell {
    pub fn neu(
        plattform: Plattform,
        motor: Motor,
        einstellungen: Einstellungen,
        verlauf: Verlauf,
    ) -> Self {
        Self {
            plattform,
            motor,
            einstellungen,
            verlauf,
            installiert: HashSet::new(),
            status: MotorStatus::Fehlt,
            laedt: None,
            bildschirm_aufnahme: false,
            erkennt: false,
            live: false,
            ptt_gehalten: false,
            ptt_freigabe: true,
            hud: false,
            taste_aufnehmen: false,
            laufende_apps: Vec::new(),
            beim_anmelden: false,
            leiste: false,
            sekunden: 0.0,
            pegel: VecDeque::from(vec![0.0; BALKEN]),
            transkript: String::new(),
            bearbeiten: false,
            statistik: None,
            aktueller_eintrag: None,
            geraete: Vec::new(),
            standardgeraet: None,
            problem: None,
            hinweis: None,
            offen: Offen::Nichts,
            ziehen: false,
            aufnahmen_groesse: String::new(),
            alte_modelle: Vec::new(),
            alte_modelle_text: String::new(),
            zeit: 0.0,
        }
    }

    /// Das gewählte Modell (unbekannte IDs → das empfohlene).
    pub fn modell(&self) -> &'static KModell {
        katalog::finden(self.motor, &self.einstellungen.modell)
            .unwrap_or_else(|| katalog::standard(self.motor))
    }

    pub fn ist_installiert(&self, m: &KModell) -> bool {
        self.installiert.contains(m.id)
    }

    pub fn bildschirm(&self) -> Bildschirm {
        if self.bildschirm_aufnahme {
            return Bildschirm::Aufnahme;
        }
        if self.erkennt {
            return Bildschirm::Erkennt;
        }
        match self.status {
            MotorStatus::Bereit => {
                if self.transkript.is_empty() {
                    Bildschirm::Bereit
                } else {
                    Bildschirm::Fertig
                }
            }
            MotorStatus::Startet { .. } | MotorStatus::Pruefen => Bildschirm::Vorbereiten,
            MotorStatus::StartFehler(_) => Bildschirm::Vorbereiten,
            _ => Bildschirm::KeinModell,
        }
    }

    pub fn bereit(&self) -> bool {
        self.status == MotorStatus::Bereit
    }

    /// Während Aufnahme, Erkennen oder Laden wird das Modell nicht gewechselt.
    pub fn darf_wechseln(&self) -> bool {
        !self.bildschirm_aufnahme
            && !self.erkennt
            && !matches!(
                self.status,
                MotorStatus::Startet { .. } | MotorStatus::Pruefen
            )
    }

    pub fn beschaeftigt(&self) -> bool {
        self.bildschirm_aufnahme || self.erkennt
    }

    pub fn sprache(&self) -> &'static katalog::Sprache {
        katalog::sprache(&self.einstellungen.sprache).unwrap_or(&katalog::SPRACHEN[1])
    }

    /// Das Mikrofon, das tatsächlich benutzt wird.
    pub fn mikrofon(&self) -> Option<&str> {
        match &self.einstellungen.mikrofon {
            Some(name) if self.geraete.iter().any(|g| g == name) => Some(name),
            _ => self.standardgeraet.as_deref(),
        }
    }

    pub fn download_anteil(&self) -> f32 {
        match &self.status {
            MotorStatus::Download { anteil, .. } => *anteil,
            _ => 0.0,
        }
    }

    pub fn uhr(&self) -> String {
        let s = self.sekunden.max(0.0) as u64;
        format!("{:02}:{:02}", s / 60, s % 60)
    }

    pub fn pegel_schieben(&mut self, wert: f32) {
        self.pegel.pop_front();
        self.pegel.push_back(wert);
    }
}

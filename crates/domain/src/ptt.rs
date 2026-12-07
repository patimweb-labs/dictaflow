//! Push-to-Talk als reine Zustandsmaschine.
//!
//! Die Plattform meldet nur, was auf der Tastatur passiert; hier wird
//! entschieden, ob daraus ein Diktat wird. Die Regeln stammen aus der
//! Swift-Fassung und sind dort im Alltag gewachsen:
//!
//! - Die Taste ist ein Modifikator. Kommt während des Haltens eine andere Taste
//!   oder ein anderer Modifikator dazu, war es ein Tastenkürzel (⌥L für @ auf
//!   deutscher Tastatur) — die Aufnahme wird still verworfen.
//! - Esc während des Haltens verwirft hörbar (mit Meldung).
//! - Wird die Taste gedrückt, während schon andere Modifikatoren unten sind,
//!   ist es ebenfalls ein Kürzel und startet nichts.
//! - Haltezeiten unter [`MINDESTHALTEN_MS`] sind ein Tippen, kein Diktat.
//! - Geht ein Loslassen verloren (Ruhezustand, sichere Eingabe), merkt das der
//!   Wächter: meldet die Plattform zweimal hintereinander „nicht unten“, endet
//!   die Aufnahme so, als wäre losgelassen worden.

/// Kürzer gehalten ist ein Tippen.
pub const MINDESTHALTEN_MS: u64 = 300;
/// Linux: Stand der globalen Taste beim Desktop-Portal (GlobalShortcuts).
/// Mac und Windows bleiben bei [`PortalStand::Aus`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PortalStand {
    /// Nicht angefragt (oder Plattform ohne Portal).
    #[default]
    Aus,
    /// Der Dialog des Desktops ist offen.
    Fragt,
    /// Angemeldet; `taste` ist die Beschreibung des Desktops (z. B. „Meta+D“).
    Bereit { taste: Option<String> },
    /// Der Dialog wurde abgebrochen oder ohne Taste bestätigt.
    OhneTaste,
    /// Der Desktop bietet keine globale Taste an.
    Fehlt(String),
}

/// Erst ab dieser Haltezeit erscheint die Anzeige — kurze Tipper flackern nicht.
pub const ANZEIGE_AB_MS: u64 = 250;
/// So viele Wächter-Takte mit losgelassener Taste beenden die Aufnahme.
const WAECHTER_TAKTE: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ereignis {
    /// Die Auslösetaste ging runter oder hoch. `andere` heißt: andere
    /// Modifikatoren sind dabei gerade unten.
    Taste { unten: bool, andere: bool, ms: u64 },
    /// Eine normale Taste wurde gedrückt.
    Tastendruck { escape: bool },
    /// Ein anderer Modifikator ging runter.
    Modifikator,
    /// Regelmäßiger Blick auf den echten Tastenzustand.
    Waechter { unten: bool, ms: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Abbruch {
    Escape,
    Kuerzel,
    ZuKurz,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Befehl {
    Starten,
    Beenden,
    Verwerfen(Abbruch),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Zustand {
    #[default]
    Frei,
    Gehalten {
        seit_ms: u64,
        oben_gesehen: u8,
    },
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Ptt {
    pub zustand: Zustand,
}

impl Ptt {
    pub fn gehalten(&self) -> bool {
        matches!(self.zustand, Zustand::Gehalten { .. })
    }

    /// Ob die Anzeige jetzt sichtbar sein soll.
    pub fn anzeige(&self, jetzt_ms: u64) -> bool {
        match self.zustand {
            Zustand::Gehalten { seit_ms, .. } => jetzt_ms.saturating_sub(seit_ms) >= ANZEIGE_AB_MS,
            Zustand::Frei => false,
        }
    }

    pub fn verarbeiten(&mut self, ereignis: Ereignis) -> Option<Befehl> {
        match (self.zustand, ereignis) {
            (
                Zustand::Frei,
                Ereignis::Taste {
                    unten: true,
                    andere: false,
                    ms,
                },
            ) => {
                self.zustand = Zustand::Gehalten {
                    seit_ms: ms,
                    oben_gesehen: 0,
                };
                Some(Befehl::Starten)
            }
            (
                Zustand::Gehalten { seit_ms, .. },
                Ereignis::Taste {
                    unten: false, ms, ..
                },
            ) => {
                self.zustand = Zustand::Frei;
                Some(ende(seit_ms, ms))
            }
            (Zustand::Gehalten { .. }, Ereignis::Tastendruck { escape }) => {
                self.zustand = Zustand::Frei;
                Some(Befehl::Verwerfen(if escape {
                    Abbruch::Escape
                } else {
                    Abbruch::Kuerzel
                }))
            }
            (Zustand::Gehalten { .. }, Ereignis::Modifikator) => {
                self.zustand = Zustand::Frei;
                Some(Befehl::Verwerfen(Abbruch::Kuerzel))
            }
            (
                Zustand::Gehalten {
                    seit_ms,
                    oben_gesehen,
                },
                Ereignis::Waechter { unten, ms },
            ) => {
                if unten {
                    self.zustand = Zustand::Gehalten {
                        seit_ms,
                        oben_gesehen: 0,
                    };
                    None
                } else if oben_gesehen + 1 >= WAECHTER_TAKTE {
                    self.zustand = Zustand::Frei;
                    Some(ende(seit_ms, ms))
                } else {
                    self.zustand = Zustand::Gehalten {
                        seit_ms,
                        oben_gesehen: oben_gesehen + 1,
                    };
                    None
                }
            }
            _ => None,
        }
    }

    /// Vergisst den gehaltenen Zustand (Push-to-Talk aus, App beendet Aufnahme).
    pub fn zuruecksetzen(&mut self) {
        self.zustand = Zustand::Frei;
    }
}

fn ende(seit_ms: u64, jetzt_ms: u64) -> Befehl {
    if jetzt_ms.saturating_sub(seit_ms) < MINDESTHALTEN_MS {
        Befehl::Verwerfen(Abbruch::ZuKurz)
    } else {
        Befehl::Beenden
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Ereignis::*;

    fn runter(ms: u64) -> Ereignis {
        Taste {
            unten: true,
            andere: false,
            ms,
        }
    }
    fn hoch(ms: u64) -> Ereignis {
        Taste {
            unten: false,
            andere: false,
            ms,
        }
    }

    #[test]
    fn halten_und_loslassen_diktiert() {
        let mut p = Ptt::default();
        assert_eq!(p.verarbeiten(runter(0)), Some(Befehl::Starten));
        assert!(!p.anzeige(100));
        assert!(p.anzeige(300));
        assert_eq!(p.verarbeiten(hoch(2000)), Some(Befehl::Beenden));
        assert!(!p.gehalten());
    }

    #[test]
    fn kurzes_tippen_wird_verworfen() {
        let mut p = Ptt::default();
        p.verarbeiten(runter(0));
        assert_eq!(
            p.verarbeiten(hoch(120)),
            Some(Befehl::Verwerfen(Abbruch::ZuKurz))
        );
    }

    #[test]
    fn alt_l_fuer_at_ist_ein_kuerzel() {
        let mut p = Ptt::default();
        p.verarbeiten(runter(0));
        assert_eq!(
            p.verarbeiten(Tastendruck { escape: false }),
            Some(Befehl::Verwerfen(Abbruch::Kuerzel))
        );
        // Das spätere Loslassen löst nichts mehr aus.
        assert_eq!(p.verarbeiten(hoch(900)), None);
    }

    #[test]
    fn escape_verwirft_mit_meldung() {
        let mut p = Ptt::default();
        p.verarbeiten(runter(0));
        assert_eq!(
            p.verarbeiten(Tastendruck { escape: true }),
            Some(Befehl::Verwerfen(Abbruch::Escape))
        );
    }

    #[test]
    fn mit_anderen_modifikatoren_startet_nichts() {
        let mut p = Ptt::default();
        assert_eq!(
            p.verarbeiten(Taste {
                unten: true,
                andere: true,
                ms: 0
            }),
            None
        );
        let mut p = Ptt::default();
        p.verarbeiten(runter(0));
        assert_eq!(
            p.verarbeiten(Modifikator),
            Some(Befehl::Verwerfen(Abbruch::Kuerzel))
        );
    }

    #[test]
    fn waechter_beendet_nach_zwei_takten() {
        let mut p = Ptt::default();
        p.verarbeiten(runter(0));
        assert_eq!(
            p.verarbeiten(Waechter {
                unten: false,
                ms: 1000
            }),
            None
        );
        assert_eq!(
            p.verarbeiten(Waechter {
                unten: true,
                ms: 1100
            }),
            None
        );
        assert_eq!(
            p.verarbeiten(Waechter {
                unten: false,
                ms: 1200
            }),
            None
        );
        assert_eq!(
            p.verarbeiten(Waechter {
                unten: false,
                ms: 1300
            }),
            Some(Befehl::Beenden)
        );
    }

    #[test]
    fn tastendruck_ohne_halten_ist_egal() {
        let mut p = Ptt::default();
        assert_eq!(p.verarbeiten(Tastendruck { escape: true }), None);
        assert_eq!(p.verarbeiten(hoch(10)), None);
    }
}

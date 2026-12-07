//! Gespräche speichern und laden: ein Ordner `Gespraeche/`, je Gespräch eine
//! Datei `<id>.json`. Geschrieben wird atomar (wie Einstellungen und Verlauf),
//! geladen wird rückwärts-tolerant über [`Gespraech::aus_json`].
//!
//! Die Funktionen mit `_in`/`_aus` nehmen den Datenordner als Parameter, damit
//! Tests mit einem `DICTAFLOW_DATEN`-artigen Temp-Ordner arbeiten können; die
//! kurzen Namen nutzen [`pfade::gespraeche`].

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use dictaflow_domain::gespraech::Gespraech;

use crate::{pfade, speicher};

pub fn ordner() -> PathBuf {
    pfade::gespraeche()
}

/// Gespräche-Ordner unter einem beliebigen Datenordner (Tests).
pub fn ordner_in(daten: &Path) -> PathBuf {
    daten.join("Gespraeche")
}

/// Schreibt ein Gespräch atomar (temporäre Datei, dann umbenennen).
pub fn speichern(g: &Gespraech) -> std::io::Result<()> {
    speichern_in(&pfade::gespraeche(), g)
}

pub fn speichern_in(ordner: &Path, g: &Gespraech) -> std::io::Result<()> {
    speicher::atomar(&ordner.join(format!("{}.json", g.id)), &g.als_json())
}

/// Lädt ein Gespräch; `None`, wenn es fehlt oder nicht lesbar ist.
pub fn laden(id: &str) -> Option<Gespraech> {
    laden_aus(&pfade::gespraeche(), id)
}

pub fn laden_aus(ordner: &Path, id: &str) -> Option<Gespraech> {
    let text = std::fs::read_to_string(ordner.join(format!("{id}.json"))).ok()?;
    Gespraech::aus_json(&text).ok()
}

/// Alle Gespräche, neueste zuerst (nach `beginn`).
pub fn auflisten() -> Vec<Gespraech> {
    auflisten_aus(&pfade::gespraeche())
}

pub fn auflisten_aus(ordner: &Path) -> Vec<Gespraech> {
    let Ok(eintraege) = std::fs::read_dir(ordner) else {
        return Vec::new();
    };
    let mut liste: Vec<Gespraech> = eintraege
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .filter_map(|text| Gespraech::aus_json(&text).ok())
        .collect();
    liste.sort_by_key(|g| std::cmp::Reverse(g.beginn));
    liste
}

/// Löscht ein Gespräch; `true`, wenn es tatsächlich entfernt wurde.
pub fn loeschen(id: &str) -> bool {
    loeschen_aus(&pfade::gespraeche(), id)
}

pub fn loeschen_aus(ordner: &Path, id: &str) -> bool {
    std::fs::remove_file(ordner.join(format!("{id}.json"))).is_ok()
}

/// Wendet die Aufbewahrung an: löscht Gespräche, deren Beginn älter als
/// `tage` Tage ist. `None` oder `Some(0)` = nie löschen. Gibt die Zahl der
/// entfernten Gespräche zurück.
pub fn aufbewahrung_anwenden(tage: Option<u32>) -> usize {
    aufbewahrung_in(&pfade::gespraeche(), tage, SystemTime::now())
}

pub fn aufbewahrung_in(ordner: &Path, tage: Option<u32>, jetzt: SystemTime) -> usize {
    let Some(tage) = tage.filter(|t| *t > 0) else {
        return 0;
    };
    let schwelle = jetzt
        .checked_sub(Duration::from_secs(u64::from(tage) * 86_400))
        .unwrap_or(UNIX_EPOCH);
    let schwelle_unix = schwelle
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut anzahl = 0;
    for g in auflisten_aus(ordner) {
        if g.beginn < schwelle_unix && loeschen_aus(ordner, &g.id) {
            anzahl += 1;
        }
    }
    anzahl
}

#[cfg(test)]
mod tests {
    use super::*;
    use dictaflow_domain::gespraech::{standard_sprecher, Abschnitt};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::SystemTime;

    fn ordner() -> PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!(
            "dictaflow-gespraeche-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&d).unwrap();
        d.join("Gespraeche")
    }

    fn gespraech(id: &str, beginn: u64) -> Gespraech {
        Gespraech {
            id: id.into(),
            titel: format!("Gespräch {id}"),
            beginn,
            dauer: 1_000,
            quelle: "Alles".into(),
            abschnitte: vec![Abschnitt {
                start_ms: 0,
                ende_ms: 1_000,
                sprecher_id: "ich".into(),
                text: "Hallo".into(),
            }],
            sprecher: standard_sprecher(),
            ..Default::default()
        }
    }

    #[test]
    fn schreiben_laden_auflisten_loeschen() {
        let o = ordner();
        speichern_in(&o, &gespraech("b", 200)).unwrap();
        speichern_in(&o, &gespraech("a", 100)).unwrap();
        // Neueste zuerst.
        let liste = auflisten_aus(&o);
        assert_eq!(liste.len(), 2);
        assert_eq!(liste[0].id, "b");
        assert_eq!(liste[1].id, "a");
        // Laden.
        assert_eq!(laden_aus(&o, "a").unwrap().titel, "Gespräch a");
        assert!(laden_aus(&o, "fehlt").is_none());
        // Löschen.
        assert!(loeschen_aus(&o, "a"));
        assert!(!loeschen_aus(&o, "a"));
        assert_eq!(auflisten_aus(&o).len(), 1);
        let _ = std::fs::remove_dir_all(o.parent().unwrap());
    }

    #[test]
    fn atomar_schreiben_hinterlaesst_keine_tempdatei() {
        let o = ordner();
        speichern_in(&o, &gespraech("x", 1)).unwrap();
        let namen: Vec<_> = std::fs::read_dir(&o)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(namen, vec!["x.json".to_string()]);
        let _ = std::fs::remove_dir_all(o.parent().unwrap());
    }

    #[test]
    fn kaputte_datei_wird_uebersprungen() {
        let o = ordner();
        std::fs::create_dir_all(&o).unwrap();
        std::fs::write(o.join("kaputt.json"), "{ nein").unwrap();
        speichern_in(&o, &gespraech("gut", 1)).unwrap();
        let liste = auflisten_aus(&o);
        assert_eq!(liste.len(), 1);
        assert_eq!(liste[0].id, "gut");
        let _ = std::fs::remove_dir_all(o.parent().unwrap());
    }

    #[test]
    fn aufbewahrung_loescht_nur_alte() {
        let o = ordner();
        let jetzt = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        speichern_in(&o, &gespraech("alt", 1_000_000 - 3 * 86_400)).unwrap();
        speichern_in(&o, &gespraech("neu", 1_000_000 - 10)).unwrap();
        // 2 Tage: nur „alt“ ist älter.
        assert_eq!(aufbewahrung_in(&o, Some(2), jetzt), 1);
        let liste = auflisten_aus(&o);
        assert_eq!(liste.len(), 1);
        assert_eq!(liste[0].id, "neu");
        // None und Some(0) löschen nie.
        assert_eq!(aufbewahrung_in(&o, None, jetzt), 0);
        assert_eq!(aufbewahrung_in(&o, Some(0), jetzt), 0);
        assert_eq!(auflisten_aus(&o).len(), 1);
        let _ = std::fs::remove_dir_all(o.parent().unwrap());
    }

    #[test]
    fn fehlender_ordner_ist_leer() {
        let o = ordner();
        assert!(auflisten_aus(&o).is_empty());
        assert_eq!(aufbewahrung_in(&o, Some(2), SystemTime::now()), 0);
        let _ = std::fs::remove_dir_all(o.parent().unwrap());
    }
}

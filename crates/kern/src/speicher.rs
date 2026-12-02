//! Einstellungen und Verlauf lesen und schreiben.
//!
//! Geschrieben wird atomar (temporäre Datei, dann umbenennen). Eine Datei, die
//! sich nicht lesen lässt, wird nicht überschrieben, sondern beiseitegelegt
//! (`.broken-<zeit>`): so geht ein Verlauf nie durch einen Lesefehler verloren.

use std::path::Path;

use dictaflow_domain::einstellungen::Einstellungen;
use dictaflow_domain::verlauf::Verlauf;

use crate::{pfade, protokoll};

pub fn atomar(pfad: &Path, inhalt: &str) -> std::io::Result<()> {
    if let Some(eltern) = pfad.parent() {
        std::fs::create_dir_all(eltern)?;
    }
    let tmp = pfad.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&tmp, inhalt)?;
    std::fs::rename(&tmp, pfad)
}

fn beiseite(pfad: &Path) {
    let zeit = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let name = pfad.file_stem().and_then(|s| s.to_str()).unwrap_or("datei");
    let ziel = pfad.with_file_name(format!("{name}.broken-{zeit}.json"));
    protokoll!(
        "speicher: {} unlesbar, verschoben nach {}",
        pfad.display(),
        ziel.display()
    );
    let _ = std::fs::rename(pfad, ziel);
}

pub fn einstellungen_laden_aus(pfad: &Path) -> Einstellungen {
    match std::fs::read_to_string(pfad) {
        Ok(text) => Einstellungen::aus_json(&text).unwrap_or_else(|| {
            beiseite(pfad);
            Einstellungen::default()
        }),
        Err(_) => Einstellungen::default(),
    }
}

pub fn einstellungen_laden() -> Einstellungen {
    einstellungen_laden_aus(&pfade::einstellungen())
}

pub fn einstellungen_sichern(e: &Einstellungen) {
    if let Err(f) = atomar(&pfade::einstellungen(), &e.als_json()) {
        protokoll!("speicher: Einstellungen nicht gesichert: {f}");
    }
}

pub fn verlauf_laden_aus(pfad: &Path) -> Verlauf {
    match std::fs::read_to_string(pfad) {
        Ok(text) => Verlauf::aus_json(&text).unwrap_or_else(|f| {
            protokoll!("speicher: Verlauf unlesbar: {f}");
            beiseite(pfad);
            Verlauf::default()
        }),
        Err(_) => Verlauf::default(),
    }
}

pub fn verlauf_laden() -> Verlauf {
    verlauf_laden_aus(&pfade::verlauf())
}

pub fn verlauf_sichern(v: &Verlauf) {
    if let Err(f) = atomar(&pfade::verlauf(), &v.als_json()) {
        protokoll!("speicher: Verlauf nicht gesichert: {f}");
    }
}

/// Neue eindeutige ID, im Format der Swift-Fassung (UUID, groß geschrieben).
pub fn neue_id() -> String {
    uuid::Uuid::new_v4().to_string().to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn ordner() -> std::path::PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!(
            "dictaflow-speicher-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn kaputter_verlauf_wird_beiseitegelegt_nicht_ueberschrieben() {
        let d = ordner();
        let p = d.join("history.json");
        std::fs::write(&p, "[{ kaputt").unwrap();
        let v = verlauf_laden_aus(&p);
        assert!(v.eintraege.is_empty());
        assert!(!p.exists());
        let beiseite: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().collect();
        assert_eq!(beiseite.len(), 1);
        assert!(beiseite[0].file_name().to_string_lossy().contains("broken"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn fehlende_dateien_ergeben_voreinstellungen() {
        let d = ordner();
        assert_eq!(
            einstellungen_laden_aus(&d.join("fehlt.json")),
            Einstellungen::default()
        );
        assert!(verlauf_laden_aus(&d.join("fehlt.json"))
            .eintraege
            .is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn atomar_schreibt_ganz() {
        let d = ordner();
        let p = d.join("unter/x.json");
        atomar(&p, "{}").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "{}");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn ids_sind_uuids() {
        let id = neue_id();
        assert_eq!(id.len(), 36);
        assert_eq!(id, id.to_uppercase());
        assert_ne!(id, neue_id());
    }
}

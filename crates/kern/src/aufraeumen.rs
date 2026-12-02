//! Räumt alte Aufnahmen (WAVs) weg, deren Änderungszeit älter als N Tage ist.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::pfade;

/// Löscht die WAVs in `pfade::aufnahmen()`, deren Änderungszeit älter als
/// `tage` Tage ist; gibt die Zahl der gelöschten Dateien zurück.
pub fn alte_aufnahmen(tage: u32) -> usize {
    alte_aufnahmen_seit(&pfade::aufnahmen(), tage, SystemTime::now())
}

/// Wie [`alte_aufnahmen`], aber für einen beliebigen Ordner und einen festen
/// Bezugszeitpunkt (Tests).
fn alte_aufnahmen_seit(ordner: &Path, tage: u32, jetzt: SystemTime) -> usize {
    let Ok(eintraege) = std::fs::read_dir(ordner) else {
        return 0;
    };
    let schwelle = jetzt
        .checked_sub(Duration::from_secs(u64::from(tage) * 86_400))
        .unwrap_or(UNIX_EPOCH);
    let mut anzahl = 0;
    for e in eintraege.flatten() {
        let p = e.path();
        if !p.extension().is_some_and(|x| x == "wav") {
            continue;
        }
        let alt = e
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(UNIX_EPOCH);
        if alt < schwelle && std::fs::remove_file(&p).is_ok() {
            anzahl += 1;
        }
    }
    anzahl
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn ordner() -> std::path::PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!(
            "dictaflow-aufraeumen-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn loescht_nur_wavs_die_aelter_als_n_tage_sind() {
        let d = ordner();
        std::fs::write(d.join("alt.wav"), b"x").unwrap();
        std::fs::write(d.join("neu.wav"), b"x").unwrap();
        std::fs::write(d.join("alt.txt"), b"x").unwrap();
        // Drei Tage später sind beide WAVs älter als zwei Tage.
        let jetzt = SystemTime::now() + Duration::from_secs(3 * 86_400);
        assert_eq!(alte_aufnahmen_seit(&d, 2, jetzt), 2);
        assert!(!d.join("alt.wav").exists());
        assert!(!d.join("neu.wav").exists());
        assert!(d.join("alt.txt").exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn laesst_junge_wavs_stehen() {
        let d = ordner();
        std::fs::write(d.join("neu.wav"), b"x").unwrap();
        let jetzt = SystemTime::now();
        assert_eq!(alte_aufnahmen_seit(&d, 2, jetzt), 0);
        assert!(d.join("neu.wav").exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn fehlender_ordner_ergibt_null() {
        let d = ordner();
        let fehlt = d.join("gibt-es-nicht");
        assert_eq!(alte_aufnahmen_seit(&fehlt, 2, SystemTime::now()), 0);
        let _ = std::fs::remove_dir_all(d);
    }
}

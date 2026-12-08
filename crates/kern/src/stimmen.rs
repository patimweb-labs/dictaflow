//! Das Stimmenmodell der Gespräche: liegt es da, und wenn nicht, im
//! Hintergrund laden (einmal, mit Prüfsumme).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use dictaflow_domain::katalog::{STIMMEN, STIMMEN_DATEI, STIMMEN_SHA256};

use crate::laden;
use crate::protokoll;

static LAEDT: AtomicBool = AtomicBool::new(false);

fn ordner() -> PathBuf {
    crate::pfade::modelle().join(STIMMEN.ordner)
}

/// Die Modelldatei, wenn sie vollständig und geprüft daliegt.
pub fn datei() -> Option<PathBuf> {
    let o = ordner();
    laden::geprueft(&STIMMEN, &o).then(|| o.join(STIMMEN_DATEI))
}

/// Lädt das Modell im Hintergrund, falls es fehlt; kehrt sofort zurück.
/// `fertig` wird nach einem erfolgreichen Laden aufgerufen.
pub fn laden_falls_noetig(fertig: impl FnOnce() + Send + 'static) {
    if datei().is_some() || LAEDT.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("stimmen-laden".into())
        .spawn(move || {
            let o = ordner();
            let ergebnis = std::fs::create_dir_all(&o)
                .map_err(anyhow::Error::from)
                .and_then(|_| {
                    // Die Summe ist bekannt (GitHub-Release); als SHA256SUMS
                    // daneben gelegt, prüft der Lader sie wie bei Phonon.
                    std::fs::write(
                        o.join("SHA256SUMS"),
                        format!("{STIMMEN_SHA256}  {STIMMEN_DATEI}\n"),
                    )
                    .map_err(anyhow::Error::from)
                })
                .and_then(|_| laden::laden(&STIMMEN, &o, &laden::Abbruch::default(), &mut |_| {}));
            LAEDT.store(false, Ordering::SeqCst);
            match ergebnis {
                Ok(()) => {
                    protokoll!("stimmen: Modell geladen");
                    fertig();
                }
                Err(f) => protokoll!("stimmen: nicht geladen: {f}"),
            }
        });
}

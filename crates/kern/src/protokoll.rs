//! Ein schlichtes Protokoll: Zeiten und Fehler, nie diktierter Text.
//! Ab 2 MB wird die Datei nach `.1` verschoben.

use std::io::Write;
use std::sync::Mutex;

const GRENZE: u64 = 2 * 1024 * 1024;
static SPERRE: Mutex<()> = Mutex::new(());

pub fn schreiben(zeile: &str) {
    let _g = SPERRE.lock();
    let pfad = crate::pfade::protokoll();
    if let Some(eltern) = pfad.parent() {
        let _ = std::fs::create_dir_all(eltern);
    }
    if std::fs::metadata(&pfad)
        .map(|m| m.len() >= GRENZE)
        .unwrap_or(false)
    {
        let _ = std::fs::rename(&pfad, pfad.with_extension("log.1"));
    }
    let jetzt = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&pfad)
    {
        let _ = writeln!(f, "{jetzt:.3} {zeile}");
    }
    if cfg!(debug_assertions) {
        eprintln!("{zeile}");
    }
}

/// `protokoll!("…{}", x)` — wie `format!`, nur ins Protokoll.
#[macro_export]
macro_rules! protokoll {
    ($($t:tt)*) => { $crate::protokoll::schreiben(&format!($($t)*)) };
}

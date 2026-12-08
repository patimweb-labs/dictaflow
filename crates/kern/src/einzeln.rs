//! Eine laufende Instanz: `dictaflow --toggle` (an ein Tastenkürzel des
//! Desktops gebunden) schickt der laufenden App „toggle“.
//!
//! Unter Unix über einen Socket im Laufzeitverzeichnis, unter Windows über
//! 127.0.0.1 mit festem Port (die Aufgabe erlaubt beides; TCP braucht keine
//! zusätzlichen Win32-Aufrufe).

#[cfg(unix)]
mod unix {
    use std::io::{Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;
    use std::sync::mpsc::Sender;
    use std::sync::Arc;

    use crate::protokoll;

    fn socket() -> PathBuf {
        let ordner = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        ordner.join(format!("dictaflow-{}.sock", unsafe { libc::getuid() }))
    }

    /// Schickt einen Befehl an die laufende App. `false`: keine läuft.
    pub fn senden(befehl: &str) -> bool {
        match UnixStream::connect(socket()) {
            Ok(mut s) => s.write_all(befehl.as_bytes()).is_ok(),
            Err(_) => false,
        }
    }

    /// Horcht auf Befehle; jeder kommt als Zeichenkette in `ziel`.
    pub fn horchen(ziel: Sender<String>, wecken: Arc<dyn Fn() + Send + Sync>) -> bool {
        let pfad = socket();
        // Eine verwaiste Datei vom letzten Absturz blockiert sonst das Binden.
        if UnixStream::connect(&pfad).is_err() {
            let _ = std::fs::remove_file(&pfad);
        }
        let Ok(horcher) = UnixListener::bind(&pfad) else {
            protokoll!("einzeln: {} belegt", pfad.display());
            return false;
        };
        std::thread::Builder::new()
            .name("einzeln".into())
            .spawn(move || {
                for verbindung in horcher.incoming().flatten() {
                    let mut text = String::new();
                    let mut v = verbindung;
                    if v.read_to_string(&mut text).is_ok()
                        && ziel.send(text.trim().to_string()).is_ok()
                    {
                        wecken();
                    }
                }
            })
            .ok();
        true
    }
}

#[cfg(windows)]
mod windows {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc::Sender;
    use std::sync::Arc;

    use crate::protokoll;

    /// Fester Port auf dem eigenen Rechner — nur für `dictaflow --toggle`.
    const ADRESSE: &str = "127.0.0.1:53817";

    pub fn senden(befehl: &str) -> bool {
        match TcpStream::connect(ADRESSE) {
            Ok(mut s) => s.write_all(befehl.as_bytes()).is_ok(),
            Err(_) => false,
        }
    }

    pub fn horchen(ziel: Sender<String>, wecken: Arc<dyn Fn() + Send + Sync>) -> bool {
        let Ok(horcher) = TcpListener::bind(ADRESSE) else {
            protokoll!("einzeln: {ADRESSE} belegt");
            return false;
        };
        std::thread::Builder::new()
            .name("einzeln".into())
            .spawn(move || {
                for verbindung in horcher.incoming().flatten() {
                    let mut text = String::new();
                    let mut v = verbindung;
                    if v.read_to_string(&mut text).is_ok()
                        && ziel.send(text.trim().to_string()).is_ok()
                    {
                        wecken();
                    }
                }
            })
            .ok();
        true
    }
}

/// Schickt einen Befehl an die laufende App. `false`: keine läuft.
pub fn senden(befehl: &str) -> bool {
    #[cfg(unix)]
    return unix::senden(befehl);
    #[cfg(windows)]
    return windows::senden(befehl);
}

/// Horcht auf Befehle; jeder kommt als Zeichenkette in `ziel`. `false`:
/// eine andere Instanz horcht schon (zwei gleichzeitig gestartete Apps).
pub fn horchen(
    ziel: std::sync::mpsc::Sender<String>,
    wecken: std::sync::Arc<dyn Fn() + Send + Sync>,
) -> bool {
    #[cfg(unix)]
    return unix::horchen(ziel, wecken);
    #[cfg(windows)]
    return windows::horchen(ziel, wecken);
}

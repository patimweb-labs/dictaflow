//! Wo DictaFlow seine Dateien ablegt.
//!
//! macOS: `~/Library/Application Support/PhononDiktat` — derselbe Ordner wie
//! die Swift-Fassung, damit Modelle (346 MB) und Verlauf beim Umstieg bleiben.
//! Linux: die XDG-Verzeichnisse. Windows: `%APPDATA%\DictaFlow` für Daten,
//! das Protokoll nach `%LOCALAPPDATA%\DictaFlow`.

use std::path::PathBuf;

fn umgebung(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn zuhause() -> PathBuf {
    umgebung("HOME")
        .or_else(|| umgebung("USERPROFILE"))
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// Portabler Modus: Liegt neben dem Programm eine Datei `portable.txt`, bleibt
/// alles (Einstellungen, Verlauf, Modelle, Protokoll) im Ordner `Daten` daneben —
/// z. B. für einen USB-Stick oder ohne Installation. Gedacht für Windows, wirkt
/// aber überall gleich.
pub fn portabel() -> Option<PathBuf> {
    let ordner = std::env::current_exe().ok()?.parent()?.to_path_buf();
    portabel_in(&ordner)
}

fn portabel_in(ordner: &std::path::Path) -> Option<PathBuf> {
    ordner
        .join("portable.txt")
        .is_file()
        .then(|| ordner.join("Daten"))
}

/// Daten: Modelle, Verlauf, Aufnahmen. `DICTAFLOW_DATEN` überschreibt (Tests).
pub fn daten() -> PathBuf {
    if let Some(p) = umgebung("DICTAFLOW_DATEN") {
        return p;
    }
    if let Some(p) = portabel() {
        return p;
    }
    if cfg!(target_os = "macos") {
        zuhause().join("Library/Application Support/PhononDiktat")
    } else if cfg!(target_os = "windows") {
        umgebung("APPDATA")
            .unwrap_or_else(zuhause)
            .join("DictaFlow")
    } else {
        umgebung("XDG_DATA_HOME")
            .unwrap_or_else(|| zuhause().join(".local/share"))
            .join("dictaflow")
    }
}

pub fn modelle() -> PathBuf {
    daten().join("Models")
}

pub fn modell(ordner: &str) -> PathBuf {
    modelle().join(ordner)
}

pub fn verlauf() -> PathBuf {
    daten().join("history.json")
}

pub fn aufnahmen() -> PathBuf {
    daten().join("Recordings")
}

/// Gespräche (Mitschnitte als Text).
pub fn gespraeche() -> PathBuf {
    daten().join("Gespraeche")
}

/// Einstellungen. Die Swift-Fassung nutzte UserDefaults; hier eine JSON-Datei.
pub fn einstellungen() -> PathBuf {
    if portabel().is_some() {
        return daten().join("settings.json");
    }
    if cfg!(target_os = "linux") {
        umgebung("XDG_CONFIG_HOME")
            .unwrap_or_else(|| zuhause().join(".config"))
            .join("dictaflow/settings.json")
    } else {
        // macOS und Windows legen die Einstellungen zu den Daten.
        daten().join("settings.json")
    }
}

pub fn protokoll() -> PathBuf {
    if let Some(p) = umgebung("DICTAFLOW_DATEN").or_else(portabel) {
        return p.join("DictaFlow.log");
    }
    if cfg!(target_os = "macos") {
        zuhause().join("Library/Logs/DictaFlow.log")
    } else if cfg!(target_os = "windows") {
        umgebung("LOCALAPPDATA")
            .unwrap_or_else(zuhause)
            .join("DictaFlow/DictaFlow.log")
    } else {
        umgebung("XDG_STATE_HOME")
            .unwrap_or_else(|| zuhause().join(".local/state"))
            .join("dictaflow/DictaFlow.log")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portabel_nur_mit_markierungsdatei() {
        let d = std::env::temp_dir().join(format!("dictaflow-portabel-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(portabel_in(&d), None);
        std::fs::write(d.join("portable.txt"), "").unwrap();
        assert_eq!(portabel_in(&d), Some(d.join("Daten")));
        let _ = std::fs::remove_dir_all(d);
    }
}

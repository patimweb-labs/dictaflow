//! Modelle von Hugging Face laden und prüfen.
//!
//! Jede Datei landet erst als `.part` und wird nach geprüfter Größe an ihren
//! Platz geschoben — ein abgebrochener Download sieht nie wie ein Modell aus.
//! Vorher wird der freie Platz geprüft. Wo das Repo `SHA256SUMS` veröffentlicht
//! (Phonon), wird danach jede Datei gegen ihre Summe geprüft; erst dann
//! entsteht die Marke `.verified`. Ältere Installationen ohne Marke werden
//! einmal nachgeprüft.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use dictaflow_domain::katalog::{Modell, Motor};
use sha2::{Digest, Sha256};

use crate::protokoll;

const MARKE: &str = ".verified";
/// Spielraum über der Modellgröße, damit die Platte nicht randvoll wird.
const RESERVE: u64 = 200 * 1024 * 1024;

#[derive(Debug, Clone, Default)]
pub struct Fortschritt {
    pub datei: String,
    pub fertig: u64,
    pub gesamt: u64,
}

impl Fortschritt {
    pub fn anteil(&self) -> f32 {
        if self.gesamt == 0 {
            0.0
        } else {
            (self.fertig as f32 / self.gesamt as f32).clamp(0.0, 1.0)
        }
    }
}

/// Abbruchzeichen, geteilt mit dem Arbeitsthread.
#[derive(Debug, Clone, Default)]
pub struct Abbruch(Arc<AtomicBool>);

impl Abbruch {
    pub fn abbrechen(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn abgebrochen(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Liegen alle nötigen Dateien mit der richtigen Größe da?
pub fn vollstaendig(modell: &Modell, ordner: &Path) -> bool {
    modell.dateien.iter().filter(|d| d.noetig).all(|d| {
        std::fs::metadata(ordner.join(d.pfad))
            .map(|m| d.bytes == 0 || m.len() == d.bytes)
            .unwrap_or(false)
    })
}

/// Vollständig und (wo es Summen gibt) geprüft.
pub fn geprueft(modell: &Modell, ordner: &Path) -> bool {
    vollstaendig(modell, ordner) && (!modell.pruefsummen || ordner.join(MARKE).exists())
}

/// Prüft eine vorhandene Installation ohne Marke nach (einmalig, dauert ein
/// paar Sekunden für 346 MB). Setzt die Marke bei Erfolg.
pub fn nachpruefen(modell: &Modell, ordner: &Path) -> Result<()> {
    if !vollstaendig(modell, ordner) {
        bail!("Das Modell ist unvollständig — bitte neu laden.");
    }
    if modell.pruefsummen && !ordner.join(MARKE).exists() {
        summen_pruefen(ordner)?;
        let _ = std::fs::write(ordner.join(MARKE), "");
    }
    Ok(())
}

/// Lädt alle fehlenden Dateien. `melden` bekommt den Fortschritt, `abbruch`
/// wird zwischen den Blöcken abgefragt.
pub fn laden(
    modell: &Modell,
    ordner: &Path,
    abbruch: &Abbruch,
    melden: &mut dyn FnMut(Fortschritt),
) -> Result<()> {
    std::fs::create_dir_all(ordner).with_context(|| format!("{} anlegen", ordner.display()))?;
    let gesamt = modell.bytes();
    let schon: u64 = modell
        .dateien
        .iter()
        .filter(|d| d.bytes > 0 && groesse(&ordner.join(d.pfad)) == Some(d.bytes))
        .map(|d| d.bytes)
        .sum();
    if let Some(frei) = frei(ordner) {
        let noetig = gesamt - schon + RESERVE;
        if frei < noetig {
            bail!(
                "Nicht genug Speicherplatz: {} MB nötig, {} MB frei.",
                noetig / 1_000_000,
                frei / 1_000_000
            );
        }
    }

    let agent = crate::system::http_agent()
        .user_agent(concat!("DictaFlow/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(std::time::Duration::from_secs(20))
        .timeout_read(std::time::Duration::from_secs(60))
        .build();
    let mut fertig = schon;
    for d in modell.dateien {
        let ziel = ordner.join(d.pfad);
        if d.bytes > 0 && groesse(&ziel) == Some(d.bytes) {
            continue;
        }
        if abbruch.abgebrochen() {
            bail!("Download abgebrochen.");
        }
        if let Some(eltern) = ziel.parent() {
            std::fs::create_dir_all(eltern)?;
        }
        let teil = ziel.with_file_name(format!(
            "{}.part",
            ziel.file_name().and_then(|n| n.to_str()).unwrap_or("datei")
        ));
        let _ = std::fs::remove_file(&teil);
        let url = modell.url(d.pfad);
        let antwort = match agent.get(&url).call() {
            Ok(a) => a,
            // Lizenztexte und Hinweise sind Beiwerk: fehlen sie, ist das kein Abbruch.
            Err(ureq::Error::Status(404, _)) if !d.noetig => {
                protokoll!("laden: {} fehlt im Repo, übersprungen", d.pfad);
                continue;
            }
            Err(f) => bail!("Hugging Face ist nicht erreichbar ({f})."),
        };
        let mut leser = antwort.into_reader();
        let mut datei = std::fs::File::create(&teil)?;
        let mut puffer = vec![0u8; 1 << 20];
        let mut diese = 0u64;
        loop {
            if abbruch.abgebrochen() {
                drop(datei);
                let _ = std::fs::remove_file(&teil);
                bail!("Download abgebrochen.");
            }
            let n = leser.read(&mut puffer).context("Verbindung abgebrochen")?;
            if n == 0 {
                break;
            }
            datei
                .write_all(&puffer[..n])
                .context("Schreiben fehlgeschlagen — Platte voll?")?;
            diese += n as u64;
            melden(Fortschritt {
                datei: d.pfad.to_string(),
                fertig: fertig + diese,
                gesamt,
            });
        }
        datei.flush()?;
        drop(datei);
        if d.bytes > 0 && diese != d.bytes {
            let _ = std::fs::remove_file(&teil);
            bail!(
                "{} unvollständig ({} von {} Bytes).",
                d.pfad,
                diese,
                d.bytes
            );
        }
        std::fs::rename(&teil, &ziel)?;
        fertig += if d.bytes > 0 { d.bytes } else { 0 };
    }
    if !vollstaendig(modell, ordner) {
        bail!("Das Modell ist nach dem Download unvollständig.");
    }
    if modell.pruefsummen {
        melden(Fortschritt {
            datei: "Prüfsummen".into(),
            fertig: gesamt,
            gesamt,
        });
        summen_pruefen(ordner)?;
        std::fs::write(ordner.join(MARKE), "")?;
    }
    protokoll!("laden: {} fertig", modell.id);
    Ok(())
}

/// Prüft jede in `SHA256SUMS` genannte Datei. Fehlt die Liste, reicht die
/// Vollständigkeit (wie in der Swift-Fassung).
fn summen_pruefen(ordner: &Path) -> Result<()> {
    let Ok(liste) = std::fs::read_to_string(ordner.join("SHA256SUMS")) else {
        protokoll!("laden: keine SHA256SUMS, nur Vollständigkeit geprüft");
        return Ok(());
    };
    for zeile in liste.lines() {
        let mut teile = zeile.split_whitespace();
        let (Some(summe), Some(name)) = (teile.next(), teile.next()) else {
            continue;
        };
        let name = name.trim_start_matches('*').trim_start_matches("./");
        let pfad = ordner.join(name);
        if !pfad.exists() {
            continue; // Beiwerk, das nicht geladen wurde.
        }
        let ist = sha256(&pfad)?;
        if !ist.eq_ignore_ascii_case(summe) {
            bail!("{name} ist beschädigt (Prüfsumme passt nicht) — bitte neu laden.");
        }
    }
    Ok(())
}

fn sha256(pfad: &Path) -> Result<String> {
    let mut f = std::fs::File::open(pfad)?;
    let mut h = Sha256::new();
    let mut puffer = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut puffer)?;
        if n == 0 {
            break;
        }
        h.update(&puffer[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Löscht ein Modell vollständig.
pub fn entfernen(ordner: &Path) -> Result<()> {
    if ordner.exists() {
        std::fs::remove_dir_all(ordner)
            .with_context(|| format!("{} ließ sich nicht löschen", ordner.display()))?;
    }
    Ok(())
}

/// Unterordner im Modellverzeichnis, die zu keinem Modell des Motors gehören
/// (alte Modelle aus früheren Versionen), mit ihrer Größe in Bytes, nach Name
/// sortiert. Das aktuelle Modell liegt im Katalog und wird nie genannt.
pub fn alte_modelle(motor: Motor, verzeichnis: &Path) -> Vec<(String, u64)> {
    // Das Stimmenmodell der Gespräche ist kein altes Modell.
    let bekannte: Vec<&str> = dictaflow_domain::katalog::alle(motor)
        .iter()
        .map(|m| m.ordner)
        .chain([dictaflow_domain::katalog::STIMMEN.ordner])
        .collect();
    alte_ordner(&bekannte, verzeichnis)
}

/// Kern der Prüfung: Unterordner, deren Name nicht in `bekannte` steht.
fn alte_ordner(bekannte: &[&str], verzeichnis: &Path) -> Vec<(String, u64)> {
    let mut aus: Vec<(String, u64)> = std::fs::read_dir(verzeichnis)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let pfad = e.path();
                    if !pfad.is_dir() {
                        return None;
                    }
                    let name = e.file_name().to_string_lossy().into_owned();
                    if bekannte.iter().any(|b| *b == name) {
                        return None;
                    }
                    Some((name, ordner_groesse(&pfad)))
                })
                .collect()
        })
        .unwrap_or_default();
    aus.sort();
    aus
}

/// Rekursive Größe eines Verzeichnisses in Bytes.
fn ordner_groesse(pfad: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(pfad) else {
        return 0;
    };
    let mut summe = 0;
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            summe += ordner_groesse(&p);
        } else if let Ok(m) = e.metadata() {
            summe += m.len();
        }
    }
    summe
}

fn groesse(pfad: &Path) -> Option<u64> {
    std::fs::metadata(pfad).ok().map(|m| m.len())
}

/// Freie Bytes auf dem Laufwerk von `pfad` (für normale Nutzer verfügbar).
fn frei(pfad: &Path) -> Option<u64> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        let breit: Vec<u16> = pfad
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut verfuegbar = 0u64;
        // SAFETY: `breit` ist nullterminiert, die Zeiger sind gültig.
        let ok = unsafe {
            windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                breit.as_ptr(),
                &mut verfuegbar,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        (ok != 0).then_some(verfuegbar)
    }
    #[cfg(not(target_os = "windows"))]
    {
        use std::os::unix::ffi::OsStrExt;
        let c = std::ffi::CString::new(pfad.as_os_str().as_bytes()).ok()?;
        // SAFETY: `c` ist nullterminiert, `s` beschreibbar und richtig groß.
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
            return None;
        }
        // Die Feldbreiten unterscheiden sich zwischen macOS und Linux.
        #[allow(clippy::unnecessary_cast)]
        Some((s.f_bavail as u64).saturating_mul(s.f_frsize as u64))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dictaflow_domain::katalog::Datei;

    const MINI: Modell = Modell {
        id: "mini",
        motor: Motor::Onnx,
        titel: "Mini",
        beschreibung: "",
        repo: "x/y",
        ordner: "mini",
        sprachen_text: "",
        pruefsummen: true,
        dateien: &[Datei {
            pfad: "a.bin",
            bytes: 3,
            noetig: true,
        }],
    };

    fn ordner(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("dictaflow-laden-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn falsche_groesse_ist_unvollstaendig() {
        let d = ordner("groesse");
        std::fs::write(d.join("a.bin"), b"ab").unwrap();
        assert!(!vollstaendig(&MINI, &d));
        std::fs::write(d.join("a.bin"), b"abc").unwrap();
        assert!(vollstaendig(&MINI, &d));
        assert!(!geprueft(&MINI, &d), "ohne Marke nicht geprüft");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn nachpruefen_erkennt_beschaedigte_dateien() {
        let d = ordner("summen");
        std::fs::write(d.join("a.bin"), b"abc").unwrap();
        // sha256("abc")
        let gut = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        std::fs::write(d.join("SHA256SUMS"), format!("{gut}  a.bin\n")).unwrap();
        nachpruefen(&MINI, &d).unwrap();
        assert!(geprueft(&MINI, &d));

        std::fs::remove_file(d.join(MARKE)).unwrap();
        std::fs::write(d.join("a.bin"), b"abd").unwrap();
        assert!(nachpruefen(&MINI, &d).is_err());
        assert!(!geprueft(&MINI, &d));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn abbruch_vor_dem_start() {
        let d = ordner("abbruch");
        let a = Abbruch::default();
        a.abbrechen();
        let f = laden(&MINI, &d, &a, &mut |_| {}).unwrap_err();
        assert!(f.to_string().contains("abgebrochen"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn freier_platz_ist_lesbar() {
        assert!(frei(&std::env::temp_dir()).unwrap_or(0) > 0);
    }

    #[test]
    fn alte_modelle_findet_nur_fremde_ordner() {
        let d = ordner("alte");
        // Bekanntes Modell bleibt unerwähnt.
        std::fs::create_dir_all(d.join("mini")).unwrap();
        std::fs::write(d.join("mini/a.bin"), b"abc").unwrap();
        // Fremder Ordner mit Unterordner: 5 + 7 Bytes.
        std::fs::create_dir_all(d.join("altes-modell/unter")).unwrap();
        std::fs::write(d.join("altes-modell/x.bin"), b"12345").unwrap();
        std::fs::write(d.join("altes-modell/unter/y.bin"), b"1234567").unwrap();
        // Eine Datei direkt im Modellverzeichnis zählt nicht.
        std::fs::write(d.join("lesemich.txt"), b"xx").unwrap();

        assert_eq!(
            alte_ordner(&["mini"], &d),
            vec![("altes-modell".to_string(), 12)]
        );
        let _ = std::fs::remove_dir_all(d);
    }
}

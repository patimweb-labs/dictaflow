//! Selbst aktualisieren — Netz, Dateien, Tausch (nach dem Muster von mcp-quiver).
//!
//! Reihenfolge, immer dieselbe:
//!
//! 1. **Fragen**: die Weiterleitung von `releases/latest` nennt die Fassung
//!    (ohne GitHub-API, also ohne deren Kontingent), `SHA256SUMS` desselben
//!    Releases die Prüfsummen.
//! 2. **Laden** in den Datenordner (`Updates/<fassung>`), Größe begrenzt,
//!    SHA-256 über alles. Was nicht stimmt, wird gelöscht.
//! 3. **Vorbereiten**: entpacken (DMG, ZIP) bzw. kopieren (AppImage) in einen
//!    Arbeitsordner — nie über das laufende Programm.
//! 4. **Selbsttest** der neuen Fassung (`--selbsttest`, Exit 0, mit Frist).
//!    Scheitert er, bleibt alles, wie es ist.
//! 5. **Tauschen**: die alte Fassung wird zu `<name>.old`, die neue kommt an
//!    ihren Platz. Die Sicherung bleibt, bis die neue Fassung ihren Start
//!    bewiesen hat ([`bestaetigen`]); sonst holt [`rueckfall`] sie zurück.
//! 6. **Neustart**: die neue Fassung startet mit `--nach-update` und wartet,
//!    bis diese hier beendet ist.
//!
//! Beim MSI tauscht `msiexec` (je Benutzer, ohne Rückfrage); Tonfeder startet
//! danach neu. Einstellungen, Verlauf, Gespräche und Modelle liegen außerhalb
//! des Programms und werden nie angefasst.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};
use tonfeder_domain::aktualisierung::{self as rechnung, Angebot, Art, Fassung, Ort};

use crate::{protokoll, system};

/// Die laufende Fassung.
pub const LAUFEND: &str = env!("CARGO_PKG_VERSION");
/// Woher die Fassungen kommen.
pub fn basis() -> String {
    std::env::var("TONFEDER_UPDATE_BASIS")
        .ok()
        .filter(|b| !b.trim().is_empty())
        .unwrap_or_else(|| format!("https://github.com/{}", rechnung::REPO))
}
/// So lange darf die neue Fassung für den Selbsttest brauchen.
const SELBSTTEST_FRIST: Duration = Duration::from_secs(60);
/// Endung der Sicherung neben dem Programm.
const SICHERUNG: &str = "old";
/// Marke im Datenordner, solange die neue Fassung ihren Start nicht bewiesen hat.
const MARKE: &str = "update-pending.json";
/// Wie oft die Automatik eine Fassung schon eingespielt hat.
const VERSUCHE: &str = "update-auto.json";

/// Wo und wie Tonfeder hier liegt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aufstellung {
    pub art: Art,
    /// Was getauscht wird: Bündel, AppImage-Datei oder Programm.
    pub ziel: PathBuf,
    /// Was nach dem Tausch startet (im Bündel: `Contents/MacOS/<name>`).
    pub programm: PathBuf,
    pub schreibbar: bool,
}

impl Aufstellung {
    /// Die Aufstellung dieses Prozesses.
    pub fn dieses() -> Aufstellung {
        let programm = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("tonfeder"));
        let ort = Ort {
            system: std::env::consts::OS.to_string(),
            programm: programm.to_string_lossy().into_owned(),
            lokal: std::env::var("LOCALAPPDATA").ok(),
            portabel: crate::pfade::portabel().is_some(),
            appimage: std::env::var("APPIMAGE").ok().filter(|p| !p.is_empty()),
            flatpak: std::env::var_os("FLATPAK_ID").is_some(),
        };
        let art = rechnung::art_erkennen(&ort);
        let ziel = PathBuf::from(rechnung::ziel(art, &ort));
        let schreibbar = art.tauschbar() && schreibbar(&ziel);
        let programm = match art {
            Art::AppBundle => programm,
            _ => ziel.clone(),
        };
        Aufstellung {
            art,
            ziel,
            programm,
            schreibbar,
        }
    }

    /// Das Programm, das nach dem Tausch gestartet wird.
    pub fn programm(&self) -> PathBuf {
        self.programm.clone()
    }
}

/// Startargument der neuen Fassung: auf das Ende der alten warten.
pub const NACH_UPDATE: &str = "--nach-update";
/// Startargument: ohne Fenster starten (nur das Symbol in der Leiste).
pub const VERSTECKT: &str = "--versteckt";

/// Steht ein Tausch noch unbestätigt aus? (Billig: nur ein Dateiblick.)
pub fn marke_da(daten: &Path) -> bool {
    daten.join(MARKE).is_file()
}

/// Darf hier getauscht werden? Mit einer Probedatei gefragt — die einzige
/// Antwort, die Gruppenrechte und Geräteverwaltung mitzählt. Ein Bündel wird
/// daneben getauscht: dafür braucht es Schreibrecht im Ordner darüber.
fn schreibbar(ziel: &Path) -> bool {
    let ordner = ziel.parent().unwrap_or(ziel);
    let probe = ordner.join(format!(".tonfeder-probe-{}", std::process::id()));
    let ok = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&probe)
        .is_ok();
    let _ = std::fs::remove_file(&probe);
    ok && (!ziel.is_dir() || {
        let innen = ziel.join(format!(".tonfeder-probe-{}", std::process::id()));
        let ok = std::fs::File::create(&innen).is_ok();
        let _ = std::fs::remove_file(&innen);
        ok
    })
}

fn agent(weiterleiten: bool) -> ureq::Agent {
    system::http_agent()
        .user_agent(concat!("Tonfeder/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(60))
        .redirects(if weiterleiten { 5 } else { 0 })
        .build()
}

/// Die veröffentlichte Fassung: aus der Weiterleitung von `releases/latest`.
pub fn neueste_fassung(basis: &str) -> Result<Fassung> {
    let url = format!("{basis}/releases/latest");
    let antwort = agent(false)
        .get(&url)
        .call()
        .map_err(|f| anyhow::anyhow!("GitHub ist nicht erreichbar ({f})"))?;
    let ort = antwort
        .header("location")
        .context("GitHub nennt keine neueste Fassung")?;
    rechnung::fassung_aus_weiterleitung(ort).with_context(|| format!("unbekannte Fassung in {ort}"))
}

/// `SHA256SUMS` einer Fassung.
pub fn pruefsummen(basis: &str, fassung: Fassung) -> Result<BTreeMap<String, String>> {
    let url = format!("{basis}/releases/download/v{fassung}/SHA256SUMS");
    let mut text = String::new();
    agent(true)
        .get(&url)
        .call()
        .map_err(|f| anyhow::anyhow!("Prüfsummen nicht erreichbar ({f})"))?
        .into_reader()
        .take(64 * 1024)
        .read_to_string(&mut text)?;
    Ok(rechnung::pruefsummen_lesen(&text))
}

/// Fragen: gibt es etwas Neueres, und darf es hier getauscht werden?
pub fn angebot_holen(basis: &str, aufstellung: &Aufstellung) -> Result<Angebot> {
    let fassung = neueste_fassung(basis)?;
    if !rechnung::neuer(&fassung.to_string(), LAUFEND) {
        return Ok(Angebot::Aktuell);
    }
    // Prüfsummen nur, wenn sie gebraucht werden.
    let summen = if aufstellung.art.tauschbar() && aufstellung.schreibbar {
        pruefsummen(basis, fassung)?
    } else {
        BTreeMap::new()
    };
    Ok(rechnung::angebot(
        fassung,
        LAUFEND,
        aufstellung.art,
        aufstellung.schreibbar,
        &summen,
    ))
}

/// Das Paket laden und prüfen. Liegt es schon richtig da, wird nicht neu geladen.
pub fn laden(
    basis: &str,
    fassung: Fassung,
    paket: &str,
    sha256: &str,
    ordner: &Path,
    melden: &mut dyn FnMut(f32),
) -> Result<PathBuf> {
    if !rechnung::ist_dateiname(paket) {
        bail!("unbrauchbarer Paketname");
    }
    std::fs::create_dir_all(ordner)?;
    let ziel = ordner.join(paket);
    if summe(&ziel).ok().as_deref() == Some(sha256) {
        melden(1.0);
        return Ok(ziel);
    }
    let url = format!("{basis}/releases/download/v{fassung}/{paket}");
    let antwort = agent(true)
        .get(&url)
        .call()
        .map_err(|f| anyhow::anyhow!("Paket nicht erreichbar ({f})"))?;
    let gesamt = antwort
        .header("content-length")
        .and_then(|l| l.parse::<u64>().ok());
    if gesamt.is_some_and(|g| g > rechnung::PAKET_BYTES_MAX) {
        bail!("Paket zu groß");
    }
    let teil = ordner.join(format!("{paket}.part"));
    let mut datei = std::fs::File::create(&teil)?;
    let mut leser = antwort.into_reader().take(rechnung::PAKET_BYTES_MAX + 1);
    let mut hash = Sha256::new();
    let mut puffer = vec![0u8; 256 * 1024];
    let mut fertig: u64 = 0;
    let ergebnis: Result<()> = (|| {
        loop {
            let n = leser.read(&mut puffer)?;
            if n == 0 {
                break;
            }
            fertig += n as u64;
            if fertig > rechnung::PAKET_BYTES_MAX {
                bail!("Paket zu groß");
            }
            hash.update(&puffer[..n]);
            datei.write_all(&puffer[..n])?;
            if let Some(g) = gesamt {
                melden((fertig as f32 / g.max(1) as f32).min(1.0));
            }
        }
        datei.sync_all()?;
        if gesamt.is_some_and(|g| g != fertig) {
            bail!("Paket unvollständig ({fertig} Bytes)");
        }
        if hex(&hash.finalize()) != sha256 {
            bail!("Prüfsumme des Pakets stimmt nicht");
        }
        Ok(())
    })();
    drop(datei);
    if let Err(f) = ergebnis {
        let _ = std::fs::remove_file(&teil);
        return Err(f);
    }
    let _ = std::fs::remove_file(&ziel);
    std::fs::rename(&teil, &ziel)?;
    melden(1.0);
    Ok(ziel)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn summe(pfad: &Path) -> Result<String> {
    let mut datei = std::fs::File::open(pfad)?;
    let mut hash = Sha256::new();
    let mut puffer = vec![0u8; 256 * 1024];
    loop {
        let n = datei.read(&mut puffer)?;
        if n == 0 {
            break;
        }
        hash.update(&puffer[..n]);
    }
    Ok(hex(&hash.finalize()))
}

/// Der Selbsttest einer Fassung: `--selbsttest`, Exit 0, mit Frist. Ein
/// hängendes Programm wird beendet und zählt als gescheitert.
pub fn selbsttest(programm: &Path) -> bool {
    let mut befehl = std::process::Command::new(programm);
    befehl
        .arg("--selbsttest")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    system::ohne_fenster(&mut befehl);
    let Ok(mut kind) = befehl.spawn() else {
        return false;
    };
    let ende = Instant::now() + SELBSTTEST_FRIST;
    loop {
        match kind.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < ende => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = kind.kill();
                let _ = kind.wait();
                return false;
            }
        }
    }
}

/// Was das Einspielen ergeben hat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ergebnis {
    /// Getauscht; `programm` startet die neue Fassung.
    Getauscht { programm: PathBuf },
    /// Das MSI tauscht selbst; danach startet `programm`.
    Installer { paket: PathBuf, programm: PathBuf },
}

/// Vorbereiten, Selbsttest, tauschen, Marke schreiben.
pub fn einspielen(
    aufstellung: &Aufstellung,
    paket: &Path,
    arbeitsordner: &Path,
    daten: &Path,
    test: &dyn Fn(&Path) -> bool,
) -> Result<Ergebnis> {
    if !aufstellung.art.tauschbar() || !aufstellung.schreibbar {
        bail!("Diese Installation aktualisiert sich nicht selbst.");
    }
    if aufstellung.art == Art::Msi {
        return Ok(Ergebnis::Installer {
            paket: paket.to_path_buf(),
            programm: aufstellung.programm(),
        });
    }
    let _ = std::fs::remove_dir_all(arbeitsordner);
    std::fs::create_dir_all(arbeitsordner)?;
    let neu = match aufstellung.art {
        Art::AppBundle => system::buendel_aus_dmg(paket, arbeitsordner)?,
        Art::Portabel => {
            let baum = arbeitsordner.join("neu");
            system::zip_entpacken(paket, &baum)?;
            let name = aufstellung
                .ziel
                .file_name()
                .context("Programmname fehlt")?
                .to_owned();
            finde_datei(&baum, &name).context("Im Paket liegt kein Tonfeder.exe")?
        }
        Art::AppImage => {
            let neu = arbeitsordner.join("Tonfeder.AppImage");
            std::fs::copy(paket, &neu)?;
            neu
        }
        Art::Msi | Art::Fremd(_) => bail!("nicht tauschbar"),
    };
    ausfuehrbar(&neu)?;
    let zu_testen = match aufstellung.art {
        Art::AppBundle => {
            let name = aufstellung
                .programm()
                .file_name()
                .context("Programmname fehlt")?
                .to_owned();
            neu.join("Contents").join("MacOS").join(name)
        }
        _ => neu.clone(),
    };
    if !test(&zu_testen) {
        bail!("Die neue Fassung hat den Selbsttest nicht bestanden; nichts getauscht.");
    }
    let sicherung = sicherung_von(&aufstellung.ziel);
    tauschen(&neu, &aufstellung.ziel, &sicherung)?;
    marke_schreiben(daten, &aufstellung.ziel, &sicherung)?;
    protokoll!("update: getauscht, Sicherung {}", sicherung.display());
    Ok(Ergebnis::Getauscht {
        programm: aufstellung.programm(),
    })
}

fn finde_datei(ordner: &Path, name: &std::ffi::OsStr) -> Option<PathBuf> {
    for eintrag in std::fs::read_dir(ordner).ok()?.flatten() {
        let pfad = eintrag.path();
        if pfad.is_dir() {
            if let Some(f) = finde_datei(&pfad, name) {
                return Some(f);
            }
        } else if pfad
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case(name))
        {
            return Some(pfad);
        }
    }
    None
}

fn ausfuehrbar(pfad: &Path) -> Result<()> {
    if pfad.is_file() {
        system::ausfuehrbar_machen(pfad)?;
    }
    Ok(())
}

/// `Tonfeder.exe` → `Tonfeder.exe.old`, `Tonfeder.app` → `Tonfeder.app.old`.
pub fn sicherung_von(ziel: &Path) -> PathBuf {
    let name = ziel
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "tonfeder".into());
    ziel.with_file_name(format!("{name}.{SICHERUNG}"))
}

/// Alte Fassung umbenennen, neue hinstellen; scheitert das, kommt die alte zurück.
fn tauschen(neu: &Path, ziel: &Path, sicherung: &Path) -> Result<()> {
    entfernen(sicherung);
    std::fs::rename(ziel, sicherung).context("Die alte Fassung lässt sich nicht umbenennen")?;
    // Umbenennen klappt im selben Laufwerk; sonst kopieren (nur Dateien).
    let gelegt = std::fs::rename(neu, ziel).or_else(|f| {
        if neu.is_file() {
            std::fs::copy(neu, ziel).map(|_| ())
        } else {
            Err(f)
        }
    });
    if let Err(f) = gelegt {
        entfernen(ziel);
        let _ = std::fs::rename(sicherung, ziel);
        bail!("Die neue Fassung lässt sich nicht hinstellen: {f}");
    }
    ausfuehrbar(ziel)
}

fn entfernen(pfad: &Path) {
    if pfad.is_dir() {
        let _ = std::fs::remove_dir_all(pfad);
    } else {
        let _ = std::fs::remove_file(pfad);
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Marke {
    ziel: PathBuf,
    sicherung: PathBuf,
    versuche: u32,
}

fn marke_schreiben(daten: &Path, ziel: &Path, sicherung: &Path) -> Result<()> {
    let marke = Marke {
        ziel: ziel.to_path_buf(),
        sicherung: sicherung.to_path_buf(),
        versuche: 0,
    };
    crate::speicher::atomar(&daten.join(MARKE), &serde_json::to_string(&marke)?)?;
    Ok(())
}

/// Gehört die Marke zu dieser Installation? Wer den Datenordner beschreiben
/// kann, soll damit keinen fremden Pfad starten oder löschen lassen.
fn passt(marke: &Marke, eigen: &Path) -> bool {
    marke.ziel == eigen && marke.sicherung == sicherung_von(&marke.ziel)
}

/// Beim Start: hat die neue Fassung ihren Start schon einmal **nicht**
/// bewiesen? Der erste Start nach dem Tausch zählt eins und läuft weiter;
/// steht die Marke beim nächsten Start noch, kommt die alte Fassung zurück.
/// `Some(programm)` ist dann zu starten.
pub fn rueckfall(daten: &Path, aufstellung: &Aufstellung) -> Option<PathBuf> {
    let pfad = daten.join(MARKE);
    let mut marke: Marke = serde_json::from_str(&std::fs::read_to_string(&pfad).ok()?).ok()?;
    if !passt(&marke, &aufstellung.ziel) {
        let _ = std::fs::remove_file(&pfad);
        return None;
    }
    if marke.versuche == 0 {
        marke.versuche = 1;
        if let Ok(text) = serde_json::to_string(&marke) {
            let _ = crate::speicher::atomar(&pfad, &text);
        }
        return None;
    }
    let _ = std::fs::remove_file(&pfad);
    if !marke.sicherung.exists() {
        return None;
    }
    entfernen(&marke.ziel);
    std::fs::rename(&marke.sicherung, &marke.ziel).ok()?;
    protokoll!("update: neue Fassung kam nicht hoch, zurück auf die alte");
    Some(aufstellung.programm())
}

/// Die neue Fassung läuft: Marke, Sicherung und geladene Pakete weg.
pub fn bestaetigen(daten: &Path, aufstellung: &Aufstellung) {
    let _ = std::fs::remove_dir_all(daten.join("Updates"));
    let pfad = daten.join(MARKE);
    let Ok(text) = std::fs::read_to_string(&pfad) else {
        return;
    };
    if let Ok(marke) = serde_json::from_str::<Marke>(&text) {
        if passt(&marke, &aufstellung.ziel) {
            entfernen(&marke.sicherung);
            protokoll!("update: neue Fassung {LAUFEND} läuft");
        }
    }
    let _ = std::fs::remove_file(&pfad);
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Versuch {
    fassung: String,
    versuche: u32,
}

/// Wie oft hat die Automatik diese Fassung schon eingespielt?
pub fn versuche(daten: &Path, fassung: Fassung) -> u32 {
    std::fs::read_to_string(daten.join(VERSUCHE))
        .ok()
        .and_then(|t| serde_json::from_str::<Versuch>(&t).ok())
        .filter(|v| v.fassung == fassung.to_string())
        .map_or(0, |v| v.versuche)
}

/// Einen Versuch zählen — **vor** dem Tausch, damit auch ein Absturz zählt.
pub fn versuch_zaehlen(daten: &Path, fassung: Fassung) -> Result<()> {
    let v = Versuch {
        fassung: fassung.to_string(),
        versuche: versuche(daten, fassung) + 1,
    };
    crate::speicher::atomar(&daten.join(VERSUCHE), &serde_json::to_string(&v)?)?;
    Ok(())
}

/// Die neue Fassung starten und diese beenden. Die neue wartet mit
/// `--nach-update`, bis diese hier weg ist; `versteckt` startet sie ohne
/// Fenster, wie diese gerade läuft.
pub fn neu_starten(ergebnis: &Ergebnis, versteckt: bool) -> Result<()> {
    let mut argumente = vec![NACH_UPDATE];
    if versteckt {
        argumente.push(VERSTECKT);
    }
    match ergebnis {
        Ergebnis::Getauscht { programm } => {
            std::process::Command::new(programm)
                .args(&argumente)
                .spawn()
                .context("Die neue Fassung startet nicht")?;
        }
        Ergebnis::Installer { paket, programm } => {
            system::msi_und_neustart(paket, programm, &argumente)?
        }
    }
    protokoll!("update: Neustart");
    std::process::exit(0)
}

/// `--nach-update`: warten, bis die alte Fassung beendet ist (höchstens 20 s),
/// sonst holte sie dieser Start nur nach vorn und endete.
pub fn auf_alte_warten() {
    let ende = Instant::now() + Duration::from_secs(20);
    while Instant::now() < ende && crate::einzeln::senden("ping") {
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ordner(name: &str) -> PathBuf {
        let o = std::env::temp_dir().join(format!(
            "tonfeder-update-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&o);
        std::fs::create_dir_all(&o).unwrap();
        o
    }

    fn sha(bytes: &[u8]) -> String {
        hex(&Sha256::digest(bytes))
    }

    /// Ein kleiner Server, der wie GitHub antwortet.
    fn github(paket: &'static [u8], summen: String) -> (String, std::thread::JoinHandle<()>) {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let basis = format!("http://{}", server.server_addr().to_ip().unwrap());
        let ort = format!("{basis}/releases/tag/v9.9.9");
        let faden = std::thread::spawn(move || {
            for _ in 0..4 {
                let Ok(Some(r)) = server.recv_timeout(Duration::from_secs(5)) else {
                    return;
                };
                let url = r.url().to_string();
                let antwort = if url.ends_with("/releases/latest") {
                    tiny_http::Response::from_data(Vec::new())
                        .with_status_code(302)
                        .with_header(
                            tiny_http::Header::from_bytes("Location", ort.as_bytes()).unwrap(),
                        )
                } else if url.ends_with("/SHA256SUMS") {
                    tiny_http::Response::from_data(summen.clone().into_bytes())
                } else if url.ends_with(".AppImage") {
                    tiny_http::Response::from_data(paket.to_vec())
                } else {
                    tiny_http::Response::from_data(Vec::new()).with_status_code(404)
                };
                let _ = r.respond(antwort);
            }
        });
        (basis, faden)
    }

    #[test]
    fn fragt_und_laedt_mit_pruefsumme() {
        const PAKET: &[u8] = b"#!/bin/sh\nexit 0\n";
        let summen = format!("{}  Tonfeder-9.9.9-x86_64.AppImage\n", sha(PAKET));
        let (basis, faden) = github(PAKET, summen);
        let o = ordner("laden");
        let aufstellung = Aufstellung {
            art: Art::AppImage,
            ziel: o.join("Tonfeder.AppImage"),
            programm: o.join("Tonfeder.AppImage"),
            schreibbar: true,
        };
        let angebot = angebot_holen(&basis, &aufstellung).unwrap();
        let Angebot::Bereit {
            fassung,
            paket,
            sha256,
        } = angebot
        else {
            panic!("kein Angebot: {angebot:?}");
        };
        assert_eq!(fassung, Fassung(9, 9, 9));
        let mut anteile = Vec::new();
        let pfad = laden(
            &basis,
            fassung,
            &paket,
            &sha256,
            &o.join("Updates"),
            &mut |a| anteile.push(a),
        )
        .unwrap();
        assert_eq!(std::fs::read(&pfad).unwrap(), PAKET);
        assert_eq!(anteile.last(), Some(&1.0));
        // Liegt schon richtig da: kein zweiter Abruf nötig.
        laden(
            &basis,
            fassung,
            &paket,
            &sha256,
            &o.join("Updates"),
            &mut |_| {},
        )
        .unwrap();
        // Falsche Prüfsumme: nichts bleibt liegen.
        let falsch = "0".repeat(64);
        assert!(laden(
            &basis,
            fassung,
            &paket,
            &falsch,
            &o.join("Falsch"),
            &mut |_| {}
        )
        .is_err());
        assert!(!o.join("Falsch").join(&paket).exists());
        drop(faden);
    }

    #[test]
    fn tauscht_mit_sicherung_und_rueckfall() {
        let o = ordner("tausch");
        let daten = o.join("daten");
        std::fs::create_dir_all(&daten).unwrap();
        let ziel = o.join("Tonfeder.AppImage");
        std::fs::write(&ziel, b"alt").unwrap();
        let paket = o.join("paket");
        std::fs::write(&paket, b"neu").unwrap();
        let aufstellung = Aufstellung {
            art: Art::AppImage,
            ziel: ziel.clone(),
            programm: ziel.clone(),
            schreibbar: true,
        };
        // Selbsttest scheitert: nichts getauscht.
        assert!(einspielen(&aufstellung, &paket, &o.join("arbeit"), &daten, &|_| false).is_err());
        assert_eq!(std::fs::read(&ziel).unwrap(), b"alt");

        let ergebnis =
            einspielen(&aufstellung, &paket, &o.join("arbeit"), &daten, &|_| true).unwrap();
        assert_eq!(
            ergebnis,
            Ergebnis::Getauscht {
                programm: ziel.clone()
            }
        );
        assert_eq!(std::fs::read(&ziel).unwrap(), b"neu");
        assert_eq!(std::fs::read(sicherung_von(&ziel)).unwrap(), b"alt");

        // Erster Start zählt, zweiter ohne Bestätigung holt die alte zurück.
        assert_eq!(rueckfall(&daten, &aufstellung), None);
        assert_eq!(rueckfall(&daten, &aufstellung), Some(ziel.clone()));
        assert_eq!(std::fs::read(&ziel).unwrap(), b"alt");

        // Noch einmal tauschen und bestätigen: Sicherung und Marke weg.
        einspielen(&aufstellung, &paket, &o.join("arbeit"), &daten, &|_| true).unwrap();
        assert_eq!(rueckfall(&daten, &aufstellung), None);
        bestaetigen(&daten, &aufstellung);
        assert!(!sicherung_von(&ziel).exists());
        assert_eq!(rueckfall(&daten, &aufstellung), None);
        assert_eq!(std::fs::read(&ziel).unwrap(), b"neu");
    }

    #[test]
    fn fremde_marke_wird_nicht_befolgt() {
        let o = ordner("marke");
        let ziel = o.join("Tonfeder.AppImage");
        std::fs::write(&ziel, b"ich").unwrap();
        let fremd = o.join("anderes");
        std::fs::write(&fremd, b"x").unwrap();
        marke_schreiben(&o, &fremd, &sicherung_von(&fremd)).unwrap();
        let aufstellung = Aufstellung {
            art: Art::AppImage,
            ziel: ziel.clone(),
            programm: ziel.clone(),
            schreibbar: true,
        };
        assert_eq!(rueckfall(&o, &aufstellung), None);
        assert!(fremd.exists() && ziel.exists());
        assert!(!o.join(MARKE).exists());
    }

    #[test]
    fn versuche_zaehlen_je_fassung() {
        let o = ordner("versuche");
        let v = Fassung(0, 6, 0);
        assert_eq!(versuche(&o, v), 0);
        versuch_zaehlen(&o, v).unwrap();
        versuch_zaehlen(&o, v).unwrap();
        assert_eq!(versuche(&o, v), 2);
        assert_eq!(versuche(&o, Fassung(0, 7, 0)), 0);
    }

    /// Ende zu Ende mit einer echten App (macOS): `TONFEDER_E2E_APP=build/Tonfeder.app
    /// cargo test -p tonfeder-kern -- --ignored echtes_dmg`. Packt die App in
    /// ein DMG, bietet es als 9.9.9 an und tauscht eine Kopie im Temp-Ordner.
    #[test]
    #[ignore]
    fn echtes_dmg_einspielen() {
        let Some(app) = std::env::var_os("TONFEDER_E2E_APP").map(PathBuf::from) else {
            return;
        };
        let o = ordner("e2e");
        let quelle = o.join("quelle");
        std::fs::create_dir_all(&quelle).unwrap();
        let status = std::process::Command::new("ditto")
            .arg(&app)
            .arg(quelle.join("Tonfeder.app"))
            .status()
            .unwrap();
        assert!(status.success());
        let dmg = o.join("Tonfeder.dmg");
        let status = std::process::Command::new("hdiutil")
            .args([
                "create",
                "-quiet",
                "-fs",
                "HFS+",
                "-format",
                "UDZO",
                "-srcfolder",
            ])
            .arg(&quelle)
            .arg(&dmg)
            .status()
            .unwrap();
        assert!(status.success());
        let bytes: &'static [u8] = Box::leak(std::fs::read(&dmg).unwrap().into_boxed_slice());
        let summen = format!("{}  Tonfeder-9.9.9-macOS-arm64.dmg\n", sha(bytes));

        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let basis = format!("http://{}", server.server_addr().to_ip().unwrap());
        let ort = format!("{basis}/releases/tag/v9.9.9");
        std::thread::spawn(move || {
            while let Ok(Some(r)) = server.recv_timeout(Duration::from_secs(30)) {
                let url = r.url().to_string();
                let antwort = if url.ends_with("/releases/latest") {
                    tiny_http::Response::from_data(Vec::new())
                        .with_status_code(302)
                        .with_header(
                            tiny_http::Header::from_bytes("Location", ort.as_bytes()).unwrap(),
                        )
                } else if url.ends_with("/SHA256SUMS") {
                    tiny_http::Response::from_data(summen.clone().into_bytes())
                } else if url.ends_with(".dmg") {
                    tiny_http::Response::from_data(bytes.to_vec())
                } else {
                    tiny_http::Response::from_data(Vec::new()).with_status_code(404)
                };
                let _ = r.respond(antwort);
            }
        });

        // Die „installierte“ Fassung: eine Kopie mit einer Markierung darin.
        let installiert = o.join("Programme").join("Tonfeder.app");
        std::fs::create_dir_all(installiert.parent().unwrap()).unwrap();
        let status = std::process::Command::new("ditto")
            .arg(&app)
            .arg(&installiert)
            .status()
            .unwrap();
        assert!(status.success());
        std::fs::write(installiert.join("Contents").join("alt.txt"), b"alt").unwrap();
        let aufstellung = Aufstellung {
            art: Art::AppBundle,
            ziel: installiert.clone(),
            programm: installiert.join("Contents").join("MacOS").join("Tonfeder"),
            schreibbar: schreibbar(&installiert),
        };
        assert!(aufstellung.schreibbar);
        let Angebot::Bereit {
            fassung,
            paket,
            sha256,
        } = angebot_holen(&basis, &aufstellung).unwrap()
        else {
            panic!("kein Angebot");
        };
        let daten = o.join("daten");
        let datei = laden(
            &basis,
            fassung,
            &paket,
            &sha256,
            &daten.join("Updates"),
            &mut |_| {},
        )
        .unwrap();
        let ergebnis = einspielen(
            &aufstellung,
            &datei,
            &daten.join("Updates").join("arbeit"),
            &daten,
            &selbsttest,
        )
        .unwrap();
        let Ergebnis::Getauscht { programm } = ergebnis else {
            panic!("kein Tausch");
        };
        assert!(programm.starts_with(&installiert));
        assert!(selbsttest(&programm), "getauschtes Programm startet nicht");
        assert!(!installiert.join("Contents").join("alt.txt").exists());
        assert!(sicherung_von(&installiert)
            .join("Contents")
            .join("alt.txt")
            .exists());
        // Kein bewiesener Start: zurück auf die alte Fassung.
        assert_eq!(rueckfall(&daten, &aufstellung), None);
        assert!(rueckfall(&daten, &aufstellung).is_some());
        assert!(installiert.join("Contents").join("alt.txt").exists());
        let _ = std::fs::remove_dir_all(&o);
    }

    #[cfg(unix)]
    #[test]
    fn selbsttest_startet_das_programm() {
        let o = ordner("selbsttest");
        let gut = o.join("gut");
        std::fs::write(&gut, "#!/bin/sh\n[ \"$1\" = --selbsttest ]\n").unwrap();
        ausfuehrbar(&gut).unwrap();
        assert!(selbsttest(&gut));
        let schlecht = o.join("schlecht");
        std::fs::write(&schlecht, "#!/bin/sh\nexit 3\n").unwrap();
        ausfuehrbar(&schlecht).unwrap();
        assert!(!selbsttest(&schlecht));
        assert!(!selbsttest(&o.join("fehlt")));
    }
}

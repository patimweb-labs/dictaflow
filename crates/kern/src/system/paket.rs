//! Pakete auspacken und Programme starten fürs Selbst-Aktualisieren. Ohne neue
//! Abhängigkeiten: macOS hat `hdiutil` und `ditto`, Windows 10/11 bringt
//! `tar.exe` (bsdtar, liest ZIP) und `msiexec` mit.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};

/// Ein Hilfsprogramm ohne Konsolenfenster (Windows); sonst unverändert.
pub fn ohne_fenster(befehl: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        befehl.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = befehl;
}

fn ausfuehren(befehl: &mut Command, was: &str) -> Result<()> {
    ohne_fenster(befehl);
    let status = befehl
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .with_context(|| format!("{was} startet nicht"))?;
    if !status.success() {
        bail!("{was} ist gescheitert ({status})");
    }
    Ok(())
}

/// Eine Datei ausführbar machen (Unix); Windows braucht das nicht.
pub fn ausfuehrbar_machen(pfad: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(pfad, std::fs::Permissions::from_mode(0o755))?;
    }
    #[cfg(not(unix))]
    let _ = pfad;
    Ok(())
}

/// Ein ZIP nach `ziel` entpacken.
pub fn zip_entpacken(zip: &Path, ziel: &Path) -> Result<()> {
    std::fs::create_dir_all(ziel)?;
    #[cfg(target_os = "windows")]
    let tar = std::env::var_os("SystemRoot")
        .map(|w| PathBuf::from(w).join("System32").join("tar.exe"))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("tar"));
    #[cfg(not(target_os = "windows"))]
    let tar = PathBuf::from("tar");
    ausfuehren(
        Command::new(tar).arg("-xf").arg(zip).arg("-C").arg(ziel),
        "Entpacken",
    )
}

/// Das `.app` aus einem DMG nach `arbeit` kopieren (macOS).
pub fn buendel_aus_dmg(dmg: &Path, arbeit: &Path) -> Result<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let platte = arbeit.join("platte");
        std::fs::create_dir_all(&platte)?;
        ausfuehren(
            Command::new("hdiutil")
                .args([
                    "attach",
                    "-nobrowse",
                    "-readonly",
                    "-noautoopen",
                    "-mountpoint",
                ])
                .arg(&platte)
                .arg(dmg),
            "DMG öffnen",
        )?;
        let kopiert = (|| {
            let app = std::fs::read_dir(&platte)?
                .flatten()
                .map(|e| e.path())
                .find(|p| {
                    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("app")) && !p.is_symlink()
                })
                .context("Im DMG liegt keine App")?;
            let ziel = arbeit.join(app.file_name().context("App ohne Namen")?);
            ausfuehren(Command::new("ditto").arg(&app).arg(&ziel), "Kopieren")?;
            Ok(ziel)
        })();
        let _ = Command::new("hdiutil")
            .args(["detach", "-quiet", "-force"])
            .arg(&platte)
            .status();
        kopiert
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (dmg, arbeit);
        bail!("DMG gibt es nur auf dem Mac")
    }
}

/// Windows: wartet im Hintergrund, bis Tonfeder beendet ist, spielt das MSI
/// ohne Rückfrage ein (je Benutzer, keine Adminrechte) und startet Tonfeder
/// wieder — auch wenn `msiexec` scheitert, dann eben die alte Fassung.
pub fn msi_und_neustart(paket: &Path, programm: &Path, argumente: &[&str]) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        let zitat = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', "''"));
        let protokoll = paket.with_extension("log");
        let skript = format!(
            "Wait-Process -Id {pid} -Timeout 60 -ErrorAction SilentlyContinue; \
             Start-Process -FilePath msiexec.exe -Wait -WindowStyle Hidden -ArgumentList @('/i', '\"' + {paket} + '\"', '/qn', '/norestart', '/l*v', '\"' + {log} + '\"'); \
             Start-Process -FilePath {programm} -ArgumentList @({argumente})",
            pid = std::process::id(),
            paket = zitat(paket),
            log = zitat(&protokoll),
            programm = zitat(programm),
            argumente = argumente
                .iter()
                .map(|a| format!("'{}'", a.replace('\'', "''")))
                .collect::<Vec<_>>()
                .join(", "),
        );
        Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
            ])
            .arg(skript)
            .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
            .spawn()
            .context("Das Installationsprogramm startet nicht")?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (paket, programm, argumente);
        bail!("MSI gibt es nur unter Windows")
    }
}

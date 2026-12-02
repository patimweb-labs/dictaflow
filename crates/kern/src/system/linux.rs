//! Linux: Einfügen über wtype/ydotool/xdotool und die Zwischenablage, globale
//! Taste über das Desktop-Portal (GlobalShortcuts). Wayland erlaubt keiner App,
//! fremde Fenster zu steuern; dafür braucht es eins dieser Werkzeuge.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dictaflow_domain::einstellungen::{Einfuegen, Taste};
use dictaflow_domain::ptt::Ereignis;

use super::Zustellung;
use crate::protokoll;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sitzung {
    Wayland,
    X11,
    Unbekannt,
}

fn sitzung() -> Sitzung {
    match std::env::var("XDG_SESSION_TYPE").as_deref() {
        Ok("wayland") => Sitzung::Wayland,
        Ok("x11") => Sitzung::X11,
        _ if std::env::var_os("WAYLAND_DISPLAY").is_some() => Sitzung::Wayland,
        _ if std::env::var_os("DISPLAY").is_some() => Sitzung::X11,
        _ => Sitzung::Unbekannt,
    }
}

/// Läuft die App in einem Flatpak? `FLATPAK_ID` setzt Flatpak, und die
/// Datei `/.flatpak-info` existiert nur im Sandbox.
fn im_flatpak() -> bool {
    std::env::var_os("FLATPAK_ID").is_some() || std::path::Path::new("/.flatpak-info").exists()
}

/// Rein entscheidend: die Programmzeile, mit der ein Host-Werkzeug aufgerufen
/// wird. Im Flatpak läuft es nicht im Sandbox, also kommt `flatpak-spawn --host`
/// davor. Ohne Flatpak wird das Werkzeug direkt aufgerufen.
fn aufruf(name: &str, flatpak: bool) -> Vec<String> {
    if flatpak {
        vec![
            "flatpak-spawn".to_string(),
            "--host".to_string(),
            name.to_string(),
        ]
    } else {
        vec![name.to_string()]
    }
}

/// Baut den Befehl für ein Host-Werkzeug (im Flatpak über `flatpak-spawn --host`).
fn befehl(name: &str) -> Command {
    let zeile = aufruf(name, im_flatpak());
    let mut c = Command::new(&zeile[0]);
    c.args(&zeile[1..]);
    c
}

fn finden(name: &str) -> Option<PathBuf> {
    if im_flatpak() {
        // Im Sandbox liegt das Werkzeug auf dem Host; `command -v` dort fragen.
        let ok = Command::new("flatpak-spawn")
            .args(["--host", "sh", "-c", &format!("command -v {name}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        return ok.then(|| PathBuf::from(name));
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

/// Das Werkzeug, das tippen kann. wtype geht nur unter wlroots/KDE, nicht unter
/// GNOME; ydotool überall (braucht seinen Dienst `ydotoold`).
fn tipper() -> Option<&'static str> {
    match sitzung() {
        Sitzung::Wayland => {
            let gnome = std::env::var("XDG_CURRENT_DESKTOP")
                .map(|d| d.to_lowercase().contains("gnome"))
                .unwrap_or(false);
            let wtype = (!gnome && finden("wtype").is_some()).then_some("wtype");
            wtype.or_else(|| finden("ydotool").is_some().then_some("ydotool"))
        }
        Sitzung::X11 => finden("xdotool").is_some().then_some("xdotool"),
        Sitzung::Unbekannt => None,
    }
}

const TERMINALS: &[&str] = &[
    "terminal",
    "konsole",
    "kitty",
    "alacritty",
    "wezterm",
    "foot",
    "tilix",
    "ghostty",
    "xterm",
    "terminator",
];

/// Fensterklasse des aktiven Fensters, soweit das System sie verrät (X11).
fn aktives_fenster() -> Option<String> {
    finden("xdotool")?;
    let aus = befehl("xdotool")
        .args(["getactivewindow", "getwindowclassname"])
        .output()
        .ok()?;
    aus.status
        .success()
        .then(|| String::from_utf8_lossy(&aus.stdout).trim().to_lowercase())
}

pub fn zustellen(
    text: &str,
    art: Einfuegen,
    enter: bool,
    _ziel: Option<&str>,
    _zurueck: bool,
) -> Zustellung {
    let tippen = match art {
        Einfuegen::Tippen => true,
        Einfuegen::Einfuegen => false,
        Einfuegen::Automatisch => {
            aktives_fenster().is_some_and(|k| TERMINALS.iter().any(|t| k.contains(t)))
        }
    };
    let Some(name) = tipper() else {
        return if super::kopieren(text) {
            Zustellung::Zwischenablage
        } else {
            Zustellung::Fehler("Kein Werkzeug zum Einfügen gefunden — bitte ydotool (Wayland) oder xdotool (X11) installieren.".into())
        };
    };
    let ergebnis = if tippen {
        match tippe(name, text) {
            Ok(()) => Zustellung::Getippt,
            Err(f) => Zustellung::Fehler(f),
        }
    } else {
        einfuegen(name, text)
    };
    if enter && matches!(ergebnis, Zustellung::Getippt | Zustellung::Eingefuegt) {
        std::thread::sleep(Duration::from_millis(120));
        let mut c = befehl(name);
        match name {
            "wtype" => c.args(["-k", "Return"]),
            "ydotool" => c.args(["key", "28:1", "28:0"]),
            _ => c.args(["key", "Return"]),
        };
        let _ = c.status();
    }
    ergebnis
}

fn tippe(name: &str, text: &str) -> Result<(), String> {
    let mut c = befehl(name);
    match name {
        "wtype" => c.args(["--delay", "8", "--"]).arg(text),
        "ydotool" => c.arg("type").arg("--").arg(text),
        _ => c
            .args(["type", "--delay", "8", "--clearmodifiers", "--"])
            .arg(text),
    };
    match c.status() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("{name} endete mit {s} — läuft ydotoold?")),
        Err(f) => Err(format!("{name} startet nicht: {f}")),
    }
}

fn ablage_lesen() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

fn einfuegen(name: &str, text: &str) -> Zustellung {
    let alt = ablage_lesen();
    if !super::kopieren(text) {
        return Zustellung::Fehler("Die Zwischenablage ließ sich nicht beschreiben.".into());
    }
    std::thread::sleep(Duration::from_millis(40));
    let mut c = befehl(name);
    match name {
        "wtype" => c.args(["-M", "ctrl", "-k", "v", "-m", "ctrl"]),
        "ydotool" => c.args(["key", "29:1", "47:1", "47:0", "29:0"]),
        _ => c.args(["key", "--clearmodifiers", "ctrl+v"]),
    };
    if !c.status().map(|s| s.success()).unwrap_or(false) {
        return Zustellung::Zwischenablage;
    }
    if let Some(alt) = alt {
        std::thread::sleep(Duration::from_millis(600));
        // Nur zurücklegen, wenn niemand inzwischen etwas Neues kopiert hat.
        if ablage_lesen().as_deref() == Some(text) {
            let _ = super::kopieren(&alt);
        }
    }
    Zustellung::Eingefuegt
}

pub fn freigabe() -> bool {
    PORTAL_AKTIV.load(Ordering::SeqCst)
}

pub fn freigabe_anfragen() {}

pub fn mikrofon_einstellungen() {
    for p in ["gnome-control-center", "systemsettings", "pavucontrol"] {
        if finden(p).is_some() {
            let mut c = befehl(p);
            if p == "gnome-control-center" {
                c.arg("sound");
            }
            let _ = c.stdin(Stdio::null()).spawn();
            return;
        }
    }
}

/// Verschiebung der Ortszeit gegen UTC in Sekunden (inkl. Sommerzeit).
pub fn ortsversatz() -> i64 {
    let jetzt = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as libc::time_t)
        .unwrap_or(0);
    // SAFETY: `localtime_r` füllt das übergebene `tm` und liest nur `jetzt`.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&jetzt, &mut tm) }.is_null() {
        return 0;
    }
    tm.tm_gmtoff
}

static PORTAL_AKTIV: AtomicBool = AtomicBool::new(false);

pub struct Tasten;

impl Tasten {
    /// Meldet eine Taste beim Desktop-Portal an. Die Taste selbst wählt der
    /// Nutzer im Dialog des Desktops; `taste` gilt nur auf dem Mac.
    pub fn starten(
        _taste: Taste,
        ziel: Sender<Ereignis>,
        wecken: Arc<dyn Fn() + Send + Sync>,
    ) -> Option<Self> {
        std::thread::Builder::new()
            .name("portal-taste".into())
            .spawn(move || portal(ziel, wecken))
            .ok()?;
        Some(Self)
    }

    pub fn unten(&self) -> Option<bool> {
        None
    }
}

fn portal(ziel: Sender<Ereignis>, wecken: Arc<dyn Fn() + Send + Sync>) {
    use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
    use futures_util::StreamExt;
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return;
    };
    let start = Instant::now();
    let ergebnis = rt.block_on(async {
        let gs = GlobalShortcuts::new().await?;
        let sitzung = gs.create_session().await?;
        gs.bind_shortcuts(
            &sitzung,
            &[NewShortcut::new("diktat", "Diktieren (halten)")],
            None,
        )
        .await?;
        let runter = gs.receive_activated().await?.map(|_| true);
        let hoch = gs.receive_deactivated().await?.map(|_| false);
        PORTAL_AKTIV.store(true, Ordering::SeqCst);
        protokoll!("portal: globale Taste angemeldet");
        let mut alles = futures_util::stream::select(runter, hoch);
        while let Some(unten) = alles.next().await {
            let ms = start.elapsed().as_millis() as u64;
            if ziel
                .send(Ereignis::Taste {
                    unten,
                    andere: false,
                    ms,
                })
                .is_err()
            {
                break;
            }
            wecken();
        }
        Ok::<(), ashpd::Error>(())
    });
    PORTAL_AKTIV.store(false, Ordering::SeqCst);
    if let Err(f) = ergebnis {
        protokoll!("portal: keine globale Taste ({f}) — dictaflow --toggle benutzen");
    }
}

pub fn fensterknoepfe(_fenster: &dyn raw_window_handle::HasWindowHandle, _kopf: f64, _einzug: f64) {
}

#[allow(dead_code)]
fn _schreiben(mut w: impl Write) {
    let _ = w.flush();
}

/// Unter Wayland darf keine App fremde Fenster nach vorn holen.
pub fn laufende_apps() -> Vec<(String, String)> {
    Vec::new()
}

pub fn ton(start: bool) {
    let datei = if start {
        "device-added.oga"
    } else {
        "complete.oga"
    };
    let pfad = format!("/usr/share/sounds/freedesktop/stereo/{datei}");
    let Some(name) = ["paplay", "pw-play"]
        .into_iter()
        .find(|n| finden(n).is_some())
    else {
        return;
    };
    let _ = befehl(name)
        .arg(pfad)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Öffnet eine Datei oder einen Ordner mit dem Standardprogramm des Hosts.
pub fn oeffnen(pfad: &std::path::Path) {
    let _ = befehl("xdg-open").arg(pfad).spawn();
}

fn autostart() -> PathBuf {
    let basis = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        });
    basis.join("autostart/dictaflow.desktop")
}

/// Merker für den Autostart-Wunsch im Sandbox. Das Portal schreibt den Autostart
/// auf den Host; der Sandbox bleibt das Ergebnis verborgen, also merkt sich die
/// App den gewählten Zustand selbst.
fn autostart_markierung() -> PathBuf {
    let basis = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        });
    basis.join("dictaflow/autostart")
}

pub fn beim_anmelden() -> bool {
    if im_flatpak() {
        autostart_markierung().exists()
    } else {
        autostart().exists()
    }
}

pub fn beim_anmelden_setzen(an: bool) -> Result<(), String> {
    if !im_flatpak() {
        let pfad = autostart();
        if !an {
            return match std::fs::remove_file(&pfad) {
                Err(f) if f.kind() != std::io::ErrorKind::NotFound => Err(f.to_string()),
                _ => Ok(()),
            };
        }
        let ich = std::env::current_exe().map_err(|f| f.to_string())?;
        if let Some(eltern) = pfad.parent() {
            std::fs::create_dir_all(eltern).map_err(|f| f.to_string())?;
        }
        let inhalt = format!(
            "[Desktop Entry]\nType=Application\nName=DictaFlow\nExec={}\nIcon=com.patimweb.DictaFlow\nX-GNOME-Autostart-enabled=true\n",
            ich.display()
        );
        return std::fs::write(&pfad, inhalt).map_err(|f| f.to_string());
    }

    // Im Flatpak übernimmt das Portal den Autostart; `~/.config/autostart` im
    // Sandbox würde nichts bewirken.
    let markierung = autostart_markierung();
    if !an {
        return match std::fs::remove_file(&markierung) {
            Err(f) if f.kind() != std::io::ErrorKind::NotFound => Err(f.to_string()),
            _ => Ok(()),
        };
    }
    if let Some(eltern) = markierung.parent() {
        std::fs::create_dir_all(eltern).map_err(|f| f.to_string())?;
    }
    std::fs::write(&markierung, b"").map_err(|f| f.to_string())?;
    std::thread::Builder::new()
        .name("autostart-portal".into())
        .spawn(autostart_portal)
        .map_err(|f| f.to_string())?;
    Ok(())
}

/// Fragt das Background-Portal, DictaFlow bei der Anmeldung zu starten. Der
/// Aufruf blockiert, bis das Portal geantwortet hat; er läuft auf eigenem Thread.
fn autostart_portal() {
    use ashpd::desktop::background::Background;
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return;
    };
    let ergebnis = rt.block_on(async {
        Background::request()
            .reason("DictaFlow bei der Anmeldung starten")
            .auto_start(true)
            .send()
            .await?
            .response()?;
        Ok::<(), ashpd::Error>(())
    });
    if let Err(f) = ergebnis {
        protokoll!("autostart: Portal nicht erreichbar ({f})");
    }
}

/// Linux kennt kein Dock-Symbol, das wir steuern.
pub fn im_dock(_zeigen: bool) {}

#[cfg(test)]
mod tests {
    use super::aufruf;

    #[test]
    fn aufruf_nativ_ruft_das_werkzeug_direkt() {
        assert_eq!(aufruf("ydotool", false), vec!["ydotool".to_string()]);
    }

    #[test]
    fn aufruf_im_flatpak_nimmt_flatpak_spawn() {
        assert_eq!(
            aufruf("ydotool", true),
            vec![
                "flatpak-spawn".to_string(),
                "--host".to_string(),
                "ydotool".to_string()
            ]
        );
    }
}

//! Was je nach Betriebssystem anders geht. Die Oberfläche ruft nur diese
//! Funktionen auf; `cfg` steht hier und nirgends sonst.

use dictaflow_domain::einstellungen::{Einfuegen, Taste};
use dictaflow_domain::ptt::Ereignis;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
use mac as plattform;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as plattform;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows as plattform;

mod leiste;
pub use leiste::{Leiste, LeistenBefehl};

/// Was mit dem Text passiert ist — damit die Oberfläche Wahres sagt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Zustellung {
    Eingefuegt,
    Getippt,
    /// Nur in der Zwischenablage: Einfügen ging nicht, der Nutzer muss selbst einfügen.
    Zwischenablage,
    Fehler(String),
}

/// Bringt `text` in die App mit dem Fokus — oder, wenn `ziel` gesetzt ist, in
/// diese App (sie wird kurz nach vorn geholt; mit `zurueck` danach wieder die
/// vorige). Blockiert (Tippen dauert) — nie auf dem Oberflächen-Thread aufrufen.
/// Ein ureq-Agent mit funktionierendem TLS. Unter Windows nutzt ureq
/// `native-tls` (schannel), und ureq 2 setzt den Connector dort nicht selbst:
/// ohne `tls_connector` scheitert jede HTTPS-Anfrage mit „no TLS backend is
/// configured“. macOS und Linux bringen rustls mit.
pub fn http_agent() -> ureq::AgentBuilder {
    let agent = ureq::AgentBuilder::new();
    #[cfg(target_os = "windows")]
    let agent = match native_tls::TlsConnector::new() {
        Ok(tls) => agent.tls_connector(std::sync::Arc::new(tls)),
        Err(fehler) => {
            crate::protokoll::schreiben(&format!("TLS nicht verfügbar: {fehler}"));
            agent
        }
    };
    agent
}

pub fn zustellen(
    text: &str,
    art: Einfuegen,
    enter: bool,
    ziel: Option<&str>,
    zurueck: bool,
) -> Zustellung {
    let text = text.trim();
    if text.is_empty() {
        return Zustellung::Fehler("Kein Text.".into());
    }
    plattform::zustellen(text, art, enter, ziel, zurueck)
}

/// Laufende Apps mit Fenster als (Name, Kennung) — für die feste Ziel-App.
/// Leer, wo das System das nicht hergibt (Linux/Wayland).
pub fn laufende_apps() -> Vec<(String, String)> {
    plattform::laufende_apps()
}

/// Ein kurzer Ton bei Start (`true`) und Stopp einer Aufnahme.
pub fn ton(start: bool) {
    plattform::ton(start)
}

/// Mit verstecktem Fenster verschwindet DictaFlow aus dem Dock und lebt nur in
/// der Menüleiste; beim Zeigen kommt es zurück (nur macOS).
pub fn im_dock(zeigen: bool) {
    plattform::im_dock(zeigen)
}

/// Startet DictaFlow beim Anmelden?
pub fn beim_anmelden() -> bool {
    plattform::beim_anmelden()
}

pub fn beim_anmelden_setzen(an: bool) -> Result<(), String> {
    plattform::beim_anmelden_setzen(an)
}

/// In die Zwischenablage legen (Knopf „Kopieren“).
pub fn kopieren(text: &str) -> bool {
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_text(text.to_string()))
        .is_ok()
}

/// Darf DictaFlow Tasten beobachten und in andere Apps tippen?
pub fn freigabe() -> bool {
    plattform::freigabe()
}

/// Fragt nach der Freigabe bzw. öffnet die passende Systemeinstellung.
pub fn freigabe_anfragen() {
    plattform::freigabe_anfragen()
}

/// Hat DictaFlow die Mikrofonfreigabe des Systems? `None`, wo es keine gibt
/// oder noch nicht gefragt wurde. Nur macOS kennt sie.
pub fn mikrofon_erlaubt() -> Option<bool> {
    #[cfg(target_os = "macos")]
    return mac::mikrofon_erlaubt();
    #[cfg(not(target_os = "macos"))]
    None
}

/// Öffnet die Mikrofon-Einstellungen des Systems.
pub fn mikrofon_einstellungen() {
    plattform::mikrofon_einstellungen()
}

/// Verschiebung der Ortszeit gegen UTC in Sekunden (inkl. Sommerzeit).
pub fn ortsversatz() -> i64 {
    plattform::ortsversatz()
}

/// Öffnet eine Datei oder einen Ordner mit dem Standardprogramm.
pub fn oeffnen(pfad: &std::path::Path) {
    #[cfg(target_os = "windows")]
    {
        // `start` mit leerem Titel; das Ziel kommt als eigenes Argument, damit
        // Pfade mit Leerzeichen erhalten bleiben.
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(pfad)
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(pfad).spawn();
    }
    #[cfg(target_os = "linux")]
    {
        // Im Flatpak läuft `xdg-open` über `flatpak-spawn --host`.
        plattform::oeffnen(pfad);
    }
}

/// Startet die App neu (nach einer neuen Freigabe nötig).
pub fn neu_starten() -> ! {
    if let Ok(ich) = std::env::current_exe() {
        let _ = std::process::Command::new(ich)
            .args(std::env::args().skip(1))
            .spawn();
    }
    std::process::exit(0)
}

/// Die globale Push-to-Talk-Taste. Ereignisse kommen über den Kanal; `wecken`
/// sorgt dafür, dass die Oberfläche sie sofort abholt.
pub struct Tasten {
    innen: plattform::Tasten,
}

impl Tasten {
    pub fn starten(
        taste: Taste,
        ziel: std::sync::mpsc::Sender<Ereignis>,
        wecken: std::sync::Arc<dyn Fn() + Send + Sync>,
    ) -> Option<Self> {
        plattform::Tasten::starten(taste, ziel, wecken).map(|innen| Self { innen })
    }

    /// Ist die Taste laut System gerade unten? `None`: lässt sich nicht sagen.
    pub fn unten(&self) -> Option<bool> {
        self.innen.unten()
    }
}

/// Wartet auf die nächste Taste oder Maustaste (Einstellung „Taste aufnehmen“).
/// Esc meldet `None`. `None` als Rückgabe: die Plattform kann das nicht
/// (Linux: die Taste vergibt der Desktop).
pub struct Lauscher {
    #[cfg(target_os = "macos")]
    _innen: mac::Lauscher,
    #[cfg(target_os = "windows")]
    _innen: windows::Lauscher,
}

impl Lauscher {
    #[cfg(target_os = "macos")]
    pub fn starten(
        ziel: std::sync::mpsc::Sender<Option<Taste>>,
        wecken: std::sync::Arc<dyn Fn() + Send + Sync>,
    ) -> Option<Self> {
        mac::Lauscher::starten(ziel, wecken).map(|_innen| Self { _innen })
    }

    #[cfg(target_os = "windows")]
    pub fn starten(
        ziel: std::sync::mpsc::Sender<Option<Taste>>,
        wecken: std::sync::Arc<dyn Fn() + Send + Sync>,
    ) -> Option<Self> {
        windows::Lauscher::starten(ziel, wecken).map(|_innen| Self { _innen })
    }

    #[cfg(target_os = "linux")]
    pub fn starten(
        _ziel: std::sync::mpsc::Sender<Option<Taste>>,
        _wecken: std::sync::Arc<dyn Fn() + Send + Sync>,
    ) -> Option<Self> {
        None
    }
}

/// Fensterknöpfe auf die Mittellinie des Kopfes setzen (nur macOS, sonst nichts).
pub fn fensterknoepfe(fenster: &dyn raw_window_handle::HasWindowHandle, kopf: f64, einzug: f64) {
    plattform::fensterknoepfe(fenster, kopf, einzug)
}

/// Farben der Anzeige als sRGB 0…1 (die Oberfläche reicht sie aus den Tokens herein).
#[derive(Debug, Clone, Copy)]
pub struct AnzeigeFarben {
    pub flaeche: [f32; 4],
    pub rand: [f32; 4],
    pub titel: [f32; 4],
    pub text: [f32; 4],
    pub leer: [f32; 4],
    pub akzent: [f32; 4],
    pub warnung: [f32; 4],
}

/// Die kleine Anzeige beim Diktieren in andere Apps, als natives,
/// nicht aktivierendes Fenster. `None`: die Plattform hat keine — die
/// Oberfläche zeichnet dann selbst eine.
pub struct Anzeige {
    #[cfg(target_os = "macos")]
    innen: mac::Anzeige,
}

impl Anzeige {
    #[cfg(target_os = "macos")]
    pub fn neu() -> Option<Self> {
        mac::Anzeige::neu().map(|innen| Self { innen })
    }

    #[cfg(not(target_os = "macos"))]
    pub fn neu() -> Option<Self> {
        None
    }

    #[allow(unused_variables)]
    pub fn zeigen(
        &mut self,
        titel: &str,
        text: &str,
        leer: bool,
        erkennt: bool,
        puls: f32,
        f: &AnzeigeFarben,
    ) {
        #[cfg(target_os = "macos")]
        self.innen.zeigen(titel, text, leer, erkennt, puls, f);
    }

    pub fn verbergen(&mut self) {
        #[cfg(target_os = "macos")]
        self.innen.verbergen();
    }
}

#[cfg(test)]
mod tests {
    /// Fängt genau den Windows-Fehler „no TLS backend is configured“: ohne
    /// TLS-Connector meldet ureq `UnknownScheme`. Fehlt das Netz, kommt eine
    /// andere Fehlerart, und der Test besteht trotzdem.
    #[test]
    fn https_hat_ein_tls_backend() {
        let agent = super::http_agent()
            .timeout_connect(std::time::Duration::from_secs(10))
            .build();
        if let Err(ureq::Error::Transport(fehler)) = agent.head("https://huggingface.co").call() {
            assert_ne!(
                fehler.kind(),
                ureq::ErrorKind::UnknownScheme,
                "kein TLS-Backend: {fehler}"
            );
        }
    }
}

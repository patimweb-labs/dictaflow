//! Was je nach Betriebssystem anders geht. Die Oberfläche ruft nur diese
//! Funktionen auf; `cfg` steht hier und nirgends sonst.

use dictaflow_domain::einstellungen::{Einfuegen, Taste};
use dictaflow_domain::ptt::Ereignis;

#[cfg(not(target_os = "macos"))]
use cpal::traits::StreamTrait;
use cpal::{FromSample, Sample, SizedSample};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use crate::aufnahme::{Umrechner, TARGET_RATE};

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

/// Der cpal-Host für das Mikrofon (Diktat **und** Gesprächs-Mikrofonspur).
///
/// Unter Linux bevorzugt [`cpal::default_host`] mit dem Feature `pipewire` das
/// PipeWire-Backend — damit liefe das Mikrofon über PipeWire und hieße anders
/// als bisher (ALSA). Deshalb hier ausdrücklich der ALSA-Host; nur der
/// Systemton (`system::linux::systemton_oeffnen`) nutzt PipeWire. Überall
/// sonst ist der Standard-Host richtig (CoreAudio auf macOS, WASAPI unter
/// Windows).
pub fn mikrofon_host() -> cpal::Host {
    #[cfg(target_os = "linux")]
    {
        // ALSA ist in cpal fest eingebaut (kein Feature-Flag, kein Daemon
        // nötig) und war vor dem PipeWire-Feature der Standard-Host.
        match cpal::host_from_id(cpal::HostId::Alsa) {
            Ok(host) => host,
            // Letzter Ausweg, falls ALSA wider Erwarten nicht greift.
            Err(_) => cpal::default_host(),
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        cpal::default_host()
    }
}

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
/// Linux: Stand der globalen Taste beim Desktop-Portal; sonst immer `Aus`.
pub fn portal_stand() -> dictaflow_domain::ptt::PortalStand {
    #[cfg(target_os = "linux")]
    {
        linux::portal_stand()
    }
    #[cfg(not(target_os = "linux"))]
    {
        dictaflow_domain::ptt::PortalStand::Aus
    }
}

/// Linux: DictaFlow läuft über XWayland (X11), wenn es das gibt. Wayland
/// selbst erlaubt keinem Fenster, sich zu verstecken (winit: `set_visible`
/// ist dort leer) und kein minimiertes Fenster zurückzuholen — Schließen in
/// den Infobereich ginge also nicht. `DICTAFLOW_WAYLAND=1` erzwingt Wayland.
pub fn x11_bevorzugen() -> bool {
    cfg!(target_os = "linux")
        && std::env::var_os("DISPLAY").is_some()
        && std::env::var_os("DICTAFLOW_WAYLAND").is_none()
}

/// Lässt sich das Fenster verstecken (Schließen → Infobereich)? Nur unter
/// reinem Wayland nicht; dann wird stattdessen minimiert.
pub fn fenster_versteckbar() -> bool {
    !cfg!(target_os = "linux") || x11_bevorzugen() || std::env::var_os("WAYLAND_DISPLAY").is_none()
}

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

// MARK: Systemton (Loopback) für Gespräche

/// Gemeinsamer Puffer des Systemtons: 16 kHz mono, wie das Mikrofon.
#[derive(Default)]
pub(crate) struct SystemtonPuffer {
    pub proben: Vec<f32>,
    pub umrechner: Option<Umrechner>,
    pub fehler: Option<String>,
    pub beendet: bool,
}

/// Mischt `daten` auf Mono, filtert NaN/Inf, rechnet auf 16 kHz um und hängt
/// unter der Sperre an `p` an. Genutzt von den Audio-Callbacks der Plattform.
pub(crate) fn systemton_anhaengen<T>(daten: &[T], p: &Arc<Mutex<SystemtonPuffer>>, kanaele: usize)
where
    T: Sample + SizedSample,
    f32: FromSample<T>,
{
    let mono: Vec<f32> = daten
        .chunks(kanaele.max(1))
        .map(|f| {
            let v = f.iter().map(|&s| f32::from_sample(s)).sum::<f32>() / f.len() as f32;
            if v.is_finite() {
                v
            } else {
                0.0
            }
        })
        .collect();
    let Ok(mut g) = p.lock() else { return };
    if g.beendet {
        return;
    }
    let Some(neu) = g.umrechner.as_mut().map(|u| u.verarbeiten(&mono)) else {
        return;
    };
    g.proben.extend(neu);
}

/// Warum der Systemton nicht verfügbar ist; `None` heißt: verfügbar. Auf dem
/// Mac braucht er macOS 14.2 (Core-Audio-Prozess-Taps); davor meldet die
/// Schnittstelle das ehrlich.
pub fn systemton_hinweis() -> Option<&'static str> {
    plattform::systemton_hinweis()
}

/// Ein laufender Systemton-Strom — auf Windows/Linux ein cpal-Strom, auf dem
/// Mac ein Core-Audio-Prozess-Tap. Beide kennen nur „anhalten“.
pub(crate) enum SystemtonStrom {
    #[cfg(not(target_os = "macos"))]
    Cpal(cpal::Stream),
    #[cfg(target_os = "macos")]
    Mac(mac::ProzessTap),
}

impl SystemtonStrom {
    fn anhalten(&self) {
        match self {
            #[cfg(not(target_os = "macos"))]
            SystemtonStrom::Cpal(s) => {
                let _ = s.pause();
            }
            #[cfg(target_os = "macos")]
            SystemtonStrom::Mac(p) => p.anhalten(),
        }
    }
}

/// Eine laufende Aufnahme des Systemtons (das, was der Rechner abspielt).
/// Gleiche Schnittstelle wie [`crate::aufnahme::Aufnahme`]: das Gerät wird in
/// einem eigenen Thread geöffnet, Proben sind sofort unter einer Sperre da.
pub struct Systemton {
    geteilt: Arc<Mutex<SystemtonPuffer>>,
    stopp: Sender<()>,
}

impl Systemton {
    /// Startet den Systemton-Mitschnitt und kehrt sofort zurück. Fehler (etwa
    /// „Systemton auf dem Mac folgt“) meldet [`Systemton::fehler`] kurz später.
    pub fn starten() -> Result<Systemton, String> {
        let geteilt = Arc::new(Mutex::new(SystemtonPuffer {
            proben: Vec::with_capacity(TARGET_RATE as usize * 60),
            umrechner: None,
            fehler: None,
            beendet: false,
        }));
        let (stopp, warten) = std::sync::mpsc::channel::<()>();
        let g = Arc::clone(&geteilt);
        std::thread::Builder::new()
            .name("systemton".into())
            .spawn(move || match plattform::systemton_oeffnen(&g) {
                Ok(strom) => {
                    let _ = warten.recv();
                    strom.anhalten();
                    drop(strom);
                }
                Err(f) => {
                    crate::protokoll!("systemton: {f}");
                    if let Ok(mut x) = g.lock() {
                        x.fehler = Some(f);
                    }
                }
            })
            .map_err(|e| format!("Systemton-Thread startet nicht: {e}"))?;
        Ok(Systemton { geteilt, stopp })
    }

    /// Ließ sich der Systemton nicht öffnen? Einmalig abholen.
    pub fn fehler(&self) -> Option<String> {
        self.geteilt.lock().ok().and_then(|mut g| g.fehler.take())
    }

    /// Anzahl der 16-kHz-Proben bisher.
    pub fn anzahl(&self) -> usize {
        self.geteilt.lock().map(|g| g.proben.len()).unwrap_or(0)
    }

    pub fn sekunden(&self) -> f64 {
        self.anzahl() as f64 / TARGET_RATE as f64
    }

    /// Ab `index` bis jetzt.
    pub fn stueck(&self, index: usize) -> Vec<f32> {
        self.geteilt
            .lock()
            .map(|g| {
                g.proben
                    .get(index..)
                    .map(<[f32]>::to_vec)
                    .unwrap_or_default()
            })
            .unwrap_or_default()
    }

    /// Beendet die Aufnahme und gibt alles als 16 kHz mono zurück.
    pub fn beenden(self) -> Vec<f32> {
        let _ = self.stopp.send(());
        let Ok(mut g) = self.geteilt.lock() else {
            return Vec::new();
        };
        g.beendet = true;
        let rest = g
            .umrechner
            .as_mut()
            .map(Umrechner::abschliessen)
            .unwrap_or_default();
        g.proben.extend(rest);
        std::mem::take(&mut g.proben)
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

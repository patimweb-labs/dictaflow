//! Mikrofon → 16-kHz-Mono-`f32`, das Einzige, was die Modelle annehmen.
//!
//! Der Audio-Thread mischt auf Mono, filtert NaN/Inf, rechnet im Strom auf
//! 16 kHz um und hängt unter einer Sperre an. So ist die Aufnahme beim Stoppen
//! sofort fertig — auch nach 20 Minuten — und das Live-Transkript kann jederzeit
//! ein Stück herausnehmen.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SizedSample};

use crate::aec::Echounterdruecker;
use crate::protokoll;
use crate::system::{mikrofon_host, Systemton};

pub const TARGET_RATE: u32 = 16_000;
/// Längste Aufnahme. 20 Minuten sind ~77 MB `f32` — genug für jedes Diktat.
pub const MAX_SEKUNDEN: usize = 20 * 60;
const GRENZE: usize = TARGET_RATE as usize * MAX_SEKUNDEN;

/// Warum eine Aufnahme von selbst aufgehört hat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unterbrechung {
    GeraetWeg,
    ZuLang,
}

impl Unterbrechung {
    pub fn text(&self) -> &'static str {
        match self {
            Unterbrechung::GeraetWeg => {
                "Das Mikrofon hat sich während der Aufnahme geändert. Die Aufnahme bis hierhin wurde übernommen."
            }
            Unterbrechung::ZuLang => "Aufnahme nach 20 Minuten beendet.",
        }
    }
}

struct Geteilt {
    proben: Vec<f32>,
    umrechner: Option<Umrechner>,
    unterbrechung: Option<Unterbrechung>,
    /// Das Mikrofon ließ sich nicht öffnen (einmalig abzuholen).
    fehler: Option<String>,
    /// Nach dem Beenden kommen späte Puffer nicht mehr hinein.
    beendet: bool,
    /// Das gewählte Mikrofon fehlte; aufgenommen wird mit diesem (einmalig abzuholen).
    ersatz: Option<String>,
    /// Zeitanker der Mikrofon-Probe 0 (16-kHz-Zählung), gesetzt beim ersten
    /// Callback mit Daten.
    start: Option<Instant>,
    /// Echounterdrückung, wenn ein Systemton als Referenz läuft.
    aec: Option<Echounterdruecker>,
    /// Das bereinigte Mikrofon (16 kHz mono) — was erkannt wird.
    sauber: Vec<f32>,
    /// Wie viele `proben` schon durch die Echounterdrückung gelaufen sind.
    mikro_bereinigt: usize,
    /// Wie viele Systemton-Proben schon als Referenz verbraucht sind.
    system_gelesen: usize,
}

/// Eine laufende Aufnahme. Das Mikrofon wird in einem eigenen Thread geöffnet
/// und geschlossen: CoreAudio braucht dafür je nach Gerät 0,1–1 s
/// (Bluetooth-Headsets länger), und die Oberfläche soll darauf nie warten.
pub struct Aufnahme {
    geteilt: Arc<Mutex<Geteilt>>,
    stopp: std::sync::mpsc::Sender<()>,
    /// Der Systemton als Referenz für die Echounterdrückung (falls aktiv).
    system: Option<Systemton>,
}

/// Der Anzeigename eines Geräts (cpal 0.18: über die Beschreibung).
fn name(d: &cpal::Device) -> Option<String> {
    d.description().ok().map(|b| b.name().to_string())
}

/// Wie lange auf das gewählte Mikrofon gewartet wird, wenn es gerade fehlt:
/// macOS meldet USB-Geräte beim Umschalten des Ausgangs kurz ab und wieder an
/// (Sennheiser Profile beim Wechsel auf einen USB-DAC, Protokoll 2026-12-03).
const WARTEN_AUF_GERAET: std::time::Duration = std::time::Duration::from_millis(2_000);

/// Die Eingabegeräte, nach Namen sortiert (siehe [`crate::system::mikrofone`]).
pub fn geraete() -> Vec<String> {
    crate::system::mikrofone()
        .into_iter()
        .map(|(n, _)| n)
        .collect()
}

pub fn standardgeraet() -> Option<String> {
    crate::system::mikrofon_standard()
}

impl Aufnahme {
    /// Startet die Aufnahme von `geraet` und kehrt sofort zurück; fehlt das
    /// Gerät (abgezogen), nimmt sie das Standardgerät. Ließ sich das Mikrofon
    /// nicht öffnen, meldet das [`Aufnahme::fehler`] ein paar Millisekunden später.
    ///
    /// Mit `echo` startet zusätzlich ein Systemton als Referenz (eigener Thread,
    /// verzögert den Start nicht) und das Mikrofon läuft durch AEC3. Schlägt der
    /// Systemton fehl, läuft die Aufnahme ohne Echounterdrückung weiter.
    /// `echo_ausgabe` beschränkt die Referenz auf ein Ausgabegerät (`None` =
    /// Standardausgabe) — nur was dort läuft, wird herausgerechnet.
    pub fn starten(geraet: Option<&str>, echo: bool, echo_ausgabe: Option<&str>) -> Result<Self> {
        let geteilt = Arc::new(Mutex::new(Geteilt {
            proben: Vec::with_capacity(TARGET_RATE as usize * 60),
            umrechner: None,
            unterbrechung: None,
            fehler: None,
            beendet: false,
            ersatz: None,
            start: None,
            aec: None,
            sauber: Vec::with_capacity(TARGET_RATE as usize * 60),
            mikro_bereinigt: 0,
            system_gelesen: 0,
        }));

        let system = if echo {
            match Systemton::starten_fuer(echo_ausgabe) {
                Ok(s) => Some(s),
                Err(f) => {
                    protokoll!("aufnahme: Echo-Filter aus, Systemton fehlt: {f}");
                    None
                }
            }
        } else {
            None
        };
        if system.is_some() {
            // AEC3 allokiert viel: auf einem Thread mit großem Stack bauen.
            let aec = std::thread::Builder::new()
                .stack_size(16 * 1024 * 1024)
                .name("aec-neu".into())
                .spawn(|| Echounterdruecker::neu(TARGET_RATE))
                .context("AEC-Thread startet nicht")?
                .join()
                .map_err(|_| anyhow::anyhow!("AEC-Thread brach ab"))?;
            if let Ok(mut g) = geteilt.lock() {
                g.aec = Some(aec);
            }
        }

        let (stopp, warten) = std::sync::mpsc::channel::<()>();
        let g = Arc::clone(&geteilt);
        let geraet = geraet.map(str::to_string);
        std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                // Der Strom lebt nur in diesem Thread (cpal-Ströme sind nicht Send).
                match oeffnen(geraet.as_deref(), &g) {
                    Ok(strom) => {
                        let _ = warten.recv();
                        let _ = strom.pause();
                        drop(strom);
                    }
                    Err(f) => {
                        protokoll!("aufnahme: {f:#}");
                        if let Ok(mut x) = g.lock() {
                            x.fehler = Some(format!("{f:#}"));
                        }
                    }
                }
            })
            .context("Audio-Thread startet nicht")?;
        Ok(Self {
            geteilt,
            stopp,
            system,
        })
    }

    /// Fehlte das gewählte Mikrofon, und mit welchem wird stattdessen
    /// aufgenommen? Einmalig abholen.
    pub fn ersatz(&self) -> Option<String> {
        self.geteilt.lock().ok().and_then(|mut g| g.ersatz.take())
    }

    /// Ließ sich das Mikrofon nicht öffnen? Einmalig abholen.
    pub fn fehler(&self) -> Option<String> {
        self.geteilt.lock().ok().and_then(|mut g| g.fehler.take())
    }

    /// Zeitanker der Mikrofon-Probe 0 (16-kHz-Zählung); `None`, solange noch
    /// kein Puffer eingetroffen ist.
    pub fn start(&self) -> Option<Instant> {
        self.geteilt.lock().ok().and_then(|g| g.start)
    }

    /// Anzahl der 16-kHz-Proben bisher (nach der Echounterdrückung).
    pub fn anzahl(&self) -> usize {
        self.bereinigen();
        self.geteilt.lock().map(|g| g.sauber.len()).unwrap_or(0)
    }

    pub fn sekunden(&self) -> f64 {
        self.anzahl() as f64 / TARGET_RATE as f64
    }

    /// Ab `index` bis jetzt — was das Live-Transkript neu erkennt. Das Echo ist
    /// (wenn aktiv) schon herausgerechnet.
    pub fn stueck(&self, index: usize) -> Vec<f32> {
        self.bereinigen();
        self.geteilt
            .lock()
            .map(|g| {
                g.sauber
                    .get(index..)
                    .map(<[f32]>::to_vec)
                    .unwrap_or_default()
            })
            .unwrap_or_default()
    }

    /// Pegel der letzten ~80 ms auf der Skala −62 … −2 dBFS, 0…1. Rechnet auf
    /// dem rohen Mikrofon (`proben`), damit die Anzeige sofort reagiert und
    /// nicht um die 200–500 ms der Echounterdrückung hinterherhinkt.
    pub fn pegel(&self) -> f32 {
        self.bereinigen();
        let Ok(g) = self.geteilt.lock() else {
            return 0.0;
        };
        let n = g.proben.len();
        let ende = &g.proben[n.saturating_sub(1280)..];
        pegel(ende)
    }

    /// Nur exakte Nullen bisher — so sieht eine verweigerte Mikrofonfreigabe aus
    /// (echte Stille rauscht immer ein wenig). Rechnet auf dem rohen Mikrofon:
    /// dort ist die Stille sofort sichtbar, nicht erst nach dem Vorlauf der AEC.
    pub fn stumm(&self) -> bool {
        self.bereinigen();
        self.geteilt
            .lock()
            .map(|g| !g.proben.is_empty() && g.proben.iter().all(|&p| p == 0.0))
            .unwrap_or(false)
    }

    /// Rechnet das Echo aus allem heraus, was neu hereingekommen ist — mit der
    /// Referenz des Systemtons, wenn einer läuft; sonst reicht das Mikrofon
    /// unverändert durch. Läuft unter der Sperre, also auf einem Thread.
    fn bereinigen(&self) {
        let Ok(mut g) = self.geteilt.lock() else {
            return;
        };
        // Sobald beide Ströme einen Zeitanker haben, wird die Zuordnung
        // verankert (Referenz-Probe 0 gegen Mikrofon-Probe 0).
        let mic_t0 = g.start;
        let ref_t0 = self.system.as_ref().and_then(|s| s.start());
        if let (Some(aec), Some(mic_t0), Some(ref_t0)) = (g.aec.as_mut(), mic_t0, ref_t0) {
            aec.verankern(crate::aec::ref_minus_mic(mic_t0, ref_t0, TARGET_RATE));
        }
        let von = g.mikro_bereinigt;
        let mic_neu: Vec<f32> = g.proben[von..].to_vec();
        let sys_neu = self
            .system
            .as_ref()
            .map(|s| s.stueck(g.system_gelesen))
            .unwrap_or_default();
        g.system_gelesen += sys_neu.len();
        if g.aec.is_some() {
            let bereinigt = bereinigen_abschnitt(g.aec.as_mut(), &mic_neu, &sys_neu);
            g.sauber.extend_from_slice(&bereinigt);
        } else {
            g.sauber.extend_from_slice(&mic_neu);
        }
        g.mikro_bereinigt = g.proben.len();
    }

    /// Hat die Aufnahme von selbst aufgehört? Einmalig abholen.
    pub fn unterbrechung(&self) -> Option<Unterbrechung> {
        self.geteilt
            .lock()
            .ok()
            .and_then(|mut g| g.unterbrechung.take())
    }

    /// Beendet die Aufnahme und gibt alles als 16 kHz mono zurück — sofort;
    /// das Schließen des Geräts erledigt der Audio-Thread danach.
    pub fn beenden(self) -> Vec<f32> {
        let _ = self.stopp.send(());
        // Erst das zuletzt eingegangene Mikrofon mit der bisherigen Referenz
        // einspeisen (wie sonst auch) — unten wartet dann nur noch der Rest
        // des Abtastratenwandlers.
        self.bereinigen();
        // Finale Referenz einsammeln, bevor das Mikrofon abgeschlossen wird.
        let sys_rest = match self.system {
            Some(s) => {
                let alle = s.beenden();
                self.geteilt
                    .lock()
                    .ok()
                    .map(|g| {
                        alle.get(g.system_gelesen..)
                            .map(<[f32]>::to_vec)
                            .unwrap_or_default()
                    })
                    .unwrap_or_default()
            }
            None => Vec::new(),
        };
        let Ok(mut g) = self.geteilt.lock() else {
            return Vec::new();
        };
        g.beendet = true;
        let rest = g
            .umrechner
            .as_mut()
            .map(Umrechner::abschliessen)
            .unwrap_or_default();
        let platz = GRENZE.saturating_sub(g.proben.len());
        g.proben.extend(rest.into_iter().take(platz));
        // Letzter Rest (nur der Umrechner): einspeisen, dann mit der letzten
        // Referenz alles noch Wartende durchschieben.
        let mic_neu: Vec<f32> = g.proben[g.mikro_bereinigt..].to_vec();
        if let Some(aec) = g.aec.as_mut() {
            let mut bereinigt = aec.stroeme(&mic_neu, &[]);
            bereinigt.extend(aec.abschliessen(&sys_rest));
            g.sauber.extend_from_slice(&bereinigt);
        } else {
            g.sauber.extend_from_slice(&mic_neu);
        }
        g.mikro_bereinigt = g.proben.len();
        let platz = GRENZE.saturating_sub(g.sauber.len());
        g.sauber.truncate(platz);
        std::mem::take(&mut g.sauber)
    }
}

/// Rechnet das Echo aus `mic` mit der Referenz `referenz` heraus. `None` (kein
/// AEC) reicht `mic` unverändert durch. Bei fehlender Referenz wartet das
/// Mikrofon und `stroeme` gibt ggf. weniger zurück als hineingeht; den
/// wartenden Rest schiebt [`Echounterdruecker::abschliessen`] durch.
fn bereinigen_abschnitt(
    aec: Option<&mut Echounterdruecker>,
    mic: &[f32],
    referenz: &[f32],
) -> Vec<f32> {
    let Some(aec) = aec else {
        return mic.to_vec();
    };
    aec.stroeme(mic, referenz)
}

/// RMS auf die Pegelskala abgebildet: Sprache liegt in der Mitte, oben bleibt
/// Platz für echte Spitzen.
pub fn pegel(proben: &[f32]) -> f32 {
    if proben.is_empty() {
        return 0.0;
    }
    let summe: f32 = proben.iter().map(|v| v * v).sum();
    let rms = (summe / proben.len() as f32).sqrt();
    let db = 20.0 * rms.max(1e-7).log10();
    ((db + 62.0) / 60.0).clamp(0.0, 1.0)
}

/// Sucht ein Eingabegerät nach Namen, immer frisch beim Host.
fn suchen(name: &str) -> Option<cpal::Device> {
    crate::system::mikrofon_suchen(name)
}

/// Wählt das Gerät, baut den Strom und startet ihn (im Audio-Thread). Fehlt
/// das gewählte Gerät, wird kurz gewartet (es kann gerade neu angemeldet
/// werden); erst danach wird das Standardgerät genommen und das gemeldet.
/// Meldet das Gerät beim Öffnen „nicht mehr verfügbar“, wird es einmal frisch
/// gesucht und neu geöffnet.
fn oeffnen(geraet: Option<&str>, geteilt: &Arc<Mutex<Geteilt>>) -> Result<cpal::Stream> {
    match versuchen(geraet, geteilt) {
        Ok(strom) => Ok(strom),
        Err(f) if f.to_string().contains("nicht mehr verfügbar") => {
            protokoll!("aufnahme: {f:#}, öffne neu");
            std::thread::sleep(std::time::Duration::from_millis(500));
            versuchen(geraet, geteilt)
        }
        Err(f) => Err(f),
    }
}

fn versuchen(geraet: Option<&str>, geteilt: &Arc<Mutex<Geteilt>>) -> Result<cpal::Stream> {
    let mut gewaehlt = geraet.and_then(suchen);
    if gewaehlt.is_none() {
        if let Some(gesucht) = geraet {
            let bis = std::time::Instant::now() + WARTEN_AUF_GERAET;
            while gewaehlt.is_none() && std::time::Instant::now() < bis {
                std::thread::sleep(std::time::Duration::from_millis(200));
                gewaehlt = suchen(gesucht);
            }
            if gewaehlt.is_some() {
                protokoll!("aufnahme: {gesucht} war kurz weg, wieder da");
            }
        }
    }
    let ersatz = gewaehlt.is_none() && geraet.is_some();
    let device = match gewaehlt {
        Some(d) => d,
        None => mikrofon_host().default_input_device().context(
            "Kein Mikrofon gefunden. Schließ eins an oder wähle ein anderes Eingabegerät.",
        )?,
    };
    let name = self::name(&device).unwrap_or_else(|| "Mikrofon".into());
    if ersatz {
        if let Some(gesucht) = geraet {
            protokoll!("aufnahme: {gesucht} fehlt, nehme {name}");
        }
        if let Ok(mut g) = geteilt.lock() {
            g.ersatz = Some(name.clone());
        }
    }
    let config = device
        .default_input_config()
        .context("Das Mikrofon meldet kein nutzbares Format.")?;
    let rate = config.sample_rate();
    let kanaele = config.channels() as usize;
    if let Ok(mut g) = geteilt.lock() {
        g.umrechner = Some(Umrechner::neu(rate, TARGET_RATE));
    }
    let strom = strom_bauen(&device, &config, Arc::clone(geteilt), kanaele)?;
    strom
        .play()
        .map_err(|e| anyhow::anyhow!("Das Mikrofon ließ sich nicht starten ({e})."))?;
    protokoll!("aufnahme: {name} mit {rate} Hz, {kanaele} Kanäle");
    Ok(strom)
}

fn strom_bauen(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    geteilt: Arc<Mutex<Geteilt>>,
    kanaele: usize,
) -> Result<cpal::Stream> {
    let fehler_ziel = Arc::clone(&geteilt);
    let bei_fehler = move |f: cpal::Error| {
        protokoll!("aufnahme: Stromfehler {f}");
        // Ein Aussetzer (Xrun) beendet nichts; Gerät weg oder umkonfiguriert schon.
        if matches!(
            f.kind(),
            cpal::ErrorKind::DeviceNotAvailable
                | cpal::ErrorKind::DeviceChanged
                | cpal::ErrorKind::StreamInvalidated
        ) {
            if let Ok(mut g) = fehler_ziel.lock() {
                g.unterbrechung.get_or_insert(Unterbrechung::GeraetWeg);
            }
        }
    };
    let sc: cpal::StreamConfig = (*config).into();
    let rate = config.sample_rate();
    macro_rules! bauen {
        ($t:ty) => {{
            let ziel = Arc::clone(&geteilt);
            device
                .build_input_stream(
                    sc.clone(),
                    move |d: &[$t], _| anhaengen(d, &ziel, kanaele, rate),
                    bei_fehler,
                    None,
                )
                .map_err(|e| {
                    if e.kind() == cpal::ErrorKind::DeviceNotAvailable {
                        anyhow::anyhow!("Das Mikrofon ist nicht mehr verfügbar ({e}).")
                    } else {
                        anyhow::anyhow!("Das Mikrofon ließ sich nicht öffnen ({e}).")
                    }
                })
        }};
    }
    match config.sample_format() {
        cpal::SampleFormat::F32 => bauen!(f32),
        cpal::SampleFormat::I16 => bauen!(i16),
        cpal::SampleFormat::I32 => bauen!(i32),
        cpal::SampleFormat::U16 => bauen!(u16),
        cpal::SampleFormat::I8 => bauen!(i8),
        cpal::SampleFormat::U8 => bauen!(u8),
        f => bail!("Das Audioformat des Mikrofons wird nicht unterstützt ({f:?})."),
    }
}

fn anhaengen<T>(daten: &[T], geteilt: &Arc<Mutex<Geteilt>>, kanaele: usize, rate: u32)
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
    let Ok(mut g) = geteilt.lock() else { return };
    if g.beendet {
        return;
    }
    if g.start.is_none() && !daten.is_empty() {
        // Probe 0 dieses ersten Callbacks liegt `n_roh` Geräte-Proben zurück.
        let n_roh = daten.len() / kanaele.max(1);
        g.start = Some(Instant::now() - Duration::from_secs_f64(n_roh as f64 / rate.max(1) as f64));
    }
    if g.proben.len() >= GRENZE {
        g.unterbrechung.get_or_insert(Unterbrechung::ZuLang);
        return;
    }
    let Some(neu) = g.umrechner.as_mut().map(|u| u.verarbeiten(&mono)) else {
        return;
    };
    let platz = GRENZE - g.proben.len();
    g.proben.extend(neu.into_iter().take(platz));
}

/// Abtastratenwandler im Strom: gefenstertes Sinc mit 64 Stützstellen und
/// Tiefpass beim Verkleinern. Behält zwischen den Stücken so viel Vorlauf,
/// dass die Ränder genau so gerechnet werden wie die Mitte.
pub struct Umrechner {
    schritt: f64,
    grenzfrequenz: f64,
    puffer: Vec<f32>,
    /// Ausgegebene Proben bisher. Die Position der nächsten liegt bei
    /// `ausgegeben * schritt - verworfen` — aus ganzen Zahlen gerechnet, damit
    /// stückweise genau dasselbe herauskommt wie am Stück.
    ausgegeben: u64,
    /// Vorne aus `puffer` entfernte Quellproben.
    verworfen: u64,
    durchreichen: bool,
}

const STUETZEN: isize = 64;
const HALB: isize = STUETZEN / 2;

impl Umrechner {
    pub fn neu(von: u32, nach: u32) -> Self {
        Self {
            schritt: von as f64 / nach as f64,
            grenzfrequenz: (nach as f64 / von as f64).min(1.0),
            puffer: Vec::new(),
            ausgegeben: 0,
            verworfen: 0,
            durchreichen: von == nach || von == 0,
        }
    }

    pub fn verarbeiten(&mut self, eingabe: &[f32]) -> Vec<f32> {
        if self.durchreichen {
            return eingabe.to_vec();
        }
        self.puffer.extend_from_slice(eingabe);
        let mut aus = Vec::with_capacity((eingabe.len() as f64 / self.schritt) as usize + 1);
        while (self.pos() as isize + HALB) < self.puffer.len() as isize {
            aus.push(self.probe(self.pos()));
            self.ausgegeben += 1;
        }
        // Verbrauchtes vorne abschneiden, Vorlauf behalten.
        let weg = (self.pos() as isize - HALB).max(0) as usize;
        if weg > 0 {
            let weg = weg.min(self.puffer.len());
            self.puffer.drain(..weg);
            self.verworfen += weg as u64;
        }
        aus
    }

    /// Rechnet den Rest bis zum Ende aus (Ränder mit Stille).
    pub fn abschliessen(&mut self) -> Vec<f32> {
        if self.durchreichen {
            return Vec::new();
        }
        let mut aus = Vec::new();
        while self.pos() < self.puffer.len() as f64 {
            aus.push(self.probe(self.pos()));
            self.ausgegeben += 1;
        }
        self.puffer.clear();
        self.ausgegeben = 0;
        self.verworfen = 0;
        aus
    }

    fn pos(&self) -> f64 {
        self.ausgegeben as f64 * self.schritt - self.verworfen as f64
    }

    fn probe(&self, mitte: f64) -> f32 {
        let basis = mitte as isize;
        let (mut summe, mut gewicht) = (0.0f64, 0.0f64);
        for k in 0..STUETZEN {
            let i = basis + k - HALB;
            if i < 0 || i >= self.puffer.len() as isize {
                continue;
            }
            let x = mitte - i as f64;
            let fenster =
                0.5 - 0.5 * (2.0 * std::f64::consts::PI * k as f64 / (STUETZEN - 1) as f64).cos();
            let kern = sinc(x * self.grenzfrequenz) * self.grenzfrequenz * fenster;
            summe += self.puffer[i as usize] as f64 * kern;
            gewicht += kern;
        }
        (if gewicht.abs() > 1e-12 {
            summe / gewicht
        } else {
            summe
        }) as f32
    }
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        1.0
    } else {
        let px = std::f64::consts::PI * x;
        px.sin() / px
    }
}

/// Ganze Datei auf einmal umrechnen (Dateien, Tests).
pub fn resample(proben: &[f32], von: u32, nach: u32) -> Vec<f32> {
    let mut u = Umrechner::neu(von, nach);
    let mut aus = u.verarbeiten(proben);
    aus.extend(u.abschliessen());
    aus
}

/// 16-bit-Mono-WAV schreiben.
pub fn write_wav(proben: &[f32], rate: u32, pfad: &std::path::Path) -> Result<()> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(pfad, spec)?;
    for &p in proben {
        w.write_sample((p.clamp(-1.0, 1.0) * 32_767.0) as i16)?;
    }
    w.finalize()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sinus(rate: u32, hz: f32, sek: f32) -> Vec<f32> {
        (0..(rate as f32 * sek) as usize)
            .map(|i| (i as f32 * hz * 2.0 * std::f32::consts::PI / rate as f32).sin() * 0.5)
            .collect()
    }

    #[test]
    fn laenge_stimmt_nach_umrechnung() {
        let aus = resample(&sinus(48_000, 440.0, 1.0), 48_000, 16_000);
        assert!((aus.len() as i64 - 16_000).abs() <= 2, "{}", aus.len());
    }

    #[test]
    fn stueckweise_gleich_wie_am_stueck() {
        let ein = sinus(44_100, 300.0, 0.5);
        let ganz = resample(&ein, 44_100, 16_000);
        let mut u = Umrechner::neu(44_100, 16_000);
        let mut teile = Vec::new();
        for s in ein.chunks(441) {
            teile.extend(u.verarbeiten(s));
        }
        teile.extend(u.abschliessen());
        assert_eq!(ganz.len(), teile.len());
        for (a, b) in ganz.iter().zip(&teile) {
            assert!((a - b).abs() < 1e-5);
        }
    }

    #[test]
    fn gleichanteil_bleibt_erhalten() {
        let aus = resample(&vec![0.25; 4800], 48_000, 16_000);
        for v in &aus[40..aus.len() - 40] {
            assert!((v - 0.25).abs() < 1e-3);
        }
    }

    #[test]
    fn hohe_frequenzen_werden_gedaempft() {
        // 12 kHz liegen über der neuen Nyquist-Grenze von 8 kHz.
        let aus = resample(&sinus(48_000, 12_000.0, 0.2), 48_000, 16_000);
        let rms = (aus.iter().map(|v| v * v).sum::<f32>() / aus.len() as f32).sqrt();
        assert!(rms < 0.05, "{rms}");
    }

    #[test]
    fn pegel_skala() {
        assert_eq!(pegel(&[]), 0.0);
        assert_eq!(pegel(&[0.0; 100]), 0.0);
        assert!(pegel(&[0.5; 100]) > 0.85);
    }

    /// Reproduzierbares Rauschen (xorshift), −1…1.
    struct Rauschen(u32);
    impl Rauschen {
        fn next(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
        }
    }

    fn leistung(v: &[f32]) -> f32 {
        v.iter().map(|x| x * x).sum::<f32>() / v.len().max(1) as f32
    }

    /// AEC3 allokiert viel: auf einem Thread mit großem Stack bauen.
    fn aec_neu() -> Box<Echounterdruecker> {
        std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| Box::new(Echounterdruecker::neu(TARGET_RATE)))
            .unwrap()
            .join()
            .unwrap()
    }

    /// Der Diktat-Pfad ohne Referenz lässt das Mikrofon unverändert durch.
    #[test]
    fn diktat_pfad_ohne_referenz_bleibt_unveraendert() {
        let mic: Vec<f32> = (0..8_000).map(|i| (i as f32 * 0.01).sin() * 0.2).collect();
        // Ohne AEC: exakt identisch.
        assert_eq!(bereinigen_abschnitt(None, &mic, &[]), mic);
        // Mit AEC, aber ohne Referenz: still → durchgeschaltet, nur um die
        // Rahmenlänge verzögert. Ohne Referenz wartet das Mikrofon erst bis
        // WARTEN_MAX; abschliessen schiebt den Rest durch.
        let mut aec = aec_neu();
        let mut aus = bereinigen_abschnitt(Some(&mut aec), &mic, &[]);
        aus.extend(aec.abschliessen(&[]));
        let d = aec.verzoegerung();
        assert_eq!(aus.len(), mic.len());
        assert_eq!(&aus[d..], &mic[..mic.len() - d]);
    }

    /// Der Diktat-Pfad mit synthetischer Referenz senkt das Echo deutlich:
    /// Mikrofon = Echo der Boxen, das VOR der Referenz liegt (wie gemessen),
    /// Referenz = was die Boxen spielen. In Blöcken wie beim Live-Transkript;
    /// gemessen wird die letzte Sekunde.
    #[test]
    fn diktat_pfad_mit_referenz_senkt_das_echo() {
        let mut aec = aec_neu();
        let mut r = Rauschen(1);
        let rate = TARGET_RATE as usize;
        let verz = 480; // 30 ms: Echo liegt VOR der Referenz
        const BLOCK: usize = 1_280; // 80 ms, wie ein Live-Stück

        // Boxen erst fertig aufbauen (30 ms Vorlauf + VORLAUF + Rand), damit
        // das Mikrofon mit `boxen[i + verz]` vorausgreifen kann.
        let mut boxen = vec![0.0f32; rate * 6 + verz + 3_200 + 1_920];
        for b in boxen.iter_mut() {
            *b = 0.3 * r.next();
        }
        let mut mic = Vec::new();
        let mut referenz = Vec::new();
        let (mut roh_end, mut aus_alle) = (Vec::new(), Vec::new());
        for i in 0..rate * 6 {
            let m = 0.5 * boxen[i + verz];
            mic.push(m);
            referenz.push(boxen[i]);
            if mic.len() >= BLOCK {
                let bereinigt = bereinigen_abschnitt(Some(&mut aec), &mic, &referenz);
                aus_alle.extend_from_slice(&bereinigt);
                if i >= rate * 5 {
                    roh_end.extend_from_slice(&mic);
                }
                mic.clear();
                referenz.clear();
            }
        }
        // Letzte Referenz nachliefern und alles Wartende durchschieben.
        aus_alle.extend(aec.abschliessen(&boxen[rate * 6..]));
        assert_eq!(aus_alle.len(), rate * 6);
        // Ausgabe j entspricht Eingabe j: die letzte Sekunde liegt an gleicher Stelle.
        let aus_end = &aus_alle[rate * 5..];
        let erle = 10.0 * (leistung(&roh_end) / leistung(aus_end).max(1e-20)).log10();
        eprintln!("ERLE {erle:.1} dB");
        assert!(erle > 15.0, "ERLE nur {erle:.1} dB");
    }
}

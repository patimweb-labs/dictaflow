//! Echounterdrückung (AEC): rechnet den Systemton aus dem Mikrofon heraus,
//! der über die Boxen zurück ins Mikrofon kommt.
//!
//! Verfahren und Aufbau sind übernommen und angepasst aus dem eigenen Projekt
//! **Crosspoint** (`crates/core/src/aec.rs`, gleiche Lizenz, MIT). Dort läuft
//! der Filter bei 48 kHz in einem Mischer; hier arbeitet er direkt bei 16 kHz
//! mono — der Abtastrate, die die Spracherkennung erwartet. Der Rechner ist
//! [`sonora`], die Übersetzung von WebRTCs `AudioProcessing` nach Rust
//! (BSD-3, reines Rust, keine C-Bibliothek) — dasselbe Verfahren wie PipeWires
//! `module-echo-cancel`.
//!
//! AEC3 rechnet in Rahmen von 10 ms (160 Samples bei 16 kHz). Der
//! [`Echounterdruecker`] sammelt Samples ein und gibt sie einen Rahmen später
//! aus; die Laufzeit Referenz → Mikro muss **nicht** eingestellt werden, AEC3
//! schätzt sie selbst. Spielt nichts (Referenz still), kommt das Mikrofon
//! unverändert durch, nur um dieselbe Zeit verzögert — sonst verbiegt AEC3
//! auch ein Mikrofon ohne Echo.

use sonora::config::EchoCanceller;
use sonora::{AudioProcessing, Config, StreamConfig};

/// Länge eines Rahmens, den AEC3 verarbeitet: 10 ms bei 16 kHz.
const RAHMEN: usize = 160;
/// Was AEC3 selbst an Verzögerung mitbringt (~9 ms bei 16 kHz). Zusammen mit
/// dem Sammler ergibt sich die Ausgabeverzögerung der Brücke.
const AEC3_VERZOEGERUNG: usize = 144;
/// Länge der Brücke (Mikrofon unverändert, nur verzögert).
const BRUECKE_MAX: usize = RAHMEN + AEC3_VERZOEGERUNG;

/// Unter diesem Pegel (Spitze im Rahmen, −80 dBFS) gilt die Referenz als still.
const STILL_SCHWELLE: f32 = 1.0e-4;
/// So viele stille Rahmen am Stück, bis durchgeschaltet wird.
const STILL_RAHMEN: u32 = 20;

/// Echounterdrücker für 16-kHz-Mono.
pub struct Echounterdruecker {
    apm: AudioProcessing,
    /// Sammler für das, was die Boxen spielen (Referenz).
    referenz: [f32; RAHMEN],
    referenz_pos: usize,
    /// Sammler für das Mikrofon.
    mikro: [f32; RAHMEN],
    mikro_pos: usize,
    /// Ergebnis des letzten Rahmens; wird Sample für Sample ausgegeben.
    aus: [f32; RAHMEN],
    aus_pos: usize,
    /// Arbeitspuffer für sonora (die Render-Ausgabe wird nicht gebraucht).
    scratch: [f32; RAHMEN],
    /// Brücke: das Mikrofon unverändert, nur verzögert.
    bruecke: [f32; BRUECKE_MAX],
    bruecke_pos: usize,
    /// So viele Rahmen war die Referenz am Stück still.
    still_seit: u32,
    /// Referenzproben, die schon da sind, deren Mikrofon aber noch nicht.
    warte: std::collections::VecDeque<f32>,
}

/// So weit darf die Referenz dem Mikrofon höchstens vorauslaufen (200 ms);
/// darüber (Uhrdrift, stockendes Mikrofon) fallen die ältesten Proben weg.
const VORLAUF_MAX: usize = 16_000 / 5;

impl Echounterdruecker {
    /// Legt den Rechner an (allokiert) — außerhalb des Audio-Threads aufrufen.
    pub fn neu(abtastrate: u32) -> Echounterdruecker {
        let apm = AudioProcessing::builder()
            .config(Config {
                echo_canceller: Some(EchoCanceller::default()),
                ..Default::default()
            })
            .capture_config(StreamConfig::new(abtastrate, 1))
            .render_config(StreamConfig::new(abtastrate, 1))
            .build();
        let mut e = Echounterdruecker {
            apm,
            referenz: [0.0; RAHMEN],
            referenz_pos: 0,
            mikro: [0.0; RAHMEN],
            mikro_pos: 0,
            aus: [0.0; RAHMEN],
            // Kein Rahmen fertig: die ersten Samples sind Stille.
            aus_pos: RAHMEN,
            scratch: [0.0; RAHMEN],
            bruecke: [0.0; BRUECKE_MAX],
            bruecke_pos: 0,
            still_seit: STILL_RAHMEN,
            warte: std::collections::VecDeque::new(),
        };
        // Die Laufzeit schätzt AEC3 selbst; ein grober Wert genügt als Start.
        let _ = e.apm.set_stream_delay_ms(0);
        e
    }

    /// Samples, um die die Ausgabe später kommt.
    pub fn verzoegerung(&self) -> usize {
        RAHMEN + AEC3_VERZOEGERUNG
    }

    /// Ein Sample: `mic` mit Echo hinein, Referenz `referenz` (was die Boxen
    /// spielen) dazu; heraus kommt das bereinigte Sample, einen Rahmen später.
    #[inline]
    pub fn process(&mut self, mic: f32, referenz: f32) -> f32 {
        // (0) Brücke: das trockene Mikrofon, um die Ausgabeverzögerung später.
        let trocken = self.bruecke[self.bruecke_pos];
        self.bruecke[self.bruecke_pos] = mic;
        self.bruecke_pos += 1;
        if self.bruecke_pos >= BRUECKE_MAX {
            self.bruecke_pos = 0;
        }

        // (1) Referenz einsammeln; ist ein Rahmen voll, lernt AEC3 daran.
        self.referenz[self.referenz_pos] = referenz;
        self.referenz_pos += 1;
        if self.referenz_pos == RAHMEN {
            self.referenz_pos = 0;
            let spitze = self.referenz[..RAHMEN]
                .iter()
                .fold(0.0f32, |a, v| a.max(v.abs()));
            self.still_seit = if spitze < STILL_SCHWELLE {
                (self.still_seit + 1).min(STILL_RAHMEN)
            } else {
                0
            };
            if self.still_seit < STILL_RAHMEN {
                let _ = self
                    .apm
                    .process_render_f32(&[&self.referenz[..RAHMEN]], &mut [&mut self.scratch[..]]);
            }
        }

        // (2) Mikrofon einsammeln; ist ein Rahmen voll, wird er bereinigt.
        self.mikro[self.mikro_pos] = mic;
        self.mikro_pos += 1;
        if self.mikro_pos == RAHMEN {
            self.mikro_pos = 0;
            if self.still_seit < STILL_RAHMEN {
                let _ = self
                    .apm
                    .process_capture_f32(&[&self.mikro[..RAHMEN]], &mut [&mut self.scratch[..]]);
                self.aus[..RAHMEN].copy_from_slice(&self.scratch[..RAHMEN]);
                self.aus_pos = 0;
            } else {
                // Nichts zu rechnen: die Brücke ist die Ausgabe.
                self.aus_pos = RAHMEN;
            }
        }

        // (3) Ausgeben, was vom letzten fertigen Rahmen übrig ist.
        if self.still_seit < STILL_RAHMEN && self.aus_pos < RAHMEN {
            let y = self.aus[self.aus_pos];
            self.aus_pos += 1;
            y
        } else {
            trocken
        }
    }

    /// Zwei Ströme mit getrennten Uhren (Mikrofon und Systemton), die in
    /// ungleich großen Stücken ankommen. Jede Referenzprobe wird genau einmal
    /// und in Reihenfolge benutzt: was über das Mikrofon hinausgeht, wartet
    /// auf das nächste Stück. Fehlt die Referenz noch (Systemton startet
    /// später, kurzes Stocken), zählt sie als still — das Mikrofon wartet nie.
    ///
    /// Vorher wurde je Stück nur die gemeinsame Länge gepaart und der
    /// Überschuss der Referenz verworfen: die Referenz rutschte bei jedem
    /// Stück nach vorn, AEC3 verlor die Verzögerung und ließ das Echo durch.
    pub fn stroeme(&mut self, mic: &[f32], referenz_neu: &[f32]) -> Vec<f32> {
        self.warte.extend(referenz_neu.iter().copied());
        let ueber = self.warte.len().saturating_sub(VORLAUF_MAX + mic.len());
        self.warte.drain(..ueber);
        let mut aus = Vec::with_capacity(mic.len());
        for &m in mic {
            let r = self.warte.pop_front().unwrap_or(0.0);
            aus.push(self.process(m, r));
        }
        aus
    }

    /// Ein ganzer Block: `mic` und `referenz` (gleiche Länge) sampleweise
    /// durchreichen; heraus kommt das bereinigte Mikrofon.
    pub fn process_block(&mut self, mic: &[f32], referenz: &[f32]) -> Vec<f32> {
        let n = mic.len().min(referenz.len());
        let mut aus = Vec::with_capacity(n);
        for i in 0..n {
            aus.push(self.process(mic[i], referenz[i]));
        }
        aus
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// Der Zustand von AEC3 ist groß: auf einem Thread mit großem Stack bauen.
    fn neu() -> Box<Echounterdruecker> {
        std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| Box::new(Echounterdruecker::neu(16_000)))
            .unwrap()
            .join()
            .unwrap()
    }

    /// Mikrofon = Stimme + verzögertes Echo der Referenz; die Referenz ist
    /// Rauschen. AEC3 soll das Echo deutlich senken (Zahl im Test).
    #[test]
    fn reines_echo_wird_stark_gesenkt() {
        let mut aec = neu();
        let mut r = Rauschen(1);
        let rate = 16_000usize;
        let verz = 480; // 30 ms Laufzeit Boxen → Mikrofon
        let mut verlauf = vec![0.0f32; verz];
        let (mut mic, mut aus) = (Vec::new(), Vec::new());
        for i in 0..rate * 6 {
            let boxen = 0.3 * r.next();
            verlauf.push(boxen);
            // Nur das Echo (verzögert, gedämpft) liegt am Mikrofon an.
            let m = 0.5 * verlauf[verlauf.len() - 1 - verz];
            let a = aec.process(m, boxen);
            if i >= rate * 5 {
                mic.push(m);
                aus.push(a);
            }
        }
        let erle = 10.0 * (leistung(&mic) / leistung(&aus).max(1e-20)).log10();
        eprintln!("ERLE {erle:.1} dB");
        assert!(erle > 15.0, "ERLE nur {erle:.1} dB");
    }

    /// Wie im echten Betrieb: Mikrofon und Systemton kommen in ungleich
    /// großen Stücken, der Systemton startet 120 ms später. Mit dem alten
    /// Paaren (Überschuss der Referenz verworfen) blieb hier kaum etwas vom
    /// Echo weg; mit `stroeme` muss es wie bei sauberer Paarung sinken.
    #[test]
    fn ungleiche_stuecke_werden_abgeglichen() {
        let mut aec = neu();
        let mut r = Rauschen(7);
        let rate = 16_000usize;
        let verz = 480;
        let start_ref = 1_920; // 120 ms
        let mut boxen = Vec::new();
        let mut mic = Vec::new();
        let mut verlauf = vec![0.0f32; verz];
        for _ in 0..rate * 8 {
            let b = 0.3 * r.next();
            verlauf.push(b);
            boxen.push(b);
            mic.push(0.5 * verlauf[verlauf.len() - 1 - verz]);
        }
        // Mikrofon in 1 280er-Stücken (80 ms), Referenz abwechselnd in
        // 1 000er- und 1 560er-Stücken (gleiche Rate, andere Taktung), ab 120 ms.
        let mut aus = Vec::new();
        let (mut m_pos, mut r_pos) = (0usize, start_ref);
        let mut erster = true;
        while m_pos < mic.len() {
            let m_bis = (m_pos + 1_280).min(mic.len());
            let referenz: &[f32] = if erster {
                erster = false;
                &[]
            } else {
                let groesse = if (m_pos / 1_280) % 2 == 0 {
                    1_000
                } else {
                    1_560
                };
                let r_bis = (r_pos + groesse).min(boxen.len());
                let stueck = &boxen[r_pos..r_bis];
                r_pos = r_bis;
                stueck
            };
            aus.extend(aec.stroeme(&mic[m_pos..m_bis], referenz));
            m_pos = m_bis;
        }
        let ende = rate * 7;
        let erle = 10.0 * (leistung(&mic[ende..]) / leistung(&aus[ende..]).max(1e-20)).log10();
        eprintln!("ERLE ungleich {erle:.1} dB");
        assert!(erle > 15.0, "ERLE nur {erle:.1} dB");
    }

    /// Ohne Referenz (nichts spielt) geht das Mikrofon unverändert durch.
    #[test]
    fn stille_referenz_laesst_das_mikrofon_durch() {
        let mut aec = neu();
        let mut r = Rauschen(7);
        let verzoegerung = aec.verzoegerung();
        let eingang: Vec<f32> = (0..24_000).map(|_| 0.2 * r.next()).collect();
        let aus: Vec<f32> = eingang.iter().map(|&x| aec.process(x, 0.0)).collect();
        let fehler: f32 = (verzoegerung..eingang.len())
            .map(|n| (aus[n] - eingang[n - verzoegerung]).abs())
            .fold(0.0, f32::max);
        let pegel = eingang.iter().fold(0.0f32, |a, v| a.max(v.abs()));
        assert!(fehler < 0.05 * pegel, "Mikrofon wird verändert ({fehler})");
    }

    /// Beim Doppelsprechen (Stimme + Echo) bleibt die Stimme erhalten.
    #[test]
    fn stimme_bleibt_beim_doppelsprechen_erhalten() {
        let mut aec = neu();
        let mut r = Rauschen(3);
        let rate = 16_000usize;
        let verz = 480;
        let mut verlauf = vec![0.0f32; verz];
        // Erst lernen (nur Systemton) …
        for _ in 0..rate * 4 {
            let boxen = 0.3 * r.next();
            verlauf.push(boxen);
            let m = 0.5 * verlauf[verlauf.len() - 1 - verz];
            aec.process(m, boxen);
        }
        // … dann spricht jemand dazu (ein Ton, kein Rauschen).
        let mut stimme = Vec::new();
        let mut aus = Vec::new();
        for i in 0..rate {
            let boxen = 0.3 * r.next();
            verlauf.push(boxen);
            let t = i as f32 / rate as f32;
            let v = 0.15
                * (2.0 * std::f32::consts::PI * (220.0 + 4.0 * (t * 60.0).sin()) * i as f32
                    / rate as f32)
                    .sin();
            stimme.push(v);
            let m = 0.5 * verlauf[verlauf.len() - 1 - verz] + v;
            aus.push(aec.process(m, boxen));
        }
        let stimme_db = 10.0 * leistung(&stimme).log10();
        let doppel_db = 10.0 * leistung(&aus[aus.len() / 2..]).log10();
        assert!(
            (doppel_db - stimme_db).abs() < 5.0,
            "Stimme kommt nicht durch: {doppel_db:.1} dB statt {stimme_db:.1} dB"
        );
    }
}

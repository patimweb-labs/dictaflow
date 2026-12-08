//! Misst die Echounterdrückung im echten Raum: Mikrofon und Systemton wie in der
//! App, abgeholt alle 16 ms, durch `Echounterdruecker::stroeme`. Während der
//! Messung spielt etwas über die Boxen (z. B. `say`). Gibt nur Zahlen aus.
//!
//! Auf macOS liefert ein Programm aus dem Terminal ohne Mikrofon-/Systemton-
//! Freigabe nur Nullen; deshalb als App mit der Bündel-ID
//! `de.weppelmann.phonondiktat` und der Signatur „DictaFlow“ starten:
//! `open -W --stdout datei EchoMessung.app --args 15 "Mikrofon"`
//!
//! `cargo run --release -p dictaflow-kern --example echo_messung -- [sekunden] [mikrofon]`
use dictaflow_kern::aec::{ref_minus_mic, Echounterdruecker, VORLAUF};
use dictaflow_kern::aufnahme::{Aufnahme, TARGET_RATE};
use dictaflow_kern::system::Systemton;
use std::time::{Duration, Instant};

fn leistung(v: &[f32]) -> f32 {
    v.iter().map(|x| x * x).sum::<f32>() / v.len().max(1) as f32
}

fn db(x: f32) -> f32 {
    10.0 * x.max(1e-12).log10()
}

/// Verzögerung (Proben), bei der `mic` am stärksten mit `referenz` korreliert;
/// positiv = Echo kommt nach der Referenz. Normierte Korrelation dazu.
fn bester_versatz(referenz: &[f32], mic: &[f32], max: isize) -> (isize, f32) {
    let n = referenz.len().min(mic.len()) as isize;
    let mut best = (0, 0.0f32);
    for d in (-max..=max).step_by(8) {
        let (mut s, mut a, mut b) = (0.0f64, 0.0f64, 0.0f64);
        for i in max..(n - max) {
            let r = referenz[i as usize] as f64;
            let m = mic[(i + d) as usize] as f64;
            s += r * m;
            a += r * r;
            b += m * m;
        }
        let k = (s / (a.sqrt() * b.sqrt()).max(1e-12)) as f32;
        if k.abs() > best.1.abs() {
            best = (d, k);
        }
    }
    best
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let sekunden: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(10);
    let geraet = args.get(2).map(String::as_str);

    let sys = Systemton::starten().expect("Systemton");
    let mic = Aufnahme::starten(geraet, false, None).expect("Mikrofon");
    let mut aec = std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(|| Echounterdruecker::neu(TARGET_RATE))
        .expect("Thread")
        .join()
        .expect("AEC");

    let (mut m_pos, mut r_pos) = (0usize, 0usize);
    let (mut roh, mut refz, mut aus) = (Vec::new(), Vec::new(), Vec::new());
    let mut defizite = 0usize;
    let mut versatz_proben = 0i64;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(sekunden) {
        std::thread::sleep(Duration::from_millis(16));
        let m = mic.stueck(m_pos);
        let r = sys.stueck(r_pos);
        m_pos += m.len();
        r_pos += r.len();
        // Sobald beide Ströme einen Zeitanker haben, wird verankert — wie in
        // der App, bevor weiter gepaart wird.
        if versatz_proben == 0 {
            if let (Some(mic_t0), Some(ref_t0)) = (mic.start(), sys.start()) {
                versatz_proben = ref_minus_mic(mic_t0, ref_t0, TARGET_RATE);
                aec.verankern(versatz_proben);
                println!(
                    "Systemton startete {:+.1} ms vor dem Mikrofon (Anker)",
                    versatz_proben as f32 / TARGET_RATE as f32 * 1000.0
                );
            }
        }
        if r_pos < m_pos {
            defizite += 1;
        }
        roh.extend_from_slice(&m);
        refz.extend_from_slice(&r);
        aus.extend(aec.stroeme(&m, &r));
    }
    // Letzte wartende Mikrofonproben durchschieben (fehlende Referenz = 0),
    // damit `aus` dieselbe Länge hat wie `roh` (Ausgabe j = Eingabe j).
    aus.extend(aec.abschliessen(&[]));
    if let Some(f) = mic.fehler() {
        println!("Mikrofon-Fehler: {f}");
    }
    if let Some(f) = sys.fehler() {
        println!("Systemton-Fehler: {f}");
    }
    let _ = mic.beenden();
    let _ = sys.beenden();

    let rate = TARGET_RATE as usize;
    println!(
        "Mikrofon {} Proben, Systemton {} Proben ({:+.1} ms), Abholungen mit Referenz im Rückstand: {defizite}",
        roh.len(),
        refz.len(),
        (refz.len() as f32 - roh.len() as f32) / rate as f32 * 1000.0
    );
    println!(
        "Pegel: Referenz {:.1} dBFS, Mikrofon {:.1} dBFS",
        db(leistung(&refz)),
        db(leistung(&roh))
    );
    let (d, k) = bester_versatz(&refz, &roh, (rate / 2) as isize);
    println!(
        "Echo im Mikrofon {:+.0} ms nach der Referenz (gleiche Probennummer), Korrelation {k:.2}",
        d as f32 / rate as f32 * 1000.0
    );
    for s in 0..(roh.len().min(aus.len()) / rate) {
        let (a, b) = (s * rate, (s + 1) * rate);
        println!(
            "Sekunde {s}: Referenz {:6.1} dB, Mikrofon {:6.1} dB, nach AEC {:6.1} dB, Senkung {:5.1} dB",
            db(leistung(&refz[a.min(refz.len())..b.min(refz.len())])),
            db(leistung(&roh[a..b])),
            db(leistung(&aus[a..b])),
            db(leistung(&roh[a..b])) - db(leistung(&aus[a..b]))
        );
    }
    // Gegenprobe offline: Referenz um `vor` ms vorziehen (erste Proben weglassen).
    for vor in [0usize, 50, 100, 150, 200, 300] {
        let n = vor * rate / 1000;
        let mut aec = std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| Echounterdruecker::neu(TARGET_RATE))
            .expect("Thread")
            .join()
            .expect("AEC");
        let r = &refz[n.min(refz.len())..];
        let len = roh.len().min(r.len());
        let o = aec.process_block(&roh[..len], &r[..len]);
        let ab = (2 * rate).min(len);
        let erste = (rate).min(len);
        println!(
            "Vorlauf {vor:3} ms: Senkung erste Sekunde {:5.1} dB, ab Sekunde 2 {:5.1} dB",
            db(leistung(&roh[..erste])) - db(leistung(&o[..erste])),
            db(leistung(&roh[ab..len])) - db(leistung(&o[ab..len]))
        );
    }
    // Gegenprobe offline mit dem Anker: Referenz um Versatz + Vorlauf verschieben.
    let n = (versatz_proben + VORLAUF as i64).max(0) as usize;
    {
        let mut aec = std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| Echounterdruecker::neu(TARGET_RATE))
            .expect("Thread")
            .join()
            .expect("AEC");
        let r = &refz[n.min(refz.len())..];
        let len = roh.len().min(r.len());
        let o = aec.process_block(&roh[..len], &r[..len]);
        let ab = (2 * rate).min(len);
        let erste = rate.min(len);
        println!(
            "Anker (Versatz {:+.1} ms + Vorlauf): Senkung erste Sekunde {:5.1} dB, ab Sekunde 2 {:5.1} dB",
            versatz_proben as f32 / TARGET_RATE as f32 * 1000.0,
            db(leistung(&roh[..erste])) - db(leistung(&o[..erste])),
            db(leistung(&roh[ab..len])) - db(leistung(&o[ab..len]))
        );
    }
}

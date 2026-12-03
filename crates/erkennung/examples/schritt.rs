//! Misst das Abschnitts-Verfahren: Wartezeit nach dem „Loslassen“ und
//! Wortfehlerrate (WER) gegenüber dem Volldurchlauf — ohne Oberfläche.
//!
//! ```text
//! cargo run --release -p dictaflow-erkennung --example schritt -- <proben-ordner> [modelle-ordner]
//! ```
//!
//! Im Probenordner liegen `<name>.wav` (16 kHz mono, 16 bit LE). Gemessen wird
//! mit dem ONNX-Modell und — auf dem Mac — zusätzlich mit Phonon CoreML, also
//! mit demselben [`dictaflow_erkennung::Erkenner`] wie in der App. Die WAV wird
//! in Echtzeit-Blöcken durch dieselbe Logik geschickt wie die Aufnahme in
//! `fenster::logik`: Abschnitte werden an Sprechpausen festgeschrieben, beim
//! „Loslassen“ (Ende der Datei) nur noch der offene Rest erkannt.

use std::path::{Path, PathBuf};
use std::time::Instant;

#[cfg(target_os = "macos")]
use dictaflow_domain::katalog::PHONON_25;
use dictaflow_domain::katalog::{Modell, PHONON_25_ONNX};
use dictaflow_domain::pausen;
use dictaflow_domain::text;
use dictaflow_erkennung::Erkenner;

/// „Echtzeit“-Block: alle 160 ms wird ein neues Stück hereingereicht.
const BLOCK: usize = 16_000 * 160 / 1000;

fn wav(pfad: &Path) -> Vec<f32> {
    let b = std::fs::read(pfad).expect("lesen");
    let mut i = 12;
    while i + 8 <= b.len() {
        let n = u32::from_le_bytes(b[i + 4..i + 8].try_into().expect("Länge")) as usize;
        if &b[i..i + 4] == b"data" {
            let (stuecke, _) = b[i + 8..i + 8 + n].as_chunks::<2>();
            return stuecke
                .iter()
                .map(|c| i16::from_le_bytes(*c) as f32 / 32768.0)
                .collect();
        }
        i += 8 + n;
    }
    panic!("kein data-Block");
}

fn woerter(t: &str) -> Vec<String> {
    t.to_lowercase()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '\'' {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// Levenshtein auf Wortebene.
fn fehler(r: &[String], h: &[String]) -> usize {
    let mut vor: Vec<usize> = (0..=h.len()).collect();
    for (i, rw) in r.iter().enumerate() {
        let mut jetzt = vec![i + 1; h.len() + 1];
        for (j, hw) in h.iter().enumerate() {
            jetzt[j + 1] = (vor[j] + usize::from(rw != hw))
                .min(vor[j + 1] + 1)
                .min(jetzt[j] + 1);
        }
        vor = jetzt;
    }
    vor[h.len()]
}

fn wer(r: &[String], h: &[String]) -> f64 {
    100.0 * fehler(r, h) as f64 / r.len().max(1) as f64
}

/// Abschnitts-Verfahren: WAV in Echtzeit-Blöcken, an Pausen festschreiben.
/// Gibt (text_neu, wartezeit_neu_s, anzahl_abschnitte) zurück.
fn abschnitte(e: &Erkenner, samples: &[f32]) -> (String, f64, usize) {
    let mut fest = String::new();
    let mut fixpunkt = 0usize;
    let mut fehler = false;
    let mut anzahl_abschnitte = 0usize;
    let mut i = 0usize;
    while i < samples.len() {
        let jetzt = (i + BLOCK).min(samples.len());
        if !fehler {
            let offen = &samples[fixpunkt..jetzt];
            if let Some(bei) = pausen::schnitt(offen) {
                let abschnitt = offen[..bei].to_vec();
                match e.erkennen(&abschnitt) {
                    Ok(t) => {
                        fest = text::verbinden(&fest, &t);
                        fixpunkt += bei;
                        anzahl_abschnitte += 1;
                    }
                    Err(_) => fehler = true, // beim Beenden mit erkennen
                }
            }
        }
        i = jetzt;
    }
    let rest = &samples[fixpunkt..];
    let t = Instant::now();
    let rest_text = e.erkennen(rest).unwrap_or_default();
    let wartezeit = t.elapsed().as_secs_f64();
    (
        text::verbinden(&fest, &rest_text),
        wartezeit,
        anzahl_abschnitte,
    )
}

fn modelle_ordner() -> PathBuf {
    let zuhause = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    zuhause.join("Library/Application Support/PhononDiktat/Models")
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let proben = Path::new(&a[1]);
    let modelle = a.get(2).map(PathBuf::from).unwrap_or_else(modelle_ordner);

    let mut dateien: Vec<PathBuf> = std::fs::read_dir(proben)
        .expect("Probenordner")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "wav"))
        .collect();
    dateien.sort();

    // (Name, Modell, Ordner) — ONNX immer, CoreML nur auf dem Mac.
    let modelle_zu_messen: Vec<(&str, &'static Modell, &str)> = vec![
        ("onnx", &PHONON_25_ONNX, "sherpa-onnx-phonon-2.5-int8"),
        #[cfg(target_os = "macos")]
        ("coreml", &PHONON_25, "Phonon-2.5-CoreML"),
    ];

    for (name, k, ordner) in modelle_zu_messen {
        let e = match Erkenner::laden(k, &modelle.join(ordner), &mut |_, _| {}) {
            Ok(e) => e,
            Err(f) => {
                println!("{name}: Modell lädt nicht: {f}");
                continue;
            }
        };
        println!("== {name} ({}) ==", k.id);
        for pfad in &dateien {
            let samples = wav(pfad);
            let sekunden = samples.len() as f64 / 16_000.0;
            // Alt: der ganze Durchlauf (wie beim alten Beenden).
            let t = Instant::now();
            let text_alt = e.erkennen(&samples).expect("erkennen");
            let wartezeit_alt = t.elapsed().as_secs_f64();
            // Neu: Abschnitte an Pausen, beim Loslassen nur der Rest.
            let (text_neu, wartezeit_neu, anzahl) = abschnitte(&e, &samples);
            let (r, h) = (woerter(&text_alt), woerter(&text_neu));
            let w = wer(&r, &h);
            let stem = pfad.file_stem().and_then(|s| s.to_str()).unwrap_or("?");
            println!(
                "{:8}  {:.1} s  abschnitte {:2}  wartezeit alt {:.2} s -> neu {:.2} s  WER {:.2} %",
                stem, sekunden, anzahl, wartezeit_alt, wartezeit_neu, w
            );
        }
    }
}

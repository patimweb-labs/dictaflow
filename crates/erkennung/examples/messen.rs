//! Misst Modelle: Wortfehlerrate (WER) und Tempo auf WAV-Proben mit Referenz.
//! `cargo run --release -p dictaflow-erkennung --example messen -- <modelle-ordner> <proben-ordner> <id>…`
//! Im Probenordner: `<name>.wav` (16 kHz mono, 16 bit) und `referenz.json` ({name: text}).
//! Proben, deren Name mit `de` beginnt, sind deutsch, alle anderen englisch.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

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

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let modelle = Path::new(&a[1]);
    let proben = Path::new(&a[2]);
    let referenz: BTreeMap<String, String> = serde_json_lite(
        &std::fs::read_to_string(proben.join("referenz.json")).expect("referenz.json"),
    );
    for id in &a[3..] {
        let Some(k) = dictaflow_domain::katalog::finden(dictaflow_erkennung::MOTOR, id) else {
            println!("{id}: unbekannt");
            continue;
        };
        let mut summe = [(0usize, 0usize, 0f64, 0f64); 2]; // (fehler, woerter, audio_s, rechen_s) je Sprache
        let mut geladen: Option<(String, dictaflow_erkennung::Erkenner)> = None;
        let t0 = Instant::now();
        for (name, text) in &referenz {
            let sprache = if name.starts_with("de") { "de" } else { "en" };
            if k.sprache_vorgeben && geladen.as_ref().is_none_or(|(s, _)| s != sprache) {
                geladen = None;
            }
            if geladen.is_none() {
                let e = dictaflow_erkennung::Erkenner::laden(
                    k,
                    &modelle.join(k.ordner),
                    sprache,
                    &mut |_, _| {},
                )
                .expect("laden");
                geladen = Some((sprache.into(), e));
            }
            let (_, e) = geladen.as_ref().expect("geladen");
            let s = wav(&proben.join(format!("{name}.wav")));
            let t = Instant::now();
            let h = e.erkennen(&s).expect("erkennen");
            let d = t.elapsed().as_secs_f64();
            let (r, hw) = (woerter(text), woerter(&h));
            let i = usize::from(sprache == "de");
            summe[i].0 += fehler(&r, &hw);
            summe[i].1 += r.len();
            summe[i].2 += s.len() as f64 / 16000.0;
            summe[i].3 += d;
            println!("  {id} {name}: {h}");
        }
        let wer = |x: (usize, usize, f64, f64)| 100.0 * x.0 as f64 / x.1.max(1) as f64;
        let tempo = |x: (usize, usize, f64, f64)| x.2 / x.3.max(1e-9);
        println!(
            "{id}: EN WER {:.1} % · {:.0}× | DE WER {:.1} % · {:.0}× | gesamt {:.0} s",
            wer(summe[0]),
            tempo(summe[0]),
            wer(summe[1]),
            tempo(summe[1]),
            t0.elapsed().as_secs_f64()
        );
    }
}

/// Winziger JSON-Leser für {"name": "text", …} ohne zusätzliche Kiste.
fn serde_json_lite(text: &str) -> BTreeMap<String, String> {
    let mut aus = BTreeMap::new();
    let mut teile = text.split('"').skip(1).step_by(2);
    while let (Some(k), Some(v)) = (teile.next(), teile.next()) {
        aus.insert(k.to_string(), v.to_string());
    }
    aus
}

//! Misst den Gesprächs-Schnitt gegen die Erkennung am Stück (Referenz).
//! `cargo run --release -p dictaflow-erkennung --example gespraech_mess -- <modelle-ordner> <proben-ordner> [anhaengen]`
//! Im Probenordner: `<name>.wav` (16 kHz mono, 16 bit).
//! Jede Datei geht einmal durch die Gesprächs-Schnittregeln + Erkennung und
//! einmal am Stück durch die Erkennung (Referenz). Mit `anhaengen` werden alle
//! Dateien zu einem Strom aneinandergehängt statt einzeln gemessen.
//!
//! Es werden NUR Zahlen ausgegeben (Dauer, Anzahl Abschnitte, mittlere
//! Abschnittslänge, WER Gespräch gegen Referenz) — nie erkannter Text, die
//! Proben können private Diktate sein.

use std::path::Path;
use std::time::Instant;

use dictaflow_domain::pausen;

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

/// Zerschneidet einen ganzen Puffer mit den Gesprächs-Regeln: solange
/// [`pausen::gespraech_schnitt`] einen Abschnitt liefert, wird er übernommen
/// und der Rest weiterverarbeitet; der letzte offene Rest wird getrimmt.
fn gespraech_zerschneiden(proben: &[f32]) -> Vec<(usize, usize)> {
    let mut aus = Vec::new();
    let mut pos = 0usize;
    while pos < proben.len() {
        match pausen::gespraech_schnitt(&proben[pos..]) {
            Some(s) => {
                aus.push((pos + s.von, pos + s.bis));
                pos += s.bis;
            }
            None => break,
        }
    }
    if pos < proben.len() {
        if let Some(s) = pausen::gespraech_trimmen(&proben[pos..]) {
            aus.push((pos + s.von, pos + s.bis));
        }
    }
    aus
}

fn messe(
    name: &str,
    proben: &[f32],
    e: &dictaflow_erkennung::Erkenner,
    gesamt: &mut (usize, usize, f64, usize, f64),
) {
    let dauer = proben.len() as f64 / 16_000.0;
    // Referenz: am Stück erkennen wie beim Diktat.
    let referenz = e.erkennen(proben).expect("erkennen");
    // Gespräch: schneiden und je Abschnitt erkennen, Texte aneinanderhängen.
    let stuecke = gespraech_zerschneiden(proben);
    let mut gespraech_text = String::new();
    let mut abschnitt_s = 0.0;
    for (von, bis) in &stuecke {
        let s = e.erkennen(&proben[*von..*bis]).expect("erkennen");
        let s = s.trim();
        if !s.is_empty() {
            if !gespraech_text.is_empty() {
                gespraech_text.push(' ');
            }
            gespraech_text.push_str(s);
        }
        abschnitt_s += (bis - von) as f64 / 16_000.0;
    }
    let (r, h) = (woerter(&referenz), woerter(&gespraech_text));
    let fehler_n = fehler(&r, &h);
    let wer = 100.0 * fehler_n as f64 / r.len().max(1) as f64;
    let mittel = abschnitt_s / stuecke.len().max(1) as f64;
    println!(
        "{name}: dauer {dauer:.1} s · abschnitte {} · mittel {mittel:.2} s · WER {wer:.1} %",
        stuecke.len()
    );
    gesamt.0 += fehler_n;
    gesamt.1 += r.len();
    gesamt.2 += dauer;
    gesamt.3 += stuecke.len();
    gesamt.4 += abschnitt_s;
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let modelle = Path::new(&a[1]);
    let proben = Path::new(&a[2]);
    let anhaengen = a
        .get(3)
        .is_some_and(|x| x == "anhaengen" || x == "--anhaengen");

    let k = dictaflow_domain::katalog::standard(dictaflow_erkennung::MOTOR);
    let e = dictaflow_erkennung::Erkenner::laden(k, &modelle.join(k.ordner), &mut |_, _| {})
        .expect("laden");

    let mut dateien: Vec<_> = std::fs::read_dir(proben)
        .expect("Probenordner")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "wav"))
        .collect();
    dateien.sort();

    let mut gesamt = (0usize, 0usize, 0f64, 0usize, 0f64); // fehler, woerter, audio_s, abschnitte, abschnitt_s

    let t0 = Instant::now();
    if anhaengen {
        let mut alles = Vec::new();
        for d in &dateien {
            alles.extend(wav(d));
        }
        messe("anhaengen", &alles, &e, &mut gesamt);
    } else {
        for d in &dateien {
            let name = d
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let s = wav(d);
            messe(&name, &s, &e, &mut gesamt);
        }
    }

    let wer = 100.0 * gesamt.0 as f64 / gesamt.1.max(1) as f64;
    let mittel = gesamt.4 / gesamt.3.max(1) as f64;
    println!(
        "gesamt: dauer {:.1} s · abschnitte {} · mittel {mittel:.2} s · WER {wer:.1} % · {:.0} s",
        gesamt.2,
        gesamt.3,
        t0.elapsed().as_secs_f64()
    );
}

//! Erzeugt `tokens.rs` aus `tokens/*.tokens.json` (AGENTS.md §2.6): Im Code
//! stehen danach nur Namen wie `f.text_default` oder `SIZE_KOPF`, nie ein Wert.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::PathBuf;

use serde_json::Value;

const THEMEN: [(&str, &str); 3] = [
    ("theme-light.tokens.json", "HELL"),
    ("theme-dark.tokens.json", "DUNKEL"),
    ("theme-mono.tokens.json", "MONO"),
];

fn ordner() -> PathBuf {
    PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../tokens")
}

fn lesen(datei: &str) -> BTreeMap<String, String> {
    let pfad = ordner().join(datei);
    println!("cargo:rerun-if-changed={}", pfad.display());
    let text =
        std::fs::read_to_string(&pfad).unwrap_or_else(|_| panic!("{} fehlt", pfad.display()));
    let wert: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{datei}: {e}"));
    let mut aus = BTreeMap::new();
    flach(&wert, "", &mut aus);
    aus
}

fn flach(wert: &Value, pfad: &str, aus: &mut BTreeMap<String, String>) {
    let Some(objekt) = wert.as_object() else {
        return;
    };
    if let Some(v) = objekt.get("$value") {
        aus.insert(
            pfad.to_string(),
            v.as_str().map(str::to_string).unwrap_or(v.to_string()),
        );
        return;
    }
    for (k, v) in objekt {
        if k.starts_with('$') {
            continue;
        }
        let p = if pfad.is_empty() {
            k.clone()
        } else {
            format!("{pfad}.{k}")
        };
        flach(v, &p, aus);
    }
}

fn aufloesen(wert: &str, grund: &BTreeMap<String, String>) -> String {
    match wert.strip_prefix('{').and_then(|w| w.strip_suffix('}')) {
        Some(verweis) => aufloesen(
            grund
                .get(verweis)
                .unwrap_or_else(|| panic!("Verweis {verweis} fehlt")),
            grund,
        ),
        None => wert.to_string(),
    }
}

/// `#RRGGBB` oder `#RRGGBBAA` → vormultiplizierte `Color32`.
fn farbe(hex: &str) -> String {
    let h = hex.trim_start_matches('#');
    let k =
        |i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or_else(|_| panic!("Farbe {hex}"));
    let a = if h.len() == 8 { k(6) } else { 255 };
    assert!(
        h.len() == 6 || h.len() == 8,
        "Farbe als #RRGGBB oder #RRGGBBAA: {hex}"
    );
    let m = |v: u8| ((v as u32 * a as u32 + 127) / 255) as u8;
    format!(
        "Color32::from_rgba_premultiplied({}, {}, {}, {a})",
        m(k(0)),
        m(k(2)),
        m(k(4))
    )
}

fn name(pfad: &str) -> String {
    pfad.replace(['.', '-'], "_")
}

fn main() {
    let grund = lesen("primitives.tokens.json");
    let erstes = lesen(THEMEN[0].0);
    let mut rs = String::from(
        "// Erzeugt von build.rs aus tokens/*.tokens.json — nicht von Hand ändern.\n\
         use egui::Color32;\n\n\
         /// Die semantischen Farben eines Themes.\n\
         #[derive(Debug, Clone, Copy, PartialEq)]\npub struct Farben {\n",
    );
    let namen: Vec<&String> = erstes.keys().collect();
    for n in &namen {
        writeln!(
            rs,
            "    pub {}: Color32,",
            name(n.trim_start_matches("color."))
        )
        .unwrap();
    }
    rs.push_str("}\n\n");
    for (datei, konst) in THEMEN {
        let thema = lesen(datei);
        assert_eq!(
            thema.keys().collect::<Vec<_>>(),
            namen,
            "{datei} hat andere Namen als {}",
            THEMEN[0].0
        );
        writeln!(rs, "pub const {konst}: Farben = Farben {{").unwrap();
        for n in &namen {
            let roh = &thema[*n];
            writeln!(
                rs,
                "    {}: {},",
                name(n.trim_start_matches("color.")),
                farbe(&aufloesen(roh, &grund))
            )
            .unwrap();
        }
        rs.push_str("};\n\n");
    }
    for (pfad, wert) in &grund {
        if pfad.starts_with("color.") {
            continue;
        }
        let zahl: f32 = wert
            .trim_end_matches("px")
            .parse()
            .unwrap_or_else(|_| panic!("{pfad}: {wert}"));
        writeln!(
            rs,
            "pub const {}: f32 = {zahl:?};",
            name(pfad).to_uppercase()
        )
        .unwrap();
    }
    let aus = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("tokens.rs");
    std::fs::write(aus, rs).unwrap();
}

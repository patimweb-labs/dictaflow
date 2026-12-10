//! Der lokale MCP-Server von Tonfeder: das Protokoll (JSON-RPC 2.0 nach der
//! MCP-Spezifikation) und die Werkzeuge. Rein: die Gespräche kommen als
//! Daten herein, HTTP, Token und Platte liegen in `kern::mcp`.
//!
//! Werkzeuge (nur lesend):
//! - `gespraeche_liste`: die letzten Gespräche mit Titel, Zeit, Dauer, Teilnehmern
//! - `gespraech_lesen`: ein Gespräch als Text mit Sprechern und Zeitmarken
//! - `gespraeche_suchen`: Volltextsuche über alle Gespräche

use serde_json::{json, Value};

use crate::gespraech::Gespraech;

/// Port, auf dem Tonfeder lauscht (nur 127.0.0.1). Gewählt, damit er nichts
/// anderem in die Quere kommt:
/// - bei der IANA nicht vergeben (auch 29780–29850 nicht),
/// - unter den flüchtigen Bereichen, aus denen das System ausgehende
///   Verbindungen bedient (Linux ab 32768, macOS und Windows ab 49152),
/// - kein Standardport verbreiteter Entwicklerwerkzeuge.
///
/// Ist er trotzdem belegt, nimmt Tonfeder keinen anderen, sondern meldet das
/// in den Einstellungen — so bleibt die Adresse in den Clients verlässlich.
pub const PORT: u16 = 29_813;
/// Pfad des MCP-Endpunkts.
pub const PFAD: &str = "/mcp";
/// Name, unter dem der Server sich meldet und den Clients vorschlagen.
pub const NAME: &str = "tonfeder";

/// Unterstützte Protokollfassungen, neueste zuerst.
const FASSUNGEN: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

/// Höchstens so viele Einträge liefern Liste und Suche.
const MAX_TREFFER: usize = 50;
/// Zeichen Kontext links und rechts eines Suchtreffers.
const KONTEXT: usize = 80;

/// Die Adresse des Endpunkts.
pub fn adresse(port: u16) -> String {
    format!("http://127.0.0.1:{port}{PFAD}")
}

/// Befehl für Claude Code, der den Server mit Token einträgt.
pub fn claude_befehl(port: u16, token: &str) -> String {
    format!(
        "claude mcp add --transport http {NAME} {} --header \"Authorization: Bearer {token}\"",
        adresse(port)
    )
}

/// Woher die Werkzeuge ihre Daten bekommen.
pub struct Quelle<'a> {
    /// Alle gespeicherten Gespräche, neueste zuerst.
    pub gespraeche: &'a dyn Fn() -> Vec<Gespraech>,
    /// Ein Gespräch nach Kennung.
    pub gespraech: &'a dyn Fn(&str) -> Option<Gespraech>,
    /// Ortszeit gegen UTC in Sekunden.
    pub versatz_s: i64,
    /// Version von Tonfeder.
    pub version: &'a str,
}

/// Beantwortet eine JSON-RPC-Nachricht. `None` bei Benachrichtigungen (keine
/// `id`): darauf antwortet HTTP mit 202 ohne Inhalt.
pub fn antworten(nachricht: &Value, q: &Quelle) -> Option<Value> {
    let id = nachricht.get("id").cloned();
    let methode = nachricht.get("method").and_then(Value::as_str);
    let Some(id) = id else {
        // Benachrichtigung (notifications/initialized, …) oder eine Antwort
        // des Clients: nichts zu tun.
        return None;
    };
    let Some(methode) = methode else {
        return Some(fehler(id, -32600, "Ungültige Anfrage: method fehlt."));
    };
    let params = nachricht.get("params").cloned().unwrap_or(Value::Null);
    let ergebnis = match methode {
        "initialize" => initialisieren(&params, q),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": werkzeuge() }),
        "tools/call" => aufrufen(&params, q),
        _ => {
            return Some(fehler(
                id,
                -32601,
                &format!("Unbekannte Methode: {methode}"),
            ))
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": ergebnis }))
}

/// Antwort auf etwas, das kein JSON war.
pub fn parse_fehler() -> Value {
    fehler(Value::Null, -32700, "Kein gültiges JSON.")
}

fn fehler(id: Value, code: i64, text: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": text } })
}

fn initialisieren(params: &Value, q: &Quelle) -> Value {
    let gewuenscht = params.get("protocolVersion").and_then(Value::as_str);
    let fassung = gewuenscht
        .and_then(|g| FASSUNGEN.iter().find(|f| **f == g))
        .copied()
        .unwrap_or(FASSUNGEN[0]);
    json!({
        "protocolVersion": fassung,
        "capabilities": { "tools": {} },
        "serverInfo": { "name": NAME, "title": "Tonfeder", "version": q.version },
        "instructions": "Tonfeder schreibt Gespräche (z. B. Teams-Calls) lokal mit. Mit gespraeche_liste oder gespraeche_suchen findest du ein Gespräch, mit gespraech_lesen bekommst du den Verlauf mit Sprechern und Zeitmarken. „Ich“ ist der Nutzer selbst."
    })
}

/// Die Beschreibungen der Werkzeuge (für `tools/list`).
pub fn werkzeuge() -> Value {
    let nur_lesen = json!({ "readOnlyHint": true, "openWorldHint": false });
    json!([
        {
            "name": "gespraeche_liste",
            "title": "Gespräche auflisten",
            "description": "Listet die mitgeschriebenen Gespräche, neueste zuerst: Kennung, Titel, Beginn (Ortszeit), Dauer, Teilnehmer und Anzahl der Abschnitte.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "anzahl": { "type": "integer", "minimum": 1, "maximum": MAX_TREFFER, "description": "Höchstens so viele Gespräche (Vorgabe 20)." }
                }
            },
            "annotations": nur_lesen
        },
        {
            "name": "gespraech_lesen",
            "title": "Gespräch lesen",
            "description": "Gibt ein Gespräch als Text zurück: Kopf mit Titel, Beginn, Dauer und Teilnehmern, darunter jede Wortmeldung als „[mm:ss] Name: Text“.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Kennung aus gespraeche_liste oder gespraeche_suchen." }
                },
                "required": ["id"]
            },
            "annotations": nur_lesen
        },
        {
            "name": "gespraeche_suchen",
            "title": "Gespräche durchsuchen",
            "description": "Sucht ein Wort oder eine Wortfolge (ohne Groß/Klein) in Titeln und Wortmeldungen aller Gespräche. Liefert je Treffer Gespräch, Zeitmarke, Sprecher und den Satz darum.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "text": { "type": "string", "description": "Gesuchter Text." },
                    "anzahl": { "type": "integer", "minimum": 1, "maximum": MAX_TREFFER, "description": "Höchstens so viele Treffer (Vorgabe 20)." }
                },
                "required": ["text"]
            },
            "annotations": nur_lesen
        }
    ])
}

fn aufrufen(params: &Value, q: &Quelle) -> Value {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let args = params.get("arguments").cloned().unwrap_or(json!({}));
    let anzahl = args
        .get("anzahl")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, MAX_TREFFER))
        .unwrap_or(20);
    let text = match name {
        "gespraeche_liste" => Ok(liste(&(q.gespraeche)(), anzahl, q.versatz_s)),
        "gespraech_lesen" => match args.get("id").and_then(Value::as_str) {
            Some(id) => (q.gespraech)(id)
                .map(|g| lesen(&g, q.versatz_s))
                .ok_or_else(|| format!("Kein Gespräch mit der Kennung {id}.")),
            None => Err("Das Argument „id“ fehlt.".to_string()),
        },
        "gespraeche_suchen" => match args.get("text").and_then(Value::as_str) {
            Some(t) if !t.trim().is_empty() => {
                Ok(suchen(&(q.gespraeche)(), t, anzahl, q.versatz_s))
            }
            _ => Err("Das Argument „text“ fehlt oder ist leer.".to_string()),
        },
        _ => Err(format!("Unbekanntes Werkzeug: {name}")),
    };
    match text {
        Ok(t) => json!({ "content": [{ "type": "text", "text": t }], "isError": false }),
        Err(t) => json!({ "content": [{ "type": "text", "text": t }], "isError": true }),
    }
}

/// `mm:ss` ab Gesprächsbeginn (Minuten dürfen über 59 gehen).
fn zeitmarke(ms: u64) -> String {
    format!("{:02}:{:02}", ms / 60_000, (ms / 1000) % 60)
}

/// Unix-Sekunden als Ortszeit `JJJJ-MM-TT HH:MM`.
pub fn ortszeit(unix_s: u64, versatz_s: i64) -> String {
    let t = unix_s as i64 + versatz_s;
    let tage = t.div_euclid(86_400);
    let rest = t.rem_euclid(86_400);
    // Tage seit 1970 → Datum (Howard Hinnant, „civil_from_days“).
    let z = tage + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let tag = doy - (153 * mp + 2) / 5 + 1;
    let monat = if mp < 10 { mp + 3 } else { mp - 9 };
    let jahr = yoe + era * 400 + i64::from(monat <= 2);
    format!(
        "{jahr:04}-{monat:02}-{tag:02} {:02}:{:02}",
        rest / 3_600,
        (rest % 3_600) / 60
    )
}

fn minuten(ms: u64) -> String {
    let m = (ms + 30_000) / 60_000;
    if m == 0 {
        "unter 1 Min.".into()
    } else {
        format!("{m} Min.")
    }
}

/// Die Namen aller Sprecher, die etwas gesagt haben, in Listenfolge.
fn teilnehmer(g: &Gespraech) -> Vec<String> {
    g.sprecher
        .iter()
        .filter(|s| g.abschnitte.iter().any(|a| a.sprecher_id == s.id))
        .map(|s| g.sprecher_name(&s.id))
        .collect()
}

fn liste(gespraeche: &[Gespraech], anzahl: usize, versatz_s: i64) -> String {
    if gespraeche.is_empty() {
        return "Noch keine Gespräche mitgeschrieben.".into();
    }
    let mut s = format!(
        "{} Gespräche gespeichert, die neuesten {}:\n",
        gespraeche.len(),
        anzahl.min(gespraeche.len())
    );
    for g in gespraeche.iter().take(anzahl) {
        let wer = teilnehmer(g);
        s.push_str(&format!(
            "\n- {} — „{}“, {}, {}, {} Abschnitte{}",
            g.id,
            g.titel,
            ortszeit(g.beginn, versatz_s),
            minuten(g.dauer),
            g.abschnitte.len(),
            if wer.is_empty() {
                String::new()
            } else {
                format!(", Teilnehmer: {}", wer.join(", "))
            }
        ));
    }
    s
}

/// Ein Gespräch als lesbarer Text.
pub fn lesen(g: &Gespraech, versatz_s: i64) -> String {
    let mut s = format!(
        "# {}\nBeginn: {} · Dauer: {} · Teilnehmer: {}\n\n",
        g.titel,
        ortszeit(g.beginn, versatz_s),
        minuten(g.dauer),
        teilnehmer(g).join(", ")
    );
    if g.abschnitte.is_empty() {
        s.push_str("(Keine Wortmeldungen.)\n");
    }
    for a in &g.abschnitte {
        let text = a.text.trim();
        if text.is_empty() {
            continue;
        }
        s.push_str(&format!(
            "[{}] {}: {}\n",
            zeitmarke(a.start_ms),
            g.sprecher_name(&a.sprecher_id),
            text
        ));
    }
    s
}

/// Ausschnitt um die Fundstelle `[start, ende)` (Byte-Grenzen), auf
/// Zeichengrenzen gerundet.
fn ausschnitt(text: &str, start: usize, ende: usize) -> String {
    let mut a = start.saturating_sub(KONTEXT);
    while !text.is_char_boundary(a) {
        a -= 1;
    }
    let mut e = (ende + KONTEXT).min(text.len());
    while !text.is_char_boundary(e) {
        e += 1;
    }
    format!(
        "{}{}{}",
        if a > 0 { "…" } else { "" },
        &text[a..e],
        if e < text.len() { "…" } else { "" }
    )
}

/// Fundstelle ohne Groß/Klein. Sucht über die klein geschriebene Fassung und
/// rechnet auf Bytes des Originals zurück, damit Umlaute nichts verschieben.
fn finden(text: &str, nadel_klein: &str) -> Option<(usize, usize)> {
    let mut klein = String::new();
    let mut zurueck = Vec::new();
    for (i, c) in text.char_indices() {
        for k in c.to_lowercase() {
            klein.push(k);
            zurueck.extend(std::iter::repeat_n(i, k.len_utf8()));
        }
    }
    let p = klein.find(nadel_klein)?;
    let start = zurueck[p];
    let letzte = zurueck[p + nadel_klein.len() - 1];
    let ende = letzte + text[letzte..].chars().next().map_or(1, char::len_utf8);
    Some((start, ende))
}

fn suchen(gespraeche: &[Gespraech], text: &str, anzahl: usize, versatz_s: i64) -> String {
    let nadel = text.trim().to_lowercase();
    let mut treffer = Vec::new();
    'alle: for g in gespraeche {
        let kopf = format!(
            "{} — „{}“, {}",
            g.id,
            g.titel,
            ortszeit(g.beginn, versatz_s)
        );
        if finden(&g.titel, &nadel).is_some() {
            treffer.push(format!("- {kopf}: Treffer im Titel"));
            if treffer.len() >= anzahl {
                break;
            }
        }
        for a in &g.abschnitte {
            if let Some((s, e)) = finden(&a.text, &nadel) {
                treffer.push(format!(
                    "- {kopf} [{}] {}: {}",
                    zeitmarke(a.start_ms),
                    g.sprecher_name(&a.sprecher_id),
                    ausschnitt(&a.text, s, e)
                ));
                if treffer.len() >= anzahl {
                    break 'alle;
                }
            }
        }
    }
    if treffer.is_empty() {
        return format!("Kein Treffer für „{}“.", text.trim());
    }
    format!(
        "{} Treffer für „{}“:\n{}",
        treffer.len(),
        text.trim(),
        treffer.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gespraech::{standard_sprecher, Abschnitt, ANDERE, ICH};

    fn bsp(id: &str, titel: &str) -> Gespraech {
        let ab = |s: u64, wer: &str, t: &str| Abschnitt {
            start_ms: s * 1000,
            ende_ms: s * 1000 + 2000,
            sprecher_id: wer.into(),
            text: t.into(),
        };
        let mut g = Gespraech {
            id: id.into(),
            titel: titel.into(),
            beginn: 1_765_375_200, // 2025-12-10 14:00 UTC
            dauer: 125_000,
            abschnitte: vec![
                ab(0, ANDERE, "Steht der Release-Termin am Donnerstag?"),
                ab(4, ICH, "Ja, die Übergabe an QA ist am Mittwoch."),
                ab(65, ICH, "   "),
            ],
            sprecher: standard_sprecher(),
            ..Default::default()
        };
        g.sprecher_umbenennen(ANDERE, "Anna");
        g
    }

    fn mit<R>(gs: Vec<Gespraech>, f: impl FnOnce(&Quelle) -> R) -> R {
        let alle = move || gs.clone();
        let eins = |id: &str| alle().into_iter().find(|g| g.id == id);
        let q = Quelle {
            gespraeche: &alle,
            gespraech: &eins,
            versatz_s: 3_600,
            version: "9.9.9",
        };
        f(&q)
    }

    fn rufen(q: &Quelle, werkzeug: &str, args: Value) -> (String, bool) {
        let a = antworten(
            &json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":werkzeug,"arguments":args}}),
            q,
        )
        .unwrap();
        let r = &a["result"];
        (
            r["content"][0]["text"].as_str().unwrap().to_string(),
            r["isError"].as_bool().unwrap(),
        )
    }

    #[test]
    fn ortszeit_rechnet_datum_und_versatz() {
        assert_eq!(ortszeit(0, 0), "1970-01-01 00:00");
        assert_eq!(ortszeit(1_765_375_200, 3_600), "2025-12-10 15:00");
        // Schaltjahr und Jahreswechsel über den Versatz.
        assert_eq!(ortszeit(951_782_400, 0), "2000-02-29 00:00");
        assert_eq!(ortszeit(1_767_225_000, 3_600), "2026-01-01 00:50");
    }

    #[test]
    fn initialize_handelt_die_fassung_aus() {
        mit(vec![], |q| {
            let a = antworten(
                &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}),
                q,
            )
            .unwrap();
            assert_eq!(a["id"], 1);
            assert_eq!(a["result"]["protocolVersion"], "2025-03-26");
            assert_eq!(a["result"]["serverInfo"]["name"], "tonfeder");
            assert_eq!(a["result"]["serverInfo"]["version"], "9.9.9");
            assert!(a["result"]["capabilities"]["tools"].is_object());
            // Unbekannte Fassung → die neueste.
            let b = antworten(
                &json!({"jsonrpc":"2.0","id":"x","method":"initialize","params":{"protocolVersion":"1999-01-01"}}),
                q,
            )
            .unwrap();
            assert_eq!(b["result"]["protocolVersion"], FASSUNGEN[0]);
        });
    }

    #[test]
    fn benachrichtigungen_ping_und_unbekanntes() {
        mit(vec![], |q| {
            assert!(antworten(
                &json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
                q
            )
            .is_none());
            assert_eq!(
                antworten(&json!({"jsonrpc":"2.0","id":2,"method":"ping"}), q).unwrap()["result"],
                json!({})
            );
            let u = antworten(&json!({"jsonrpc":"2.0","id":3,"method":"gibts/nicht"}), q).unwrap();
            assert_eq!(u["error"]["code"], -32601);
            let o = antworten(&json!({"jsonrpc":"2.0","id":4}), q).unwrap();
            assert_eq!(o["error"]["code"], -32600);
            assert_eq!(parse_fehler()["error"]["code"], -32700);
        });
    }

    #[test]
    fn tools_list_nennt_drei_lesende_werkzeuge() {
        mit(vec![], |q| {
            let a = antworten(&json!({"jsonrpc":"2.0","id":5,"method":"tools/list"}), q).unwrap();
            let tools = a["result"]["tools"].as_array().unwrap();
            let namen: Vec<_> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
            assert_eq!(
                namen,
                ["gespraeche_liste", "gespraech_lesen", "gespraeche_suchen"]
            );
            for t in tools {
                assert_eq!(t["inputSchema"]["type"], "object");
                assert_eq!(t["annotations"]["readOnlyHint"], true);
            }
        });
    }

    #[test]
    fn liste_und_lesen() {
        mit(vec![bsp("A", "Jour fixe"), bsp("B", "Planung")], |q| {
            let (t, fehler) = rufen(q, "gespraeche_liste", json!({"anzahl": 1}));
            assert!(!fehler);
            assert!(t.starts_with("2 Gespräche gespeichert, die neuesten 1:"));
            assert!(t.contains(
                "- A — „Jour fixe“, 2025-12-10 15:00, 2 Min., 3 Abschnitte, Teilnehmer: Ich, Anna"
            ));
            assert!(!t.contains("Planung"));

            let (t, fehler) = rufen(q, "gespraech_lesen", json!({"id": "B"}));
            assert!(!fehler);
            assert!(t.starts_with(
                "# Planung\nBeginn: 2025-12-10 15:00 · Dauer: 2 Min. · Teilnehmer: Ich, Anna\n\n"
            ));
            assert!(t.contains("[00:00] Anna: Steht der Release-Termin am Donnerstag?\n"));
            assert!(t.contains("[00:04] Ich: Ja, die Übergabe"));
            // Leere Abschnitte fallen weg.
            assert!(!t.contains("[01:05]"));

            let (t, fehler) = rufen(q, "gespraech_lesen", json!({"id": "Z"}));
            assert!(fehler);
            assert!(t.contains("Z"));
            assert!(rufen(q, "gespraech_lesen", json!({})).1);
            assert!(rufen(q, "gibts_nicht", json!({})).1);
        });
        mit(vec![], |q| {
            assert_eq!(
                rufen(q, "gespraeche_liste", json!({})).0,
                "Noch keine Gespräche mitgeschrieben."
            );
        });
    }

    #[test]
    fn suchen_ohne_gross_klein_mit_umlauten_und_grenze() {
        mit(
            vec![bsp("A", "Jour fixe"), bsp("B", "Übergabe-Runde")],
            |q| {
                let (t, fehler) = rufen(q, "gespraeche_suchen", json!({"text": "ÜBERGABE"}));
                assert!(!fehler);
                assert!(t.starts_with("3 Treffer für „ÜBERGABE“:"), "{t}");
                assert!(t.contains("- A — „Jour fixe“, 2025-12-10 15:00 [00:04] Ich: Ja, die Übergabe an QA ist am Mittwoch."));
                assert!(t.contains("- B — „Übergabe-Runde“, 2025-12-10 15:00: Treffer im Titel"));
                let (t, _) = rufen(
                    q,
                    "gespraeche_suchen",
                    json!({"text": "übergabe", "anzahl": 1}),
                );
                assert!(t.starts_with("1 Treffer"));
                assert_eq!(
                    rufen(q, "gespraeche_suchen", json!({"text": "Zebra"})).0,
                    "Kein Treffer für „Zebra“."
                );
                assert!(rufen(q, "gespraeche_suchen", json!({"text": "  "})).1);
            },
        );
    }

    #[test]
    fn ausschnitt_kuerzt_an_zeichengrenzen() {
        let lang = format!("{}Ziel{}", "ä".repeat(100), "ö".repeat(100));
        let (s, e) = finden(&lang, "ziel").unwrap();
        assert_eq!(&lang[s..e], "Ziel");
        let a = ausschnitt(&lang, s, e);
        assert!(a.starts_with('…') && a.ends_with('…') && a.contains("Ziel"));
        // Großes ẞ wird klein zu ß (gleiche Länge), türkisches İ zu zwei Zeichen.
        let t = "Straẞe und İstanbul";
        let (s, e) = finden(t, "i̇stanbul").unwrap();
        assert_eq!(&t[s..e], "İstanbul");
    }

    #[test]
    fn claude_befehl_und_adresse() {
        assert_eq!(adresse(PORT), "http://127.0.0.1:29813/mcp");
        assert_eq!(
            claude_befehl(PORT, "abc"),
            "claude mcp add --transport http tonfeder http://127.0.0.1:29813/mcp --header \"Authorization: Bearer abc\""
        );
    }
}

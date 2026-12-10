//! Der lokale MCP-Server: lauscht auf 127.0.0.1, prüft Token und Herkunft und
//! gibt jede JSON-RPC-Nachricht an `domain::mcp`. Die Gespräche kommen bei
//! jeder Anfrage frisch von der Platte — was Tonfeder gerade mitschreibt,
//! steht nach der nächsten Zwischensicherung auch hier.
//!
//! Transport: „Streamable HTTP“ der MCP-Spezifikation, ohne SSE — POST mit
//! einer Nachricht, Antwort als `application/json` (oder 202 bei
//! Benachrichtigungen). GET und DELETE gibt es nicht (405).

use std::io::Read;
use std::sync::Arc;
use std::thread::JoinHandle;

use tiny_http::{Header, Method, Request, Response, Server};
use tonfeder_domain::mcp::{self, Quelle};

use crate::{gespraeche, protokoll};

/// Größte Anfrage, die gelesen wird (1 MB).
const MAX_ANFRAGE: u64 = 1 << 20;

/// Ein laufender Server; stoppt beim Fallenlassen.
pub struct McpServer {
    server: Option<Arc<Server>>,
    faden: Option<JoinHandle<()>>,
    port: u16,
}

impl McpServer {
    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for McpServer {
    /// Stoppt und kehrt erst zurück, wenn der Port wieder frei ist: tiny_http
    /// weckt seinen Annahme-Faden beim Fallenlassen nur und schließt den
    /// Port danach. Ohne Warten scheiterte ein sofortiger Neustart auf
    /// demselben Port (neues Token, aus/an) unter Linux.
    fn drop(&mut self) {
        if let Some(server) = &self.server {
            server.unblock();
        }
        if let Some(f) = self.faden.take() {
            let _ = f.join();
        }
        drop(self.server.take());
        for _ in 0..100 {
            if std::net::TcpListener::bind(("127.0.0.1", self.port)).is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        protokoll!("mcp: Port {} nach dem Stoppen noch belegt", self.port);
    }
}

/// Ein frisches, zufälliges Token (256 Bit, hex).
pub fn neues_token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

/// Startet den Server auf `127.0.0.1:port`. Fehler (etwa Port belegt) als Text.
pub fn starten(port: u16, token: &str) -> Result<McpServer, String> {
    let server = Server::http(("127.0.0.1", port))
        .map_err(|e| format!("Port {port} ist nicht frei ({e})."))?;
    let server = Arc::new(server);
    let s = Arc::clone(&server);
    let token = token.to_string();
    let versatz_s = crate::system::ortsversatz();
    let faden = std::thread::Builder::new()
        .name("mcp".into())
        .spawn(move || {
            for anfrage in s.incoming_requests() {
                bearbeiten(anfrage, &token, versatz_s);
            }
        })
        .map_err(|e| format!("MCP-Faden startet nicht: {e}"))?;
    protokoll!("mcp: lauscht auf {}", mcp::adresse(port));
    Ok(McpServer {
        server: Some(server),
        faden: Some(faden),
        port,
    })
}

fn kopf(name: &str, wert: &str) -> Option<Header> {
    Header::from_bytes(name.as_bytes(), wert.as_bytes()).ok()
}

fn wert<'a>(r: &'a Request, name: &str) -> Option<&'a str> {
    r.headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str())
}

fn antwort(status: u16, text: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(text).with_status_code(status)
}

/// Was Tonfeder mit einer Anfrage tut, ohne Netz — getrennt, damit die Regeln
/// testbar sind.
#[derive(Debug, PartialEq)]
enum Pruefung {
    Weiter,
    Abweisen(u16, &'static str),
}

fn pruefen(
    methode: &Method,
    pfad: &str,
    herkunft: Option<&str>,
    auth: Option<&str>,
    token: &str,
) -> Pruefung {
    // Nur der eine Pfad (ohne Abfrage).
    if pfad.split('?').next() != Some(mcp::PFAD) {
        return Pruefung::Abweisen(404, "Nicht gefunden.");
    }
    // Schutz gegen DNS-Rebinding: Webseiten schicken ein Origin mit, das nicht
    // lokal ist. Programme (Claude Code, Desktop) schicken keins.
    if let Some(o) = herkunft {
        let lokal = ["http://127.0.0.1", "http://localhost", "http://[::1]"]
            .iter()
            .any(|p| o == *p || o.starts_with(&format!("{p}:")));
        if !lokal {
            return Pruefung::Abweisen(403, "Herkunft nicht erlaubt.");
        }
    }
    let erwartet = format!("Bearer {token}");
    if token.is_empty() || !gleich(auth.unwrap_or("").trim(), &erwartet) {
        return Pruefung::Abweisen(401, "Token fehlt oder ist falsch.");
    }
    if *methode != Method::Post {
        return Pruefung::Abweisen(405, "Nur POST.");
    }
    Pruefung::Weiter
}

/// Vergleich in konstanter Zeit (das Token soll sich nicht erraten lassen).
fn gleich(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

fn bearbeiten(mut r: Request, token: &str, versatz_s: i64) {
    let pruefung = pruefen(
        r.method(),
        r.url(),
        wert(&r, "Origin"),
        wert(&r, "Authorization"),
        token,
    );
    if let Pruefung::Abweisen(status, text) = pruefung {
        let mut a = antwort(status, text);
        if status == 401 {
            if let Some(h) = kopf("WWW-Authenticate", "Bearer") {
                a = a.with_header(h);
            }
        }
        if status == 405 {
            if let Some(h) = kopf("Allow", "POST") {
                a = a.with_header(h);
            }
        }
        let _ = r.respond(a);
        return;
    }
    let mut rumpf = String::new();
    if r.as_reader()
        .take(MAX_ANFRAGE)
        .read_to_string(&mut rumpf)
        .is_err()
    {
        let _ = r.respond(antwort(400, "Anfrage unlesbar."));
        return;
    }
    let alle = || gespraeche::auflisten();
    let eins = |id: &str| gespraeche::laden(id);
    let quelle = Quelle {
        gespraeche: &alle,
        gespraech: &eins,
        versatz_s,
        version: env!("CARGO_PKG_VERSION"),
    };
    let ergebnis = match serde_json::from_str::<serde_json::Value>(&rumpf) {
        Ok(n) => {
            if let Some(m) = n.get("method").and_then(|m| m.as_str()) {
                // Nur Methode und Werkzeug ins Protokoll, nie Inhalte.
                let werkzeug = n
                    .pointer("/params/name")
                    .and_then(|w| w.as_str())
                    .unwrap_or("");
                protokoll!("mcp: {m} {werkzeug}");
            }
            mcp::antworten(&n, &quelle)
        }
        Err(_) => Some(mcp::parse_fehler()),
    };
    let a = match ergebnis {
        Some(v) => {
            let mut a = Response::from_string(v.to_string());
            if let Some(h) = kopf("Content-Type", "application/json") {
                a = a.with_header(h);
            }
            a
        }
        None => antwort(202, ""),
    };
    let _ = r.respond(a);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpStream;

    #[test]
    fn regeln_fuer_pfad_herkunft_token_und_methode() {
        let t = "geheim";
        let ok = Some("Bearer geheim");
        let p =
            |m: Method, pfad: &str, o: Option<&str>, a: Option<&str>| pruefen(&m, pfad, o, a, t);
        assert_eq!(p(Method::Post, "/mcp", None, ok), Pruefung::Weiter);
        assert_eq!(p(Method::Post, "/mcp?x=1", None, ok), Pruefung::Weiter);
        assert_eq!(
            p(Method::Post, "/", None, ok),
            Pruefung::Abweisen(404, "Nicht gefunden.")
        );
        assert_eq!(
            p(Method::Post, "/mcp", Some("http://localhost:5173"), ok),
            Pruefung::Weiter
        );
        assert_eq!(
            p(Method::Post, "/mcp", Some("http://127.0.0.1"), ok),
            Pruefung::Weiter
        );
        assert!(matches!(
            p(Method::Post, "/mcp", Some("https://boese.example"), ok),
            Pruefung::Abweisen(403, _)
        ));
        assert!(matches!(
            p(
                Method::Post,
                "/mcp",
                Some("http://localhost.boese.example"),
                ok
            ),
            Pruefung::Abweisen(403, _)
        ));
        assert!(matches!(
            p(Method::Post, "/mcp", None, None),
            Pruefung::Abweisen(401, _)
        ));
        assert!(matches!(
            p(Method::Post, "/mcp", None, Some("Bearer falsch")),
            Pruefung::Abweisen(401, _)
        ));
        assert!(matches!(
            p(Method::Get, "/mcp", None, ok),
            Pruefung::Abweisen(405, _)
        ));
        // Ein leeres Token lässt nie etwas durch.
        assert!(matches!(
            pruefen(&Method::Post, "/mcp", None, Some("Bearer "), ""),
            Pruefung::Abweisen(401, _)
        ));
        assert!(gleich("abc", "abc") && !gleich("abc", "abd") && !gleich("abc", "ab"));
        let a = neues_token();
        assert_eq!(a.len(), 64);
        assert_ne!(a, neues_token());
    }

    /// Schickt eine rohe HTTP-Anfrage und liefert Status und Rumpf.
    fn senden(port: u16, auth: Option<&str>, rumpf: &str) -> (u16, String) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let auth = auth
            .map(|a| format!("Authorization: {a}\r\n"))
            .unwrap_or_default();
        write!(
            s,
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\n{auth}Content-Length: {}\r\nConnection: close\r\n\r\n{rumpf}",
            rumpf.len()
        )
        .unwrap();
        let mut aus = String::new();
        s.read_to_string(&mut aus).unwrap();
        let status = aus[9..12].parse().unwrap();
        let rumpf = aus.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
        (status, rumpf)
    }

    #[test]
    fn echter_server_antwortet_und_stoppt() {
        // Freier Port: erst binden, dann loslassen.
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let server = starten(port, "t0ken").unwrap();
        assert_eq!(server.port(), port);
        // Der Port ist belegt, ein zweiter Start scheitert ehrlich.
        assert!(starten(port, "x").is_err());

        let (status, _) = senden(port, None, "{}");
        assert_eq!(status, 401);
        let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#;
        let (status, rumpf) = senden(port, Some("Bearer t0ken"), init);
        assert_eq!(status, 200);
        let v: serde_json::Value = serde_json::from_str(&rumpf).unwrap();
        assert_eq!(v["result"]["serverInfo"]["name"], "tonfeder");
        let (status, rumpf) = senden(
            port,
            Some("Bearer t0ken"),
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        );
        assert_eq!((status, rumpf.as_str()), (202, ""));
        let (status, rumpf) = senden(port, Some("Bearer t0ken"), "kein json");
        assert_eq!(status, 200);
        assert!(rumpf.contains("-32700"));

        drop(server);
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
        // Sofort wieder auf demselben Port (neues Token, aus/an).
        let wieder = starten(port, "neu").unwrap();
        assert_eq!(senden(port, Some("Bearer neu"), init).0, 200);
        drop(wieder);
    }
}

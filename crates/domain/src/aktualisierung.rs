//! Selbst aktualisieren — die reine Rechnung (nach dem Muster von mcp-quiver).
//!
//! Tonfeder fragt GitHub, welche Fassung veröffentlicht ist, erkennt aus dem
//! eigenen Pfad, wie es installiert ist, und wählt daraus das Paket. Getauscht
//! wird nur, was geprüft werden kann (SHA-256 aus `SHA256SUMS` desselben
//! Releases) und wo Tonfeder schreiben darf. Alles andere bekommt einen
//! Hinweis statt eines Knopfes.
//!
//! | So liegt Tonfeder | Art | Paket |
//! | --- | --- | --- |
//! | `….app/Contents/MacOS/tonfeder` | [`Art::AppBundle`] | `Tonfeder-<v>-macOS-arm64.dmg` |
//! | `%LOCALAPPDATA%\Programs\Tonfeder\Tonfeder.exe` | [`Art::Msi`] | `Tonfeder-<v>-Windows-x64.msi` |
//! | `…\Tonfeder.exe` neben `portable.txt` | [`Art::Portabel`] | `Tonfeder-<v>-Windows-x64-portable.zip` |
//! | `$APPIMAGE` | [`Art::AppImage`] | `Tonfeder-<v>-x86_64.AppImage` |
//! | Programme-Ordner (Inno Setup), `.deb`, Flatpak | [`Art::Fremd`] | nur Hinweis |

use std::cmp::Ordering;
use std::collections::BTreeMap;

/// Die Veröffentlichung.
pub const REPO: &str = "patimweb-labs/tonfeder";
/// So oft fragt Tonfeder nach (Stunden).
pub const ABSTAND_H: u64 = 6;
/// So oft spielt die Automatik **dieselbe** Fassung höchstens ein: kommt sie
/// nicht hoch, holt der Rückfall die alte zurück — ohne Grenze spielte die
/// alte sie gleich wieder ein.
pub const VERSUCHE_MAX: u32 = 2;
/// So groß darf ein Paket höchstens sein.
pub const PAKET_BYTES_MAX: u64 = 512 * 1024 * 1024;

/// Eine Fassung `a.b.c` (ein führendes `v` und ein Anhang `-…` zählen nicht).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fassung(pub u64, pub u64, pub u64);

impl Fassung {
    pub fn lesen(text: &str) -> Option<Fassung> {
        let text = text.trim().trim_start_matches(['v', 'V']);
        let kern = text.split(['-', '+']).next()?;
        let mut teile = kern.split('.');
        let a = teile.next()?.parse().ok()?;
        let b = teile.next()?.parse().ok()?;
        let c = teile.next().unwrap_or("0").parse().ok()?;
        if teile.next().is_some() {
            return None;
        }
        Some(Fassung(a, b, c))
    }
}

impl std::fmt::Display for Fassung {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// Ist `neu` echt neuer als `laufend`? Unlesbares ist nie neuer (kein
/// Rückschritt, kein Tausch auf etwas Unbekanntes).
pub fn neuer(neu: &str, laufend: &str) -> bool {
    match (Fassung::lesen(neu), Fassung::lesen(laufend)) {
        (Some(n), Some(l)) => n.cmp(&l) == Ordering::Greater,
        _ => false,
    }
}

/// Die Fassung aus der Weiterleitung von `releases/latest`
/// (`…/releases/tag/v0.5.0`).
pub fn fassung_aus_weiterleitung(ort: &str) -> Option<Fassung> {
    let tag = ort.trim_end_matches('/').rsplit('/').next()?;
    Fassung::lesen(tag)
}

/// Wie Tonfeder auf diesem Gerät liegt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Art {
    /// macOS-Bündel, getauscht aus dem `.dmg`.
    AppBundle,
    /// Windows-MSI je Benutzer: `msiexec` tauscht, Tonfeder startet danach neu.
    Msi,
    /// Portables Windows-Paket (`.zip`): die `.exe` wird getauscht.
    Portabel,
    /// Linux-AppImage: die Datei wird getauscht.
    AppImage,
    /// Installiert von etwas anderem (Inno Setup für alle, `.deb`, Flatpak,
    /// Entwicklung): das andere aktualisiert.
    Fremd(Fremd),
}

/// Wer sonst aktualisiert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fremd {
    /// Installationsprogramm für alle Benutzer (Programme-Ordner).
    Installationsprogramm,
    /// Paketverwaltung (`.deb`).
    Paketverwaltung,
    /// Flatpak.
    Flatpak,
    /// Unbekannt, etwa `cargo run`.
    Unbekannt,
}

impl Art {
    /// Darf Tonfeder sich hier selbst tauschen?
    pub fn tauschbar(self) -> bool {
        !matches!(self, Art::Fremd(_))
    }
}

/// Was das System über den Ort sagt, an dem Tonfeder läuft. Alles Texte, damit
/// die Rechnung ohne echtes System prüfbar bleibt.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ort {
    /// `macos`, `windows` oder `linux`.
    pub system: String,
    /// Das laufende Programm.
    pub programm: String,
    /// `%LOCALAPPDATA%` (Windows).
    pub lokal: Option<String>,
    /// Liegt `portable.txt` neben dem Programm?
    pub portabel: bool,
    /// `$APPIMAGE` (Linux): der Pfad der AppImage-Datei selbst.
    pub appimage: Option<String>,
    /// `$FLATPAK_ID` gesetzt?
    pub flatpak: bool,
}

/// Die Art aus dem Ort.
pub fn art_erkennen(ort: &Ort) -> Art {
    let pfad = ort.programm.to_lowercase().replace('\\', "/");
    match ort.system.as_str() {
        "macos" => match buendel_von(&ort.programm) {
            Some(_) => Art::AppBundle,
            None => Art::Fremd(Fremd::Unbekannt),
        },
        "windows" => {
            if ort.portabel {
                return Art::Portabel;
            }
            let msi = ort.lokal.as_ref().is_some_and(|lokal| {
                let wurzel = format!(
                    "{}/programs/",
                    lokal
                        .to_lowercase()
                        .replace('\\', "/")
                        .trim_end_matches('/')
                );
                pfad.starts_with(&wurzel)
            });
            if msi {
                Art::Msi
            } else if pfad.contains("/target/") {
                Art::Fremd(Fremd::Unbekannt)
            } else {
                Art::Fremd(Fremd::Installationsprogramm)
            }
        }
        "linux" => {
            if ort.flatpak {
                Art::Fremd(Fremd::Flatpak)
            } else if ort
                .appimage
                .as_deref()
                .is_some_and(|p| p.to_lowercase().ends_with(".appimage"))
            {
                Art::AppImage
            } else if pfad.starts_with("/usr/") || pfad.starts_with("/opt/") {
                Art::Fremd(Fremd::Paketverwaltung)
            } else {
                Art::Fremd(Fremd::Unbekannt)
            }
        }
        _ => Art::Fremd(Fremd::Unbekannt),
    }
}

/// Was getauscht wird: das Bündel (macOS), die AppImage-Datei oder das Programm.
pub fn ziel(art: Art, ort: &Ort) -> String {
    match art {
        Art::AppBundle => buendel_von(&ort.programm).unwrap_or_else(|| ort.programm.clone()),
        Art::AppImage => ort.appimage.clone().unwrap_or_else(|| ort.programm.clone()),
        _ => ort.programm.clone(),
    }
}

/// `…/Tonfeder.app/Contents/MacOS/tonfeder` → `…/Tonfeder.app`.
pub fn buendel_von(programm: &str) -> Option<String> {
    let teile: Vec<&str> = programm.split('/').collect();
    let n = teile.len();
    if n < 4 {
        return None;
    }
    let ok = teile[n - 2].eq_ignore_ascii_case("MacOS")
        && teile[n - 3].eq_ignore_ascii_case("Contents")
        && teile[n - 4].to_lowercase().ends_with(".app");
    ok.then(|| teile[..n - 3].join("/"))
}

/// Der Dateiname des Pakets für diese Art und Fassung (wie die CI ihn baut).
pub fn paketname(art: Art, fassung: Fassung) -> Option<String> {
    let v = fassung;
    match art {
        Art::AppBundle => Some(format!("Tonfeder-{v}-macOS-arm64.dmg")),
        Art::Msi => Some(format!("Tonfeder-{v}-Windows-x64.msi")),
        Art::Portabel => Some(format!("Tonfeder-{v}-Windows-x64-portable.zip")),
        Art::AppImage => Some(format!("Tonfeder-{v}-x86_64.AppImage")),
        Art::Fremd(_) => None,
    }
}

/// `SHA256SUMS` lesen: Name → Prüfsumme (64 Hex-Zeichen, klein). Zeilen, die
/// nicht passen, fallen weg; ein `*` vor dem Namen (Binärmodus) zählt nicht.
pub fn pruefsummen_lesen(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|zeile| {
            let mut teile = zeile.split_whitespace();
            let summe = teile.next()?.to_ascii_lowercase();
            let name = teile.next()?.trim_start_matches('*');
            let gueltig = summe.len() == 64 && summe.chars().all(|c| c.is_ascii_hexdigit());
            (gueltig && ist_dateiname(name)).then(|| (name.to_string(), summe))
        })
        .collect()
}

/// Ein reiner Dateiname, kein Pfad.
pub fn ist_dateiname(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.contains(['/', '\\'])
        && !name.contains("..")
        && !name.starts_with('.')
}

/// Ob und warum es keinen Tausch gibt — die Ansicht macht daraus einen Satz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grund {
    /// Ein anderes Programm aktualisiert Tonfeder.
    Fremd(Fremd),
    /// Der Programmordner ist schreibgeschützt (Geräteverwaltung, Installation
    /// für alle).
    KeinSchreibrecht,
    /// Für diese Installation gibt es im Release kein geprüftes Paket.
    KeinPaket,
}

/// Der Satz, den die Einstellungen statt des Knopfes zeigen.
pub fn hinweis(grund: Grund) -> &'static str {
    match grund {
        Grund::Fremd(Fremd::Installationsprogramm) => {
            "Für alle Benutzer installiert — das neue Setup von GitHub einspielen."
        }
        Grund::Fremd(Fremd::Paketverwaltung) => "Über die Paketverwaltung aktualisieren.",
        Grund::Fremd(Fremd::Flatpak) => "Über Flatpak aktualisieren (flatpak update).",
        Grund::Fremd(Fremd::Unbekannt) => "Diese Fassung aktualisiert sich nicht selbst.",
        Grund::KeinSchreibrecht => {
            "Kein Schreibrecht im Programmordner — die Geräteverwaltung aktualisiert."
        }
        Grund::KeinPaket => "Für diese Installation fehlt ein geprüftes Paket.",
    }
}

/// Was eine Prüfung ergeben hat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Angebot {
    /// Nichts Neueres.
    Aktuell,
    /// Neuer, tauschbar: Paket und Prüfsumme.
    Bereit {
        fassung: Fassung,
        paket: String,
        sha256: String,
    },
    /// Neuer, aber nur ein Hinweis.
    Hinweis { fassung: Fassung, grund: Grund },
}

/// Aus veröffentlichter Fassung, Prüfsummen und Aufstellung das Angebot.
pub fn angebot(
    veroeffentlicht: Fassung,
    laufend: &str,
    art: Art,
    schreibbar: bool,
    summen: &BTreeMap<String, String>,
) -> Angebot {
    if !neuer(&veroeffentlicht.to_string(), laufend) {
        return Angebot::Aktuell;
    }
    let hinweis = |grund| Angebot::Hinweis {
        fassung: veroeffentlicht,
        grund,
    };
    if let Art::Fremd(fremd) = art {
        return hinweis(Grund::Fremd(fremd));
    }
    if !schreibbar {
        return hinweis(Grund::KeinSchreibrecht);
    }
    let Some(paket) = paketname(art, veroeffentlicht) else {
        return hinweis(Grund::KeinPaket);
    };
    match summen.get(&paket) {
        Some(sha256) => Angebot::Bereit {
            fassung: veroeffentlicht,
            paket,
            sha256: sha256.clone(),
        },
        None => hinweis(Grund::KeinPaket),
    }
}

/// Was die Automatik jetzt tun soll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoSchritt {
    Nichts,
    /// Bereit, aber Tonfeder arbeitet gerade (Aufnahme, Gespräch, Erkennung).
    Spaeter,
    Einspielen,
}

/// Eingespielt wird nur, was auch der Knopf tauschen würde, nur wenn der
/// Nutzer es erlaubt, nur im Leerlauf und höchstens [`VERSUCHE_MAX`]-mal je
/// Fassung.
pub fn auto_schritt(angebot: &Angebot, auto_an: bool, muessig: bool, versuche: u32) -> AutoSchritt {
    if !matches!(angebot, Angebot::Bereit { .. }) || !auto_an || versuche >= VERSUCHE_MAX {
        return AutoSchritt::Nichts;
    }
    if !muessig {
        return AutoSchritt::Spaeter;
    }
    AutoSchritt::Einspielen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ort(system: &str, programm: &str) -> Ort {
        Ort {
            system: system.into(),
            programm: programm.into(),
            ..Ort::default()
        }
    }

    #[test]
    fn fassungen_lesen_und_vergleichen() {
        assert_eq!(Fassung::lesen("v0.5.0"), Some(Fassung(0, 5, 0)));
        assert_eq!(Fassung::lesen("1.2"), Some(Fassung(1, 2, 0)));
        assert_eq!(Fassung::lesen("0.6.0-beta.1"), Some(Fassung(0, 6, 0)));
        assert_eq!(Fassung::lesen("quatsch"), None);
        assert_eq!(Fassung::lesen("1.2.3.4"), None);
        assert!(neuer("0.10.0", "0.9.9"));
        assert!(!neuer("0.5.0", "0.5.0"));
        assert!(!neuer("0.4.9", "0.5.0"));
        assert!(!neuer("kaputt", "0.5.0"));
        assert_eq!(
            fassung_aus_weiterleitung(
                "https://github.com/patimweb-labs/tonfeder/releases/tag/v0.5.0"
            ),
            Some(Fassung(0, 5, 0))
        );
        assert_eq!(
            fassung_aus_weiterleitung("https://github.com/x/y/releases"),
            None
        );
    }

    #[test]
    fn art_aus_dem_pfad() {
        assert_eq!(
            art_erkennen(&ort(
                "macos",
                "/Applications/Tonfeder.app/Contents/MacOS/tonfeder"
            )),
            Art::AppBundle
        );
        assert_eq!(
            art_erkennen(&ort("macos", "/Users/p/tonfeder/target/release/tonfeder")),
            Art::Fremd(Fremd::Unbekannt)
        );
        let mut w = ort(
            "windows",
            r"C:\Users\p\AppData\Local\Programs\Tonfeder\Tonfeder.exe",
        );
        w.lokal = Some(r"C:\Users\p\AppData\Local".into());
        assert_eq!(art_erkennen(&w), Art::Msi);
        let mut p = ort("windows", r"D:\Werkzeuge\Tonfeder\Tonfeder.exe");
        assert_eq!(art_erkennen(&p), Art::Fremd(Fremd::Installationsprogramm));
        p.portabel = true;
        assert_eq!(art_erkennen(&p), Art::Portabel);
        let mut a = ort("linux", "/tmp/.mount_TonfeXYZ/usr/bin/tonfeder");
        a.appimage = Some("/home/p/Apps/Tonfeder-0.5.0-x86_64.AppImage".into());
        assert_eq!(art_erkennen(&a), Art::AppImage);
        assert_eq!(
            ziel(Art::AppImage, &a),
            "/home/p/Apps/Tonfeder-0.5.0-x86_64.AppImage"
        );
        assert_eq!(
            art_erkennen(&ort("linux", "/usr/bin/tonfeder")),
            Art::Fremd(Fremd::Paketverwaltung)
        );
        let mut f = ort("linux", "/app/bin/tonfeder");
        f.flatpak = true;
        assert_eq!(art_erkennen(&f), Art::Fremd(Fremd::Flatpak));
    }

    #[test]
    fn buendel_und_paketnamen() {
        assert_eq!(
            buendel_von("/Applications/Tonfeder.app/Contents/MacOS/tonfeder").as_deref(),
            Some("/Applications/Tonfeder.app")
        );
        assert_eq!(buendel_von("/usr/bin/tonfeder"), None);
        let v = Fassung(0, 6, 0);
        assert_eq!(
            paketname(Art::AppBundle, v).as_deref(),
            Some("Tonfeder-0.6.0-macOS-arm64.dmg")
        );
        assert_eq!(
            paketname(Art::Portabel, v).as_deref(),
            Some("Tonfeder-0.6.0-Windows-x64-portable.zip")
        );
        assert_eq!(paketname(Art::Fremd(Fremd::Flatpak), v), None);
    }

    #[test]
    fn pruefsummen_nur_gueltige_zeilen() {
        let a = "a".repeat(64);
        let text = format!(
            "{a}  Tonfeder-0.6.0-Windows-x64.msi\n{a} *Tonfeder-0.6.0-x86_64.AppImage\nkurz  x.dmg\n{a}  ../boese\n"
        );
        let summen = pruefsummen_lesen(&text);
        assert_eq!(summen.len(), 2);
        assert_eq!(summen["Tonfeder-0.6.0-x86_64.AppImage"], a);
    }

    #[test]
    fn angebot_nur_mit_paket_rechten_und_neuerer_fassung() {
        let v = Fassung(0, 6, 0);
        let mut summen = BTreeMap::new();
        summen.insert("Tonfeder-0.6.0-Windows-x64.msi".to_string(), "b".repeat(64));
        assert_eq!(
            angebot(v, "0.6.0", Art::Msi, true, &summen),
            Angebot::Aktuell
        );
        assert!(matches!(
            angebot(v, "0.5.0", Art::Msi, true, &summen),
            Angebot::Bereit { .. }
        ));
        assert_eq!(
            angebot(v, "0.5.0", Art::Msi, false, &summen),
            Angebot::Hinweis {
                fassung: v,
                grund: Grund::KeinSchreibrecht
            }
        );
        assert_eq!(
            angebot(v, "0.5.0", Art::Portabel, true, &summen),
            Angebot::Hinweis {
                fassung: v,
                grund: Grund::KeinPaket
            }
        );
        assert_eq!(
            angebot(v, "0.5.0", Art::Fremd(Fremd::Flatpak), true, &summen),
            Angebot::Hinweis {
                fassung: v,
                grund: Grund::Fremd(Fremd::Flatpak)
            }
        );
    }

    #[test]
    fn jeder_grund_hat_einen_satz() {
        for grund in [
            Grund::Fremd(Fremd::Installationsprogramm),
            Grund::Fremd(Fremd::Paketverwaltung),
            Grund::Fremd(Fremd::Flatpak),
            Grund::Fremd(Fremd::Unbekannt),
            Grund::KeinSchreibrecht,
            Grund::KeinPaket,
        ] {
            assert!(hinweis(grund).ends_with('.'));
        }
    }

    #[test]
    fn automatik_nur_im_leerlauf_und_begrenzt() {
        let bereit = Angebot::Bereit {
            fassung: Fassung(0, 6, 0),
            paket: "p".into(),
            sha256: "c".repeat(64),
        };
        assert_eq!(
            auto_schritt(&bereit, true, true, 0),
            AutoSchritt::Einspielen
        );
        assert_eq!(auto_schritt(&bereit, true, false, 0), AutoSchritt::Spaeter);
        assert_eq!(auto_schritt(&bereit, false, true, 0), AutoSchritt::Nichts);
        assert_eq!(
            auto_schritt(&bereit, true, true, VERSUCHE_MAX),
            AutoSchritt::Nichts
        );
        assert_eq!(
            auto_schritt(&Angebot::Aktuell, true, true, 0),
            AutoSchritt::Nichts
        );
    }
}

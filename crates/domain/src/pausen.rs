//! Sprechpausen in 16-kHz-Mono-Proben finden — reine Rechenlogik ohne Gerät.
//!
//! Während des Diktierens wird die Aufnahme an Sprechpausen in Abschnitte
//! geteilt: ein Abschnitt endet, wo eine Pause beginnt, die lang genug ist,
//! und der nächste beginnt genau dort. So muss beim Loslassen nur noch der
//! letzte, offene Rest erkannt werden statt der ganzen Aufnahme.
//!
//! Alles hier arbeitet auf `f32`-Proben bei 16 kHz mono (die Abtastrate, die
//! die Modelle erwarten) und ist frei von Ein- und Ausgabe. Die Konstanten
//! sind bewusst benannt, damit sie sich messbar abstimmen lassen.

/// Abtastrate, auf die sich alle Zeitangaben beziehen.
pub const RATE: usize = 16_000;

/// Rahmenlänge der Energiemessung.
const RAHMEN_MS: usize = 10;
const RAHMEN: usize = RATE * RAHMEN_MS / 1000;

/// Eine Pause braucht so viele Millisekunden Stille unter der Schwelle.
/// (So kurz, dass auch die ~200 ms langen natürlichen Satzpausen von
/// `say -v Anna` — und echte Sprechpausen — einen Schnitt ergeben.)
pub const MIN_STILLE_MS: usize = 200;

/// Ein Abschnitt muss so viele Sekunden Sprache enthalten, bevor er an einer
/// Pause festgeschrieben wird.
pub const MIN_ABSCHNITT_S: f32 = 4.0;

/// Kommt so lange keine Pause, wird an der leisesten Stelle geschnitten.
pub const MAX_ABSCHNITT_S: f32 = 25.0;

/// Für den Not-Schnitt wird in den letzten so vielen Sekunden die leiseste
/// Stelle gesucht.
const LEISESTE_S: f32 = 3.0;

/// Ein Rahmen zählt als still, wenn seine Energie unter diesem Anteil des
/// gleitenden Pegels liegt. (Niedrig genug, dass wortfinale Laute wie
/// /n/ oder /s/ nicht als Pause gewertet werden.)
const SCHWELLE: f32 = 0.1;

/// Nach einer erkannten Pause wird so viele Millisekunden in die Stille
/// hinein geschnitten, damit das letzte Wort nicht abgeschnitten wird.
const HANGOVER_MS: usize = 100;

/// Über so viele Sekunden wird der gleitende Pegel (Maximum) gemessen.
const PEGEL_S: f32 = 2.0;

/// Energie (RMS) je Rahmen als (Probenindex, RMS).
fn rahmen(proben: &[f32]) -> Vec<(usize, f32)> {
    proben
        .as_chunks::<RAHMEN>()
        .0
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let summe: f32 = r.iter().map(|v| v * v).sum();
            (i * RAHMEN, (summe / r.len() as f32).sqrt())
        })
        .collect()
}

/// Entscheidet, wo in `proben` (16 kHz mono, ab dem letzten Festpunkt) der
/// nächste Abschnitt beginnt.
///
/// * Eine Pause (≥ [`MIN_STILLE_MS`] ms unter [`SCHWELLE`] × gleitendem Pegel)
///   nach mindestens [`MIN_ABSCHNITT_S`] s Sprache → ihr Beginn, etwas in die
///   Stille hineingerückt (Hangover), damit das letzte Wort nicht abgeschnitten wird.
/// * Sonst, ab [`MAX_ABSCHNITT_S`] s, die leiseste Stelle der letzten
///   [`LEISESTE_S`] Sekunden.
/// * Sonst `None` (noch nichts festzuschreiben).
///
/// Der zurückgegebene Index liegt in `0..proben.len()`; der nächste Abschnitt
/// beginnt dort, der vorige endet dort.
pub fn schnitt(proben: &[f32]) -> Option<usize> {
    let r = rahmen(proben);
    if r.len() < 2 {
        return None;
    }
    let fenster = ((PEGEL_S * RATE as f32 / RAHMEN as f32).round() as usize).max(1);
    let min_stille = ((MIN_STILLE_MS as f32 / RAHMEN_MS as f32).round() as usize).max(1);
    let min_abschnitt = (MIN_ABSCHNITT_S * RATE as f32) as usize;

    // Gleitender Pegel: das Maximum der Rahmenenergie im Fenster davor.
    let mut still = vec![false; r.len()];
    for i in 0..r.len() {
        let von = i.saturating_sub(fenster);
        let peg = r[von..=i].iter().map(|(_, e)| *e).fold(0.0f32, f32::max);
        still[i] = r[i].1 <= peg * SCHWELLE;
    }

    // Der erste stille Lauf, der lang genug ist und einen Abschnitt ab
    // `min_abschnitt` Proben ergibt. Ein am Ende noch offener Lauf zählt mit.
    let mut i = 0;
    while i < r.len() {
        if still[i] {
            let von = i;
            while i < r.len() && still[i] {
                i += 1;
            }
            let beginn = r[von].0;
            if i - von >= min_stille && beginn >= min_abschnitt {
                let hangover = HANGOVER_MS * RATE / 1000;
                return Some((beginn + hangover).min(proben.len()));
            }
        } else {
            i += 1;
        }
    }

    // Not-Schnitt: leiseste Stelle der letzten LEISESTE_S Sekunden.
    if proben.len() >= (MAX_ABSCHNITT_S * RATE as f32) as usize {
        let fenster_proben = (LEISESTE_S * RATE as f32) as usize;
        let von = proben.len().saturating_sub(fenster_proben);
        let mut beste: Option<(usize, f32)> = None;
        for &(start, e) in &r {
            if start >= von && beste.is_none_or(|(_, be)| e < be) {
                beste = Some((start, e));
            }
        }
        return beste.map(|(start, _)| start);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ein Ton (`ton`) für `s` Sekunden, dann `s` Sekunden Stille.
    fn ton_und_stille(ton_s: f32, stille_s: f32) -> Vec<f32> {
        let mut p = Vec::new();
        let n = (ton_s * RATE as f32) as usize;
        for i in 0..n {
            p.push((i as f32 * 0.1).sin() * 0.5);
        }
        p.extend(std::iter::repeat_n(0.0, (stille_s * RATE as f32) as usize));
        p
    }

    #[test]
    fn kurze_aufnahme_ohne_pause_schneidet_nicht() {
        // 2 s Ton: zu kurz für einen Abschnitt, keine Pause.
        assert_eq!(schnitt(&ton_und_stille(2.0, 0.0)), None);
    }

    #[test]
    fn pause_nach_laengerem_ton_wird_geschnitten() {
        // 5 s Ton, dann 1 s Stille: Schnitt am Beginn der Stille.
        let p = ton_und_stille(5.0, 1.0);
        let bei = schnitt(&p).expect("Schnitt");
        assert!((bei as f32 - 5.0 * RATE as f32).abs() < RATE as f32);
    }

    #[test]
    fn pause_vor_vier_sekunden_wird_ignoriert() {
        // 2 s Ton, 0.7 s Stille, dann 3 s Ton: die Pause bei 2 s ergibt einen
        // zu kurzen Abschnitt, also kein Schnitt.
        let mut p = ton_und_stille(2.0, 0.7);
        let n = (3.0 * RATE as f32) as usize;
        for i in 0..n {
            p.push((i as f32 * 0.1).sin() * 0.5);
        }
        assert_eq!(schnitt(&p), None);
    }

    #[test]
    fn lange_aufnahme_ohne_pause_schneidet_an_leisester_stelle() {
        // 26 s Dauerton (bewusst ohne Pause): Not-Schnitt innerhalb der
        // letzten 3 s, also bei mindestens 23 s.
        let p = ton_und_stille(26.0, 0.0);
        let bei = schnitt(&p).expect("Not-Schnitt");
        assert!(bei >= 23 * RATE);
        assert!(bei < p.len());
    }

    #[test]
    fn stille_folge_am_ende_zaehlt() {
        // 4.2 s Ton, dann 0.5 s Stille (noch offen am Ende der Aufnahme).
        let p = ton_und_stille(4.2, 0.5);
        assert!(schnitt(&p).is_some());
    }

    #[test]
    fn leer_und_kurz_ohne_panik() {
        assert_eq!(schnitt(&[]), None);
        assert_eq!(schnitt(&[0.0; 100]), None);
    }
}

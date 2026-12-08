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

// --- Gesprächs-Schnitt ---------------------------------------------------
//
// Eigene Regeln für den Mitschnitt eines Gesprächs. Sie unterscheiden sich
// bewusst vom Diktat: ein Abschnitt endet erst an einer längeren Pause
// (Satz- oder Sprecherwechsel), nicht an jeder kleinen Atempause. Die
// Diktat-Konstanten oben bleiben unberührt.

/// Eine Pause von mindestens so vielen Millisekunden beendet einen Abschnitt
/// (Satz- oder Sprecherwechsel).
pub const GESPRAECH_MIN_STILLE_MS: usize = 700;

/// Ein Abschnitt braucht mindestens so viele Sekunden Sprache, bevor er an
/// einer Pause festgeschrieben wird.
pub const GESPRAECH_MIN_ABSCHNITT_S: f32 = 0.8;

/// Kürzere Sprachstücke als so viele Millisekunden sind Geräusche (Räuspern,
/// Tastatur) und werden verworfen.
pub const GESPRAECH_MIN_REDE_MS: usize = 300;

/// Höchstlänge eines Abschnitts; danach wird an der leisesten Stelle geschnitten.
pub const GESPRAECH_MAX_ABSCHNITT_S: f32 = 30.0;

/// Für den Not-Schnitt werden die letzten so vielen Sekunden betrachtet.
const GESPRAECH_LEISESTE_S: f32 = 5.0;

/// Der Not-Schnitt braucht dort eine Pause von mindestens so vielen
/// Millisekunden, damit nie mitten im Wort geschnitten wird.
const GESPRAECH_LEISESTE_STILLE_MS: usize = 300;

/// So viel Stille bleibt am Rand eines Abschnitts erhalten (Kontext für den
/// Erkenner, ohne lange Stillen hineinzugeben).
const GESPRAECH_RAND_MS: usize = 350;

/// Ein Rahmen zählt als still unter diesem Anteil des gleitenden Pegels.
const GESPRAECH_SCHWELLE: f32 = 0.1;

/// Der gleitende Pegel wird über so viele Sekunden gemessen.
const GESPRAECH_PEGEL_S: f32 = 2.0;

/// Das Grundrauschen (leisester Rahmen) wird über so viele Sekunden gemessen.
const GESPRAECH_GRUND_S: f32 = 5.0;

/// Sprache liegt mindestens so viel über dem Grundrauschen (×2 ≈ +6 dB;
/// gemessen an echten Diktaten: ×3 schnitt leise Wortenden ab).
/// Ohne diese Regel galt nach einer Pause über [`GESPRAECH_PEGEL_S`] das
/// Rauschen eines Headsets als Sprache: der gleitende Pegel hatte die Stimme
/// vergessen, und lange Pausen beendeten keinen Abschnitt mehr.
const GESPRAECH_UEBER_GRUND: f32 = 2.0;

/// Ein fertig zugeschnittener Abschnitt als Probenindizes in der übergebenen
/// Folge. `von` ist der Beginn (Stille davor gekürzt, Rand behalten), `bis`
/// das Ende (Stille danach gekürzt, Rand behalten). Immer gilt
/// `von <= bis <= proben.len()`. Ein leeres Stück (`von == bis`) heißt: bis
/// `bis` war nur Geräusch oder Stille — räumen, aber nichts erkennen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GespraechStueck {
    pub von: usize,
    pub bis: usize,
}

/// Stille je Rahmen: unter [`GESPRAECH_SCHWELLE`] × gleitendem Pegel (wie beim
/// Diktat, damit ein leises Mikrofon nicht „alles Stille“ ergibt).
fn gespraech_still(r: &[(usize, f32)]) -> Vec<bool> {
    let fenster = ((GESPRAECH_PEGEL_S * RATE as f32 / RAHMEN as f32).round() as usize).max(1);
    let grund_fenster = ((GESPRAECH_GRUND_S * RATE as f32 / RAHMEN as f32).round() as usize).max(1);
    // Das Lauteste im ganzen offenen Stück: Das Grundrauschen zählt nur, wenn
    // es deutlich darunter liegt (sonst wäre bei Dauerton ohne jede Pause der
    // Ton selbst das „Rauschen“). Die Folge wird bei jedem Takt neu bewertet,
    // sobald Sprache dazukommt, gilt die Pause davor rückwirkend als Stille.
    let lautestes = r.iter().map(|(_, e)| *e).fold(0.0f32, f32::max);
    let mut still = vec![false; r.len()];
    for i in 0..r.len() {
        let von = i.saturating_sub(fenster);
        let peg = r[von..=i].iter().map(|(_, e)| *e).fold(0.0f32, f32::max);
        // Grundrauschen über ein längeres Fenster, nach beiden Seiten: so ist
        // auch der Anfang einer Folge (noch ohne Vergangenheit) richtig bewertet.
        let g_von = i.saturating_sub(grund_fenster);
        let g_bis = (i + grund_fenster).min(r.len() - 1);
        let grund = r[g_von..=g_bis]
            .iter()
            .map(|(_, e)| *e)
            .fold(f32::INFINITY, f32::min);
        let grund_zaehlt = grund * GESPRAECH_UEBER_GRUND <= lautestes * GESPRAECH_SCHWELLE;
        still[i] = r[i].1 <= peg * GESPRAECH_SCHWELLE
            || (grund_zaehlt && r[i].1 <= grund * GESPRAECH_UEBER_GRUND);
    }
    still
}

/// Die leiseste Stelle der letzten [`GESPRAECH_LEISESTE_S`] Sekunden, die in
/// einer Pause von mindestens [`GESPRAECH_LEISESTE_STILLE_MS`] liegt; sonst
/// `None` (dann wird gewartet, statt mitten im Wort zu schneiden).
fn gespraech_leiseste_stelle(r: &[(usize, f32)], still: &[bool]) -> Option<usize> {
    let letzte = r.last().map(|(s, _)| *s).unwrap_or(0);
    let von = letzte.saturating_sub((GESPRAECH_LEISESTE_S * RATE as f32) as usize);
    let min_stille = GESPRAECH_LEISESTE_STILLE_MS / RAHMEN_MS;
    let mut beste: Option<(usize, f32)> = None;
    let mut j = 0;
    while j < still.len() {
        if still[j] {
            let anfang = j;
            while j < still.len() && still[j] {
                j += 1;
            }
            if j - anfang >= min_stille {
                for (delta, &(start, e)) in r[anfang..j].iter().enumerate() {
                    let k = anfang + delta;
                    if start >= von && beste.is_none_or(|(_, be)| e < be) {
                        beste = Some((k, e));
                    }
                }
            }
        } else {
            j += 1;
        }
    }
    beste.map(|(k, _)| k)
}

/// Entscheidet, wo in `proben` (16 kHz mono, ab dem letzten Festpunkt) der
/// nächste Gesprächs-Abschnitt liegt. Anders als [`schnitt`] ist hier das
/// Ergebnis ein ganzes Stück `von..bis`: Stille an den Rändern ist gekürzt.
///
/// * Eine Pause ≥ [`GESPRAECH_MIN_STILLE_MS`] nach mindestens
///   [`GESPRAECH_MIN_ABSCHNITT_S`] s Sprache → Ende des Abschnitts.
/// * Sprachstücke unter [`GESPRAECH_MIN_REDE_MS`] gelten als Geräusch und
///   werden verworfen (der Abschnitt beginnt danach neu).
/// * Sonst, ab [`GESPRAECH_MAX_ABSCHNITT_S`] s, die leiseste Stelle der letzten
///   [`GESPRAECH_LEISESTE_S`] Sekunden, aber nur in einer Pause ≥
///   [`GESPRAECH_LEISESTE_STILLE_MS`] — nie mitten im Wort.
/// * Sonst `None` (noch nichts festzuschreiben).
///
/// Der Aufrufer gibt das Stück `proben[von..bis]` an den Erkenner und verwirft
/// alles vor `bis`.
pub fn gespraech_schnitt(proben: &[f32]) -> Option<GespraechStueck> {
    let r = rahmen(proben);
    if r.len() < 2 {
        return None;
    }
    let still = gespraech_still(&r);
    let min_stille = GESPRAECH_MIN_STILLE_MS / RAHMEN_MS;
    let min_abschnitt_frames =
        (GESPRAECH_MIN_ABSCHNITT_S * 1000.0 / RAHMEN_MS as f32).round() as usize;
    let rand = GESPRAECH_RAND_MS * RATE / 1000;

    // Erster Sprachrahmen (führende Stille überspringen).
    let mut i = (0..still.len()).find(|&j| !still[j])?;
    let mut von_frame = i;
    let mut sprach_frames = 0usize;

    while i < still.len() {
        if !still[i] {
            if sprach_frames == 0 {
                von_frame = i;
            }
            sprach_frames += 1;
            i += 1;
        } else {
            let anfang = i;
            while i < still.len() && still[i] {
                i += 1;
            }
            if i - anfang >= min_stille {
                if sprach_frames >= min_abschnitt_frames {
                    let bis = ((anfang * RAHMEN) + rand).min(proben.len());
                    let von = (von_frame * RAHMEN).saturating_sub(rand).min(bis);
                    return Some(GespraechStueck { von, bis });
                }
                // Zu kurz: Geräusch oder zu kurzer Beitrag — verwerfen.
                sprach_frames = 0;
                von_frame = i;
            }
            // Kurze Innenpause (< MIN_STILLE): der Abschnitt läuft weiter.
        }
    }

    // Not-Schnitt nach Höchstlänge.
    if proben.len() >= (GESPRAECH_MAX_ABSCHNITT_S * RATE as f32) as usize {
        if let Some(bis_frame) = gespraech_leiseste_stelle(&r, &still) {
            let bis = ((bis_frame * RAHMEN) + rand).min(proben.len());
            // Nur kurze Geräusche, oder die laufende Rede beginnt erst nach
            // der leisesten Stelle: bis dorthin ist nichts zu erkennen — ein
            // leeres Stück räumt den Puffer (sonst lag `von` hinter `bis`,
            // und der Mitschnitt stürzte beim Zuschneiden ab).
            let von = if sprach_frames == 0 || von_frame >= bis_frame {
                bis
            } else {
                (von_frame * RAHMEN).saturating_sub(rand).min(bis)
            };
            return Some(GespraechStueck { von, bis });
        }
    }
    None
}

/// Kürzt einen letzten Rest (z. B. beim Beenden) auf die Sprache: führende und
/// folgende Stille weg, [`GESPRAECH_RAND_MS`] Rand bleibt. Unter
/// [`GESPRAECH_MIN_REDE_MS`] Sprache ist es nur ein Geräusch → `None`.
pub fn gespraech_trimmen(proben: &[f32]) -> Option<GespraechStueck> {
    let r = rahmen(proben);
    if r.len() < 2 {
        return None;
    }
    let still = gespraech_still(&r);
    let erster = (0..still.len()).find(|&j| !still[j])?;
    let letzter = (0..still.len()).rev().find(|&j| !still[j])?;
    let sprach_frames = still[erster..=letzter].iter().filter(|s| !**s).count();
    let min_rede = GESPRAECH_MIN_REDE_MS / RAHMEN_MS;
    if sprach_frames < min_rede {
        return None;
    }
    let rand = GESPRAECH_RAND_MS * RATE / 1000;
    Some(GespraechStueck {
        von: (erster * RAHMEN).saturating_sub(rand),
        bis: (((letzter + 1) * RAHMEN) + rand).min(proben.len()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Zufall(u32);
    impl Zufall {
        fn neu(seed: u32) -> Zufall {
            Zufall(seed.wrapping_mul(2_654_435_761) | 1)
        }
        fn zahl(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
        }
    }

    /// 31 s leises Rauschen mit 0,3-s-Geräuschen alle 1,5–2,5 s: genau das
    /// Muster, bei dem der Not-Schnitt `von > bis` lieferte und der
    /// Gesprächsmitschnitt auf dem Mac abstürzte (164 von 200 Seeds).
    fn nur_geraeusche(seed: u32) -> Vec<f32> {
        let mut z = Zufall::neu(seed);
        let mut p: Vec<f32> = (0..RATE * 31).map(|_| z.zahl() * 0.001).collect();
        let mut t = RATE;
        while t + RATE * 3 / 10 < p.len() {
            for i in 0..RATE * 3 / 10 {
                p[t + i] = z.zahl() * 0.3;
            }
            t += RATE * 3 / 2 + (z.zahl().abs() * RATE as f32) as usize;
        }
        p
    }

    #[test]
    fn not_schnitt_nur_geraeusche_liefert_gueltiges_stueck() {
        for seed in 0..200 {
            let p = nur_geraeusche(seed);
            let s = gespraech_schnitt(&p).expect("nach 30 s muss geschnitten werden");
            assert!(s.von <= s.bis && s.bis <= p.len(), "seed {seed}: {s:?}");
            assert!(s.bis > 0, "seed {seed}: Puffer würde nie geräumt");
        }
    }

    #[test]
    fn not_schnitt_rede_nach_der_leisesten_stelle_bleibt_im_rest() {
        // 28 s Geräusche, dann 0,5 s Pause, dann 3 s Rede ohne Pause.
        let mut p = nur_geraeusche(7);
        p.truncate(RATE * 28);
        p.extend(std::iter::repeat_n(0.0005, RATE / 2));
        p.extend((0..RATE * 3).map(|i| (i as f32 * 0.05).sin() * 0.4));
        let s = gespraech_schnitt(&p).expect("Not-Schnitt");
        assert!(s.von <= s.bis && s.bis <= p.len(), "{s:?}");
        // Die Rede beginnt bei 28,5 s und darf nicht abgeschnitten werden.
        assert!(
            s.bis <= RATE * 28 + RATE / 2 + GESPRAECH_RAND_MS * RATE / 1000,
            "{s:?}"
        );
    }

    #[test]
    fn schnitt_und_trimmen_liefern_immer_gueltige_grenzen() {
        for seed in 0..300u32 {
            let mut z = Zufall::neu(seed + 1000);
            let laenge = (z.zahl().abs() * 35.0 * RATE as f32) as usize;
            let mut p = Vec::with_capacity(laenge);
            let mut pegel = 0.0f32;
            for i in 0..laenge {
                if i % (RATE / 5) == 0 {
                    pegel = if z.zahl() > 0.3 {
                        z.zahl().abs() * 0.5
                    } else {
                        0.001
                    };
                }
                p.push(z.zahl() * pegel);
            }
            for s in [gespraech_schnitt(&p), gespraech_trimmen(&p)]
                .into_iter()
                .flatten()
            {
                assert!(s.von <= s.bis && s.bis <= p.len(), "seed {seed}: {s:?}");
            }
        }
    }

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

    // --- Gesprächs-Schnitt ---

    /// Ein Ton (`0.5` Amplitude) für `s` Sekunden.
    fn ton(s: f32) -> Vec<f32> {
        (0..(s * RATE as f32) as usize)
            .map(|i| (i as f32 * 0.1).sin() * 0.5)
            .collect()
    }

    /// `s` Sekunden Stille.
    fn stille(s: f32) -> Vec<f32> {
        vec![0.0; (s * RATE as f32) as usize]
    }

    /// `s` Sekunden leises Rauschen (wie ein Headset in einer Pause), fest
    /// verdrahteter Zufall, damit der Test immer gleich läuft.
    fn rauschen(s: f32, amp: f32) -> Vec<f32> {
        let mut x: u32 = 0x1234_5678;
        (0..(s * RATE as f32) as usize)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((x >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0) * amp
            })
            .collect()
    }

    /// Ton über Rauschen (Stimme im Raum).
    fn ton_mit_rauschen(s: f32) -> Vec<f32> {
        ton(s)
            .iter()
            .zip(rauschen(s, 0.01))
            .map(|(a, b)| a + b)
            .collect()
    }

    #[test]
    fn gespraech_lange_pause_mit_rauschen_trennt_abschnitte() {
        // 2 s Sprache, 3 s Pause mit Rauschen, 2 s Sprache. Vorher galt nach
        // 2 s Pause das Rauschen als Sprache: der zweite Abschnitt begann
        // nahtlos am Ende des ersten (Lücke 0), keine neue Blase.
        let p = zusammen(&[
            ton_mit_rauschen(2.0),
            rauschen(3.0, 0.01),
            ton_mit_rauschen(2.0),
            rauschen(1.0, 0.01),
        ]);
        let erster = gespraech_schnitt(&p).expect("erster Abschnitt");
        assert!(
            erster.bis < (2.4 * RATE as f32) as usize,
            "erster endet nach der Sprache"
        );
        let rest = &p[erster.bis..];
        let zweiter = gespraech_schnitt(rest).expect("zweiter Abschnitt");
        // Die Pause wird übersprungen: der zweite beginnt erst kurz vor der
        // zweiten Sprache (≈ 5 s im Ganzen), nicht direkt nach dem ersten.
        let beginn = erster.bis + zweiter.von;
        assert!(
            beginn > (4.5 * RATE as f32) as usize,
            "zweiter Abschnitt beginnt bei {} s",
            beginn as f32 / RATE as f32
        );
    }

    /// Sekunden in Proben.
    fn sek(s: f32) -> usize {
        (s * RATE as f32) as usize
    }

    /// Der Rand in Proben.
    fn rand() -> usize {
        GESPRAECH_RAND_MS * RATE / 1000
    }

    fn zusammen(teile: &[Vec<f32>]) -> Vec<f32> {
        teile.iter().flatten().copied().collect()
    }

    #[test]
    fn gespraech_pause_unter_700ms_schneidet_nicht() {
        // 2 s Ton, 0,4 s Pause, 2 s Ton: keine 700-ms-Pause, kein Not-Schnitt.
        let p = zusammen(&[ton(2.0), stille(0.4), ton(2.0)]);
        assert_eq!(gespraech_schnitt(&p), None);
    }

    #[test]
    fn gespraech_pause_700ms_beendet_abschnitt() {
        // 2 s Ton, dann 0,8 s Stille: Ende des Abschnitts am Beginn der Stille,
        // der Rand bleibt.
        let p = zusammen(&[ton(2.0), stille(0.8)]);
        let s = gespraech_schnitt(&p).expect("Schnitt");
        assert_eq!(s.von, 0);
        assert_eq!(s.bis, sek(2.0) + rand()); // 2,0 s + Rand
    }

    #[test]
    fn gespraech_kuerzer_als_08s_kein_abschnitt() {
        // 0,5 s Ton, dann 0,8 s Pause: unter der Mindestsprache, kein Abschnitt.
        let p = zusammen(&[ton(0.5), stille(0.8)]);
        assert_eq!(gespraech_schnitt(&p), None);
    }

    #[test]
    fn gespraech_kurzes_geraesch_wird_verworfen() {
        // 0,2 s Geräusch, 0,8 s Pause, dann 2 s Ton, 0,8 s Pause: das Geräusch
        // fällt weg, der Abschnitt beginnt erst beim 2-s-Ton.
        let p = zusammen(&[ton(0.2), stille(0.8), ton(2.0), stille(0.8)]);
        let s = gespraech_schnitt(&p).expect("Schnitt");
        assert_eq!(s.von, sek(1.0) - rand()); // 1,0 s − Rand
        assert_eq!(s.bis, sek(3.0) + rand()); // 3,0 s + Rand
    }

    #[test]
    fn gespraech_stille_am_anfang_wird_gekuerzt() {
        // 1 s Stille, 2 s Ton, 0,8 s Pause: die führende Stille wird bis auf
        // den Rand gekürzt.
        let p = zusammen(&[stille(1.0), ton(2.0), stille(0.8)]);
        let s = gespraech_schnitt(&p).expect("Schnitt");
        assert_eq!(s.von, sek(1.0) - rand());
        assert_eq!(s.bis, sek(3.0) + rand());
    }

    #[test]
    fn gespraech_max_laenge_schneidet_an_leisester_stelle() {
        // 27 s Ton, 0,4 s Stille, 2,6 s Ton = 30 s ohne 700-ms-Pause: Not-Schnitt
        // in der 0,4-s-Stille (leiseste Stelle mit ≥ 300 ms Pause).
        let p = zusammen(&[ton(27.0), stille(0.4), ton(2.6)]);
        let s = gespraech_schnitt(&p).expect("Not-Schnitt");
        assert_eq!(s.von, 0);
        assert_eq!(s.bis, sek(27.0) + rand()); // 27,0 s + Rand
    }

    #[test]
    fn gespraech_trimmen_kuerzt_raender() {
        // 0,5 s Stille, 1,5 s Ton, 0,6 s Stille: Rand bleibt, Rest fällt weg.
        let p = zusammen(&[stille(0.5), ton(1.5), stille(0.6)]);
        let s = gespraech_trimmen(&p).expect("Stück");
        assert_eq!(s.von, sek(0.5) - rand()); // 0,5 s − Rand
        assert_eq!(s.bis, sek(2.0) + rand()); // 2,0 s + Rand
    }

    #[test]
    fn gespraech_trimmen_verwirft_geraesch() {
        assert_eq!(gespraech_trimmen(&ton(0.2)), None);
        assert_eq!(gespraech_trimmen(&[]), None);
        assert_eq!(gespraech_trimmen(&[0.0; 100]), None);
    }

    #[test]
    fn gespraech_leer_und_kurz_ohne_panik() {
        assert_eq!(gespraech_schnitt(&[]), None);
        assert_eq!(gespraech_schnitt(&[0.0; 100]), None);
    }
}

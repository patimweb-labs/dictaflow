//! Echte Probe der globalen Taste unter Windows: Haken anlegen, mit
//! `SendInput` eine Taste drücken und prüfen, dass das Ereignis ankommt.
//! Läuft nur unter Windows (CI auf `windows-latest`). Hintergrund: Unter
//! Windows reagierten weder Push-to-Talk noch „Taste aufnehmen“ — ohne diese
//! Probe war das nur auf echter Hardware zu sehen.
#![cfg(target_os = "windows")]

use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dictaflow_domain::einstellungen::Taste;
use dictaflow_domain::ptt::Ereignis;
use dictaflow_kern::system::{Lauscher, Tasten};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    VK_F9, VK_LCONTROL, VK_LWIN, VK_RCONTROL, VK_RMENU,
};

/// Die Tastatur ist für alle Tests dieselbe: nacheinander, nicht parallel.
static REIHE: Mutex<()> = Mutex::new(());

fn reihe() -> std::sync::MutexGuard<'static, ()> {
    REIHE.lock().unwrap_or_else(|e| e.into_inner())
}

fn druecken(vk: u16, hoch: bool, erweitert: bool) {
    druecken_scan(vk, 0, hoch, erweitert);
}

/// AltGr auf deutscher Tastatur: erst die erfundene linke Strg (Scancode
/// 0x21D), dann die rechte Alt. Der CI-Rechner hat US-Belegung, deshalb wird
/// die erfundene Strg hier von Hand mitgeschickt.
fn altgr(hoch: bool) {
    druecken_scan(VK_LCONTROL, 0x21D, hoch, false);
    druecken(VK_RMENU, hoch, true);
}

fn druecken_scan(vk: u16, scan: u16, hoch: bool, erweitert: bool) {
    let mut flags = if hoch { KEYEVENTF_KEYUP } else { 0 };
    if erweitert {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    let i = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    // SAFETY: eine gültige INPUT-Struktur.
    let n = unsafe { SendInput(1, &i, std::mem::size_of::<INPUT>() as i32) };
    assert_eq!(n, 1, "SendInput abgelehnt");
}

#[test]
fn ptt_taste_kommt_an() {
    let _reihe = reihe();
    let (tx, rx) = channel();
    let tasten = Tasten::starten(Taste::BefehlRechts, tx, Arc::new(|| {})).expect("Tasten");
    std::thread::sleep(Duration::from_millis(300));
    druecken(VK_RCONTROL, false, true);
    std::thread::sleep(Duration::from_millis(100));
    druecken(VK_RCONTROL, true, true);
    let mut runter = false;
    let mut hoch = false;
    while let Ok(e) = rx.recv_timeout(Duration::from_secs(2)) {
        if let Ereignis::Taste { unten, .. } = e {
            if unten {
                runter = true;
            } else {
                hoch = true;
                break;
            }
        }
    }
    drop(tasten);
    assert!(
        runter && hoch,
        "Taste nicht gesehen: runter={runter} hoch={hoch}"
    );
}

#[test]
fn taste_aufnehmen_kommt_an() {
    let _reihe = reihe();
    let (tx, rx) = channel();
    let lauscher = Lauscher::starten(tx, Arc::new(|| {})).expect("Lauscher");
    std::thread::sleep(Duration::from_millis(300));
    druecken(VK_F9, false, false);
    druecken(VK_F9, true, false);
    let gefunden = rx.recv_timeout(Duration::from_secs(2));
    drop(lauscher);
    assert_eq!(gefunden, Ok(Some(Taste::Tastatur(VK_F9))));
}

#[test]
fn altgr_startet_ohne_kuerzel_und_bleibt_bei_wiederholung() {
    let _reihe = reihe();
    let (tx, rx) = channel();
    let tasten = Tasten::starten(Taste::WahlRechts, tx, Arc::new(|| {})).expect("Tasten");
    std::thread::sleep(Duration::from_millis(300));
    altgr(false);
    std::thread::sleep(Duration::from_millis(50));
    // Wiederholung beim Halten: erfundene Strg + Alt erneut „runter“.
    altgr(false);
    std::thread::sleep(Duration::from_millis(50));
    altgr(true);
    let mut ereignisse = Vec::new();
    while let Ok(e) = rx.recv_timeout(Duration::from_millis(800)) {
        ereignisse.push(e);
    }
    drop(tasten);
    // Strg darf für Windows nicht hängen bleiben (verschlucktes Loslassen).
    // SAFETY: liest nur den Tastenzustand.
    let strg = unsafe {
        windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(VK_LCONTROL as i32)
    };
    assert!(strg >= 0, "linke Strg hängt nach AltGr");
    let erstes = ereignisse
        .iter()
        .find(|e| matches!(e, Ereignis::Taste { unten: true, .. }));
    assert!(
        matches!(erstes, Some(Ereignis::Taste { andere: false, .. })),
        "AltGr galt als Kürzel: {ereignisse:?}"
    );
    assert!(
        !ereignisse
            .iter()
            .any(|e| matches!(e, Ereignis::Modifikator)),
        "erfundene Strg brach ab: {ereignisse:?}"
    );
    assert!(
        ereignisse
            .iter()
            .any(|e| matches!(e, Ereignis::Taste { unten: false, .. })),
        "Loslassen fehlt: {ereignisse:?}"
    );
}

#[test]
fn taste_aufnehmen_nimmt_altgr_statt_strg() {
    let _reihe = reihe();
    let (tx, rx) = channel();
    let lauscher = Lauscher::starten(tx, Arc::new(|| {})).expect("Lauscher");
    std::thread::sleep(Duration::from_millis(300));
    altgr(false);
    altgr(true);
    let gefunden = rx.recv_timeout(Duration::from_secs(2));
    drop(lauscher);
    assert_eq!(gefunden, Ok(Some(Taste::WahlRechts)));
}

/// Halten über die Wächter-Zeit hinaus: Die App fragt alle 400 ms, ob die
/// Taste noch unten ist. Vorher kam über `GetAsyncKeyState` „oben“ zurück
/// (die Taste wird verschluckt) und jede Aufnahme endete nach ~0,8 s.
#[test]
fn gehaltene_taste_bleibt_fuer_den_waechter_unten() {
    let _reihe = reihe();
    let (tx, _rx) = channel();
    let tasten = Tasten::starten(Taste::BefehlRechts, tx, Arc::new(|| {})).expect("Tasten");
    std::thread::sleep(Duration::from_millis(300));
    druecken(VK_RCONTROL, false, true);
    for _ in 0..3 {
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(tasten.unten(), Some(true), "Wächter sieht die Taste nicht");
    }
    druecken(VK_RCONTROL, true, true);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(tasten.unten(), Some(false));
    drop(tasten);
}

/// Strg links und Win links sind als `Tastatur(vk)` wählbar: sie müssen als
/// Modifikatoren erkannt und verschluckt werden (die App im Vordergrund sieht
/// sie nicht), der Wächter sieht sie trotzdem unten.
#[test]
fn strg_links_und_win_links_als_tastatur_modifikator() {
    for vk in [VK_LCONTROL, VK_LWIN] {
        let _reihe = reihe();
        let (tx, rx) = channel();
        let tasten = Tasten::starten(Taste::Tastatur(vk), tx, Arc::new(|| {})).expect("Tasten");
        std::thread::sleep(Duration::from_millis(300));
        druecken(vk, false, false);
        for _ in 0..2 {
            std::thread::sleep(Duration::from_millis(400));
            assert_eq!(tasten.unten(), Some(true), "Wächter sieht {vk} nicht");
        }
        druecken(vk, true, false);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(tasten.unten(), Some(false));
        drop(tasten);
        let mut runter = false;
        let mut hoch = false;
        while let Ok(e) = rx.recv_timeout(Duration::from_millis(300)) {
            if let Ereignis::Taste { unten, andere, .. } = e {
                if unten {
                    assert!(!andere, "{vk} galt als Kürzel");
                    runter = true;
                } else {
                    hoch = true;
                }
            }
        }
        assert!(runter && hoch, "{vk}: runter={runter} hoch={hoch}");
    }
}

/// Windows entfernt einen Low-Level-Haken still und für immer, wenn sein
/// Rückruf einmal länger als `LowLevelHooksTimeout` (≤ 1 s) braucht. In der
/// App weckt der Rückruf die Oberfläche (egui-Sperre, beim Zeichnen gehalten)
/// — ein langsames Bild genügte, und danach kam keine Taste mehr an. Hier
/// blockiert das Wecken 1,5 s: alle Tastendrücke müssen trotzdem ankommen.
#[test]
fn langsames_wecken_kostet_keinen_haken() {
    let _reihe = reihe();
    let (tx, rx) = channel();
    let tasten = Tasten::starten(
        Taste::BefehlRechts,
        tx,
        Arc::new(|| std::thread::sleep(Duration::from_millis(1_500))),
    )
    .expect("Tasten");
    std::thread::sleep(Duration::from_millis(300));
    for _ in 0..3 {
        druecken(VK_RCONTROL, false, true);
        std::thread::sleep(Duration::from_millis(150));
        druecken(VK_RCONTROL, true, true);
        std::thread::sleep(Duration::from_millis(300));
    }
    let mut taste = 0;
    while let Ok(e) = rx.recv_timeout(Duration::from_secs(4)) {
        if matches!(e, Ereignis::Taste { .. }) {
            taste += 1;
            if taste == 6 {
                break;
            }
        }
    }
    drop(tasten);
    assert_eq!(taste, 6, "nur {taste} von 6 Ereignissen angekommen");
}

/// Dasselbe für „Taste aufnehmen“: ein langsames Wecken darf den Lauscher
/// nicht taub machen.
#[test]
fn langsames_wecken_kostet_keinen_lauscher() {
    let _reihe = reihe();
    let (tx, rx) = channel();
    let lauscher = Lauscher::starten(
        tx,
        Arc::new(|| std::thread::sleep(Duration::from_millis(1_500))),
    )
    .expect("Lauscher");
    std::thread::sleep(Duration::from_millis(300));
    druecken(VK_F9, false, false);
    druecken(VK_F9, true, false);
    let gefunden = rx.recv_timeout(Duration::from_secs(4));
    drop(lauscher);
    assert_eq!(gefunden, Ok(Some(Taste::Tastatur(VK_F9))));
}

//! Echte Probe der globalen Taste unter Windows: Haken anlegen, mit
//! `SendInput` eine Taste drücken und prüfen, dass das Ereignis ankommt.
//! Läuft nur unter Windows (CI auf `windows-latest`). Hintergrund: Unter
//! Windows reagierten weder Push-to-Talk noch „Taste aufnehmen“ — ohne diese
//! Probe war das nur auf echter Hardware zu sehen.
#![cfg(target_os = "windows")]

use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::Duration;

use dictaflow_domain::einstellungen::Taste;
use dictaflow_domain::ptt::Ereignis;
use dictaflow_kern::system::{Lauscher, Tasten};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    VK_F9, VK_RCONTROL,
};

fn druecken(vk: u16, hoch: bool, erweitert: bool) {
    let mut flags = if hoch { KEYEVENTF_KEYUP } else { 0 };
    if erweitert {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    let i = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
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
    let (tx, rx) = channel();
    let lauscher = Lauscher::starten(tx, Arc::new(|| {})).expect("Lauscher");
    std::thread::sleep(Duration::from_millis(300));
    druecken(VK_F9, false, false);
    druecken(VK_F9, true, false);
    let gefunden = rx.recv_timeout(Duration::from_secs(2));
    drop(lauscher);
    assert_eq!(gefunden, Ok(Some(Taste::Tastatur(VK_F9))));
}

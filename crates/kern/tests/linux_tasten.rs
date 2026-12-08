//! Echte Probe der globalen Taste unter Linux: ein virtuelles uinput-Gerät
//! anlegen, Tasten senden und prüfen, dass sie über /dev/input (evdev) ankommen.
//! Braucht root und das Modul `uinput`; läuft nur in der Linux-CI per `sudo`
//! (`#[ignore]`), nicht im normalen `cargo test`.
#![cfg(target_os = "linux")]

use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dictaflow_domain::einstellungen::Taste;
use dictaflow_domain::ptt::Ereignis;
use dictaflow_kern::system::{Lauscher, Tasten};
use evdev::uinput::{VirtualDevice, VirtualDeviceBuilder};
use evdev::{AttributeSet, EventType, InputEvent, Key};

const KEY_LEFTALT: u16 = 56; // KEY_LEFTALT
const KEY_F9: u16 = 67; // KEY_F9

/// Die Proben laufen nacheinander: Lauscher und Tasten lesen ALLE Geräte unter
/// /dev/input, also auch das virtuelle Gerät der jeweils anderen Probe. Parallel
/// sah der Lauscher sonst die linke Alt-Taste der PTT-Probe statt F9.
static REIHE: Mutex<()> = Mutex::new(());

fn reihe() -> std::sync::MutexGuard<'static, ()> {
    REIHE.lock().unwrap_or_else(|e| e.into_inner())
}

fn geraet() -> VirtualDevice {
    VirtualDeviceBuilder::new()
        .expect("uinput öffnen")
        .name("dictaflow-test")
        .with_keys(&AttributeSet::<Key>::from_iter([
            Key::KEY_LEFTALT,
            Key::KEY_F9,
            Key::KEY_ESC,
        ]))
        .expect("Tasten anmelden")
        .build()
        .expect("Gerät anlegen")
}

fn druecken(g: &mut VirtualDevice, code: u16, unten: bool) {
    g.emit(&[InputEvent::new(
        EventType::KEY,
        code,
        if unten { 1 } else { 0 },
    )])
    .expect("Ereignis senden");
}

#[test]
#[ignore = "braucht root und das Modul uinput (läuft in der Linux-CI mit sudo)"]
fn ptt_taste_kommt_ueber_evdev_an() {
    let _reihe = reihe();
    let mut g = geraet();
    let (tx, rx) = channel();
    let tasten = Tasten::starten(Taste::WahlLinks, tx, Arc::new(|| {})).expect("Tasten");
    std::thread::sleep(Duration::from_millis(300));
    druecken(&mut g, KEY_LEFTALT, true);
    std::thread::sleep(Duration::from_millis(100));
    druecken(&mut g, KEY_LEFTALT, false);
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
    drop(g);
    assert!(
        runter && hoch,
        "Taste nicht gesehen: runter={runter} hoch={hoch}"
    );
}

#[test]
#[ignore = "braucht root und das Modul uinput (läuft in der Linux-CI mit sudo)"]
fn taste_aufnehmen_kommt_ueber_evdev_an() {
    let _reihe = reihe();
    let mut g = geraet();
    let (tx, rx) = channel();
    let lauscher = Lauscher::starten(tx, Arc::new(|| {})).expect("Lauscher");
    std::thread::sleep(Duration::from_millis(300));
    druecken(&mut g, KEY_F9, true);
    druecken(&mut g, KEY_F9, false);
    let gefunden = rx.recv_timeout(Duration::from_secs(2));
    drop(lauscher);
    drop(g);
    assert_eq!(gefunden, Ok(Some(Taste::Tastatur(KEY_F9))));
}

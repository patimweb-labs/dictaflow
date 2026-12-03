//! macOS: AppKit und CoreGraphics über objc2 — dasselbe, was die
//! Swift-Fassung (`PushToTalk.swift`, `WindowChrome.swift`) tat.

use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

use block2::RcBlock;
use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use dictaflow_domain::einstellungen::{Einfuegen, Taste};
use dictaflow_domain::ptt::Ereignis;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSPasteboard, NSPasteboardTypeString,
    NSView, NSWindowButton, NSWorkspace,
};
use objc2_foundation::{NSPoint, NSString};
use unicode_segmentation::UnicodeSegmentation;

use super::Zustellung;
use crate::protokoll;

// MARK: Freigabe

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: core_foundation::dictionary::CFDictionaryRef)
        -> bool;
    fn CGEventSourceFlagsState(state: i32) -> u64;
}

pub fn freigabe() -> bool {
    // SAFETY: reine Abfrage ohne Argumente.
    unsafe { AXIsProcessTrusted() }
}

pub fn freigabe_anfragen() {
    use core_foundation::base::TCFType;
    use core_foundation::boolean::CFBoolean;
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::string::CFString;
    let schluessel = CFString::from_static_string("AXTrustedCheckOptionPrompt");
    let optionen = CFDictionary::from_CFType_pairs(&[(schluessel, CFBoolean::true_value())]);
    // SAFETY: gültiges Wörterbuch, lebt während des Aufrufs.
    let erlaubt = unsafe { AXIsProcessTrustedWithOptions(optionen.as_concrete_TypeRef()) };
    if !erlaubt {
        let _ = std::process::Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
            .spawn();
    }
}

/// Hat DictaFlow die Mikrofonfreigabe? `None`: noch nicht gefragt.
/// AVCaptureDevice `authorizationStatusForMediaType:` mit `AVMediaTypeAudio`
/// („soun“): 0 offen, 1 eingeschränkt, 2 verweigert, 3 erlaubt.
pub fn mikrofon_erlaubt() -> Option<bool> {
    #[link(name = "AVFoundation", kind = "framework")]
    extern "C" {}
    let klasse = objc2::runtime::AnyClass::get(c"AVCaptureDevice")?;
    let art = NSString::from_str("soun");
    let status: isize = unsafe { objc2::msg_send![klasse, authorizationStatusForMediaType: &*art] };
    match status {
        3 => Some(true),
        1 | 2 => Some(false),
        _ => None,
    }
}

pub fn mikrofon_einstellungen() {
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")
        .spawn();
}

// MARK: Systemton

/// Der Systemton (Core-Audio-Taps) folgt in Etappe 1b; bis dahin läuft ein
/// Gespräch nur mit Mikrofon, und die Oberfläche sagt das ehrlich.
pub(crate) fn systemton_hinweis() -> Option<&'static str> {
    Some("Systemton auf dem Mac folgt")
}

pub(crate) fn systemton_oeffnen(
    _geteilt: &std::sync::Arc<std::sync::Mutex<super::SystemtonPuffer>>,
) -> Result<cpal::Stream, String> {
    Err("Systemton auf dem Mac folgt".into())
}

/// Verschiebung der Ortszeit gegen UTC in Sekunden (inkl. Sommerzeit).
pub fn ortsversatz() -> i64 {
    let jetzt = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as libc::time_t)
        .unwrap_or(0);
    // SAFETY: `localtime_r` füllt das übergebene `tm` und liest nur `jetzt`.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&jetzt, &mut tm) }.is_null() {
        return 0;
    }
    tm.tm_gmtoff
}

// MARK: Einfügen

/// Apps, die ein künstliches ⌘V nicht annehmen: Terminals reichen das Einfügen
/// an die Shell weiter. Dort wird Zeichen für Zeichen getippt.
const TIPPEN_BEVORZUGT: &[&str] = &[
    "com.apple.Terminal",
    "com.googlecode.iterm2",
    "dev.warp.Warp",
    "io.alacritty",
    "net.kovidgoyal.kitty",
    "com.mitchellh.ghostty",
    "co.zeit.hyper",
    "com.github.wez.wezterm",
    "dev.herdr.app",
];

fn vordergrund_app() -> Option<String> {
    let ws = NSWorkspace::sharedWorkspace();
    let app = ws.frontmostApplication()?;
    app.bundleIdentifier().map(|s| s.to_string())
}

pub fn zustellen(
    text: &str,
    art: Einfuegen,
    enter: bool,
    ziel: Option<&str>,
    zurueck: bool,
) -> Zustellung {
    let vorher = vordergrund_app();
    if let Some(id) = ziel {
        if !nach_vorn(id) {
            return Zustellung::Fehler(
                "Die Ziel-App ließ sich nicht nach vorn holen — läuft sie noch?".into(),
            );
        }
    }
    let ergebnis = zustellen_hier(text, art, enter);
    if let (Some(_), true, Some(v)) = (ziel, zurueck, vorher.as_deref()) {
        if Some(v) != ziel {
            std::thread::sleep(Duration::from_millis(150));
            let _ = std::process::Command::new("/usr/bin/open")
                .args(["-b", v])
                .status();
        }
    }
    ergebnis
}

fn zustellen_hier(text: &str, art: Einfuegen, enter: bool) -> Zustellung {
    let app = vordergrund_app();
    let tippen = match art {
        Einfuegen::Tippen => true,
        Einfuegen::Einfuegen => false,
        Einfuegen::Automatisch => app
            .as_deref()
            .is_some_and(|b| TIPPEN_BEVORZUGT.contains(&b) || b.starts_with("dev.herdr.")),
    };
    protokoll!(
        "einfuegen: {} in {}",
        if tippen { "tippen" } else { "einfügen" },
        app.as_deref().unwrap_or("?")
    );
    let ergebnis = if tippen {
        tippe(text);
        Zustellung::Getippt
    } else {
        einfuegen(text)
    };
    if enter && ergebnis != Zustellung::Zwischenablage {
        std::thread::sleep(Duration::from_millis(if tippen { 60 } else { 180 }));
        taste_druecken(36, CGEventFlags::empty());
    }
    ergebnis
}

fn quelle() -> Option<CGEventSource> {
    // Private: eine Quelle ohne geerbten Modifikatorzustand. Getippte Zeichen
    // bleiben Zeichen, auch wenn die PTT-Taste noch als „unten“ registriert ist.
    CGEventSource::new(CGEventSourceStateID::Private).ok()
}

fn taste_druecken(code: u16, flags: CGEventFlags) {
    let Some(q) = quelle() else { return };
    for unten in [true, false] {
        if let Ok(e) = CGEvent::new_keyboard_event(q.clone(), code, unten) {
            e.set_flags(flags);
            e.post(CGEventTapLocation::HID);
            std::thread::sleep(Duration::from_millis(12));
        }
    }
}

/// Wartet, bis keine Modifikatortaste mehr gedrückt ist. Die PTT-Taste (oft
/// ein Modifikator wie die rechte ⌘) ist nach dem Loslassen noch einen Moment
/// als „unten“ registriert — getippte Zeichen würden sonst zu Kürzeln.
fn warte_auf_modifikatoren() {
    let anfang = Instant::now();
    // SAFETY: reine Abfrage des globalen Modifikatorzustands (0 = CombinedSessionState).
    while unsafe { CGEventSourceFlagsState(0) } & 0x00FF_0000 != 0
        && anfang.elapsed() < Duration::from_millis(300)
    {
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Zeichen als Unicode-Ereignisse, in kleinen Stücken: Terminals verlieren
/// sonst lange Folgen oder bringen sie durcheinander. Ein bis zwei
/// Graphem-Cluster je Ereignis — ein Cluster wird nie getrennt.
fn tippe(text: &str) {
    warte_auf_modifikatoren();
    let Some(q) = quelle() else { return };
    // Ein Zeichen (Graphem) je Tastendruck: Electron-Apps wie Teams übernehmen
    // aus einem Ereignis mit mehreren Zeichen oft nur das erste. Gepostet wird
    // auf Sitzungsebene, mit Pausen, damit die App jedes Zeichen verarbeitet.
    for zeichen in text.graphemes(true) {
        for unten in [true, false] {
            if let Ok(e) = CGEvent::new_keyboard_event(q.clone(), 0, unten) {
                // Leere Flags je Ereignis: geerbte Modifikatoren sind aus.
                e.set_flags(CGEventFlags::empty());
                e.set_string(zeichen);
                e.post(CGEventTapLocation::Session);
            }
            std::thread::sleep(Duration::from_millis(if unten { 4 } else { 9 }));
        }
    }
}

/// Über die Zwischenablage und ⌘V; der alte Inhalt kommt danach zurück —
/// aber nur, wenn der Nutzer inzwischen nichts Neues kopiert hat.
fn einfuegen(text: &str) -> Zustellung {
    // Wie beim Tippen: ein noch gedrückter Modifikator macht aus ⌘V ein anderes
    // Kürzel. Erst warten, bis alles losgelassen ist, dann einfügen.
    warte_auf_modifikatoren();
    let pb = NSPasteboard::generalPasteboard();
    // SAFETY: Konstante aus AppKit.
    let typ = unsafe { NSPasteboardTypeString };
    let alt = pb.stringForType(typ).map(|s| s.to_string());
    pb.clearContents();
    if !pb.setString_forType(&NSString::from_str(text), typ) {
        return Zustellung::Fehler("Die Zwischenablage ließ sich nicht beschreiben.".into());
    }
    let unsere = pb.changeCount();
    std::thread::sleep(Duration::from_millis(12));
    // Nur Command als Flag — ⌘V und sonst nichts.
    taste_druecken(9, CGEventFlags::CGEventFlagCommand);
    if let Some(alt) = alt {
        // Electron-Apps (Teams & Co.) lesen die Zwischenablage spät; erst nach
        // dieser Ruhe zurücklegen, sonst fügen sie den alten Inhalt ein.
        std::thread::sleep(Duration::from_millis(800));
        if pb.changeCount() == unsere {
            pb.clearContents();
            pb.setString_forType(&NSString::from_str(&alt), typ);
        }
    }
    Zustellung::Eingefuegt
}

// MARK: Globale Taste

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
}

/// Die Modifikator-Flagge einer Modifikatortaste (nach virtuellem Code).
fn flagge_fuer(code: u16) -> Option<NSEventModifierFlags> {
    Some(match code {
        54 | 55 => NSEventModifierFlags::Command,
        56 | 60 => NSEventModifierFlags::Shift,
        57 => NSEventModifierFlags::CapsLock,
        58 | 61 => NSEventModifierFlags::Option,
        59 | 62 => NSEventModifierFlags::Control,
        63 => NSEventModifierFlags::Function,
        _ => return None,
    })
}

fn alle_modifikatoren() -> NSEventModifierFlags {
    NSEventModifierFlags::Command
        | NSEventModifierFlags::Control
        | NSEventModifierFlags::Shift
        | NSEventModifierFlags::Option
        | NSEventModifierFlags::Function
}

fn maske() -> NSEventMask {
    NSEventMask::FlagsChanged
        | NSEventMask::KeyDown
        | NSEventMask::KeyUp
        | NSEventMask::OtherMouseDown
        | NSEventMask::OtherMouseUp
}

/// Installiert einen globalen und einen lokalen Beobachter für `behandeln`.
fn beobachten(
    behandeln: Arc<dyn Fn(&NSEvent) + Send + Sync>,
) -> Option<(Retained<AnyObject>, Retained<AnyObject>)> {
    MainThreadMarker::new()?;
    let b1 = behandeln.clone();
    let global = RcBlock::new(move |e: NonNull<NSEvent>| {
        // SAFETY: AppKit übergibt ein gültiges Ereignis für die Dauer des Aufrufs.
        b1(unsafe { e.as_ref() });
    });
    let b2 = behandeln;
    let lokal = RcBlock::new(move |e: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: wie oben; das Ereignis wird unverändert weitergereicht.
        b2(unsafe { e.as_ref() });
        e.as_ptr()
    });
    // Haupt-Thread geprüft; AppKit hält die Blöcke, solange die Beobachter leben.
    let g = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(maske(), &global)?;
    // SAFETY: der lokale Block gibt das unveränderte Ereignis zurück.
    let l = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(maske(), &lokal) }?;
    Some((g, l))
}

pub struct Tasten {
    taste: Taste,
    _global: Retained<AnyObject>,
    _lokal: Retained<AnyObject>,
    /// Fängt Maustasten und normale Tasten ab, bevor die App im Vordergrund
    /// sie sieht (sonst blättert Maustaste 4 in Teams/Browsern zurück und das
    /// Eingabefeld verliert den Fokus).
    _abfang: Option<Abfang>,
}

/// Ein aktiver Event-Tap im Haupt-Runloop, der die Auslösetaste schluckt.
struct Abfang {
    _tap: core_graphics::event::CGEventTap<'static>,
    _quelle: core_foundation::runloop::CFRunLoopSource,
}

impl Abfang {
    /// Nur für Maustasten und Tasten, die keine Modifikatoren sind — die
    /// tippen etwas bzw. lösen in der App etwas aus.
    fn starten(
        taste: Taste,
        start: Instant,
        unten: Arc<AtomicBool>,
        ziel: Sender<Ereignis>,
        wecken: Arc<dyn Fn() + Send + Sync>,
    ) -> Option<Self> {
        use core_foundation::base::TCFType;
        use core_foundation::runloop::{kCFRunLoopCommonModes, CFRunLoop};
        use core_graphics::event::{
            CGEventTap, CGEventTapOptions, CGEventTapPlacement, CGEventType, EventField,
        };
        use std::sync::atomic::AtomicUsize;

        if taste.ist_modifikator() {
            return None;
        }
        let ereignisse = match taste {
            Taste::Maus(_) => vec![
                CGEventType::OtherMouseDown,
                CGEventType::OtherMouseUp,
                CGEventType::OtherMouseDragged,
            ],
            _ => vec![CGEventType::KeyDown, CGEventType::KeyUp],
        };
        // Der Port, um den Tap nach einer Zeitüberschreitung wieder einzuschalten.
        let port = Arc::new(AtomicUsize::new(0));
        let port_im_rueckruf = port.clone();
        let tap = CGEventTap::new(
            CGEventTapLocation::Session,
            CGEventTapPlacement::HeadInsertEventTap,
            CGEventTapOptions::Default,
            ereignisse,
            move |_proxy, typ, e| {
                if matches!(
                    typ,
                    CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput
                ) {
                    let p = port_im_rueckruf.load(Ordering::SeqCst);
                    if p != 0 {
                        // SAFETY: der Port gehört dem lebenden Tap.
                        unsafe { CGEventTapEnable(p as *mut std::ffi::c_void, true) };
                    }
                    return Some(e.clone());
                }
                let ms = start.elapsed().as_millis() as u64;
                let mods = e.get_flags().bits() & 0x00FF_0000;
                let (eigen, runter) = match (taste, typ) {
                    (
                        Taste::Maus(b),
                        CGEventType::OtherMouseDown
                        | CGEventType::OtherMouseUp
                        | CGEventType::OtherMouseDragged,
                    ) => {
                        let knopf =
                            e.get_integer_value_field(EventField::MOUSE_EVENT_BUTTON_NUMBER) as u16;
                        (knopf == b, matches!(typ, CGEventType::OtherMouseDown))
                    }
                    (t, CGEventType::KeyDown | CGEventType::KeyUp) => {
                        let code =
                            e.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE) as u16;
                        (Some(code) == t.code(), matches!(typ, CGEventType::KeyDown))
                    }
                    _ => (false, false),
                };
                if !eigen {
                    return Some(e.clone());
                }
                let wiederholung = matches!(typ, CGEventType::KeyDown)
                    && e.get_integer_value_field(EventField::KEYBOARD_EVENT_AUTOREPEAT) != 0;
                let ereignis = if matches!(typ, CGEventType::OtherMouseDragged) || wiederholung {
                    None
                } else if runter {
                    if unten.swap(true, Ordering::SeqCst) {
                        None
                    } else {
                        Some(Ereignis::Taste {
                            unten: true,
                            andere: mods != 0,
                            ms,
                        })
                    }
                } else {
                    unten.store(false, Ordering::SeqCst);
                    Some(Ereignis::Taste {
                        unten: false,
                        andere: false,
                        ms,
                    })
                };
                if let Some(x) = ereignis {
                    let _ = ziel.send(x);
                    wecken();
                }
                // Geschluckt: die App im Vordergrund sieht die Taste nie.
                None
            },
        )
        .ok()?;
        port.store(
            tap.mach_port.as_concrete_TypeRef() as usize,
            Ordering::SeqCst,
        );
        let quelle = tap.mach_port.create_runloop_source(0).ok()?;
        // SAFETY: Haupt-Runloop (wir laufen auf dem Haupt-Thread), gemeinsame Modi.
        unsafe { CFRunLoop::get_main().add_source(&quelle, kCFRunLoopCommonModes) };
        tap.enable();
        Some(Self {
            _tap: tap,
            _quelle: quelle,
        })
    }
}

impl Drop for Abfang {
    fn drop(&mut self) {
        use core_foundation::base::TCFType;
        // SAFETY: Port des eigenen Taps; danach nimmt der Runloop nichts mehr an.
        unsafe {
            CGEventTapEnable(
                self._tap.mach_port.as_concrete_TypeRef() as *mut std::ffi::c_void,
                false,
            )
        };
        // SAFETY: dieselbe Quelle, die `starten` dem Haupt-Runloop hinzugefügt hat.
        unsafe {
            core_foundation::runloop::CFRunLoop::get_main().remove_source(
                &self._quelle,
                core_foundation::runloop::kCFRunLoopCommonModes,
            )
        };
    }
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventTapEnable(tap: *mut std::ffi::c_void, an: bool);
}

impl Tasten {
    /// Muss auf dem Haupt-Thread laufen (AppKit). Ohne Bedienungshilfen-Freigabe
    /// meldet der globale Beobachter einfach nichts — macOS sagt es nicht.
    pub fn starten(
        taste: Taste,
        ziel: Sender<Ereignis>,
        wecken: Arc<dyn Fn() + Send + Sync>,
    ) -> Option<Self> {
        let start = Instant::now();
        let unten = Arc::new(AtomicBool::new(false));
        let abfang = Abfang::starten(taste, start, unten.clone(), ziel.clone(), wecken.clone());
        let abgefangen = abfang.is_some();
        let behandeln = move |e: &NSEvent| {
            let ms = start.elapsed().as_millis() as u64;
            let typ = e.r#type();
            let gehalten = unten.load(Ordering::SeqCst);
            let mods = e.modifierFlags().intersection(alle_modifikatoren());
            let ereignis = match taste {
                // Der Tap meldet die Taste selbst; hier nur fremde Tasten beim Halten.
                _ if abgefangen
                    && typ != NSEventType::KeyDown
                    && typ != NSEventType::FlagsChanged =>
                {
                    None
                }
                t if abgefangen && typ == NSEventType::KeyDown && Some(e.keyCode()) == t.code() => {
                    None
                }
                _ if abgefangen && typ == NSEventType::KeyDown => {
                    gehalten.then(|| Ereignis::Tastendruck {
                        escape: e.keyCode() == 53,
                    })
                }
                _ if abgefangen => None,
                Taste::Maus(knopf)
                    if typ == NSEventType::OtherMouseDown || typ == NSEventType::OtherMouseUp =>
                {
                    if e.buttonNumber() as u16 != knopf {
                        None
                    } else {
                        let runter = typ == NSEventType::OtherMouseDown;
                        unten.store(runter, Ordering::SeqCst);
                        Some(Ereignis::Taste {
                            unten: runter,
                            andere: runter && !mods.is_empty(),
                            ms,
                        })
                    }
                }
                t if t.ist_modifikator() && typ == NSEventType::FlagsChanged => {
                    let code = t.code().unwrap_or(0);
                    let eigene = flagge_fuer(code).unwrap_or(NSEventModifierFlags::empty());
                    let andere = !(mods - eigene).is_empty();
                    if e.keyCode() == code {
                        let runter = e.modifierFlags().contains(eigene);
                        unten.store(runter, Ordering::SeqCst);
                        Some(Ereignis::Taste {
                            unten: runter,
                            andere,
                            ms,
                        })
                    } else if gehalten && andere {
                        Some(Ereignis::Modifikator)
                    } else {
                        None
                    }
                }
                t if !t.ist_modifikator()
                    && (typ == NSEventType::KeyDown || typ == NSEventType::KeyUp) =>
                {
                    let code = t.code();
                    let eigene = code.is_some() && Some(e.keyCode()) == code;
                    if eigene && typ == NSEventType::KeyDown {
                        // Die automatische Wiederholung ist kein neues Drücken.
                        if e.isARepeat() {
                            None
                        } else {
                            unten.store(true, Ordering::SeqCst);
                            Some(Ereignis::Taste {
                                unten: true,
                                andere: !mods.is_empty(),
                                ms,
                            })
                        }
                    } else if eigene {
                        unten.store(false, Ordering::SeqCst);
                        Some(Ereignis::Taste {
                            unten: false,
                            andere: false,
                            ms,
                        })
                    } else if typ == NSEventType::KeyDown && gehalten {
                        Some(Ereignis::Tastendruck {
                            escape: e.keyCode() == 53,
                        })
                    } else {
                        None
                    }
                }
                _ if typ == NSEventType::KeyDown && gehalten => Some(Ereignis::Tastendruck {
                    escape: e.keyCode() == 53,
                }),
                _ => None,
            };
            if let Some(x) = ereignis {
                let _ = ziel.send(x);
                wecken();
            }
        };
        let (g, l) = beobachten(Arc::new(behandeln))?;
        protokoll!(
            "ptt: Beobachter für {:?} aktiv (Freigabe: {}, abgefangen: {abgefangen})",
            taste,
            freigabe()
        );
        Some(Self {
            taste,
            _global: g,
            _lokal: l,
            _abfang: abfang,
        })
    }

    /// Laut Fenstersystem — bei Modifikatoren die allgemeine Flagge, nicht das
    /// Links/Rechts-Bit: Fremdtastaturen setzen das nicht immer, und ein falsches
    /// „oben“ würde jede Aufnahme nach einer Sekunde beenden.
    pub fn unten(&self) -> Option<bool> {
        // SAFETY: reine Abfragen; 0 = kCGEventSourceStateCombinedSessionState.
        unsafe {
            Some(match self.taste {
                Taste::Maus(b) => CGEventSourceButtonState(0, b as u32),
                t if t.ist_modifikator() => {
                    let flags = CGEventSourceFlagsState(0);
                    let maske: u64 = match t.code().unwrap_or(0) {
                        54 | 55 => 0x0010_0000,
                        56 | 60 => 0x0002_0000,
                        57 => 0x0001_0000,
                        58 | 61 => 0x0008_0000,
                        59 | 62 => 0x0004_0000,
                        _ => 0x0080_0000,
                    };
                    flags & maske != 0
                }
                t => CGEventSourceKeyState(0, t.code().unwrap_or(0)),
            })
        }
    }
}

impl Drop for Tasten {
    fn drop(&mut self) {
        // SAFETY: die Beobachter stammen aus `addGlobal/LocalMonitor…`.
        unsafe {
            NSEvent::removeMonitor(&self._global);
            NSEvent::removeMonitor(&self._lokal);
        }
    }
}

/// Wartet auf die nächste Taste oder Maustaste (ab der mittleren) und meldet
/// sie; Esc meldet `None`. Solange der Rückgabewert lebt, wird gelauscht.
pub struct Lauscher {
    _global: Retained<AnyObject>,
    _lokal: Retained<AnyObject>,
}

impl Lauscher {
    pub fn starten(
        ziel: Sender<Option<Taste>>,
        wecken: Arc<dyn Fn() + Send + Sync>,
    ) -> Option<Self> {
        let fertig = Arc::new(AtomicBool::new(false));
        let behandeln = move |e: &NSEvent| {
            if fertig.load(Ordering::SeqCst) {
                return;
            }
            let typ = e.r#type();
            let gefunden = if typ == NSEventType::KeyDown && !e.isARepeat() {
                Some(if e.keyCode() == 53 {
                    None
                } else {
                    Some(Taste::aus_code(e.keyCode()))
                })
            } else if typ == NSEventType::FlagsChanged {
                // Nur das Drücken eines Modifikators zählt, nicht das Loslassen.
                let code = e.keyCode();
                flagge_fuer(code)
                    .filter(|f| e.modifierFlags().contains(*f))
                    .map(|_| Some(Taste::aus_code(code)))
            } else if typ == NSEventType::OtherMouseDown && e.buttonNumber() >= 2 {
                Some(Some(Taste::Maus(e.buttonNumber() as u16)))
            } else {
                None
            };
            if let Some(t) = gefunden {
                fertig.store(true, Ordering::SeqCst);
                let _ = ziel.send(t);
                wecken();
            }
        };
        let (g, l) = beobachten(Arc::new(behandeln))?;
        Some(Self {
            _global: g,
            _lokal: l,
        })
    }
}

impl Drop for Lauscher {
    fn drop(&mut self) {
        // SAFETY: wie bei `Tasten`.
        unsafe {
            NSEvent::removeMonitor(&self._global);
            NSEvent::removeMonitor(&self._lokal);
        }
    }
}

// MARK: Fenster

/// Setzt Schließen/Minimieren/Zoomen auf die Mittellinie des Kopfes; AppKit
/// legt sie nach Größenänderungen neu, deshalb jedes Bild aufrufen (billig:
/// nur wenn die Lage abweicht).
pub fn fensterknoepfe(fenster: &dyn raw_window_handle::HasWindowHandle, kopf: f64, einzug: f64) {
    let Ok(griff) = fenster.window_handle() else {
        return;
    };
    let raw_window_handle::RawWindowHandle::AppKit(h) = griff.as_raw() else {
        return;
    };
    // SAFETY: eframe gibt eine gültige NSView des eigenen Fensters.
    let ansicht: &NSView = unsafe { h.ns_view.cast().as_ref() };
    let Some(w) = ansicht.window() else { return };
    if w.styleMask()
        .contains(objc2_app_kit::NSWindowStyleMask::FullScreen)
    {
        return;
    }
    let knoepfe: Vec<_> = [
        NSWindowButton::CloseButton,
        NSWindowButton::MiniaturizeButton,
        NSWindowButton::ZoomButton,
    ]
    .into_iter()
    .filter_map(|k| w.standardWindowButton(k))
    .collect();
    if knoepfe.len() != 3 {
        return;
    }
    let Some(leiste) = (unsafe { knoepfe[0].superview() }) else {
        return;
    };
    let groesse = knoepfe[0].frame().size.height;
    // Oberkante der Leiste in Fensterkoordinaten, Abstand zur Fensteroberkante.
    let lb = leiste.bounds();
    let oben_in_fenster = leiste
        .convertPoint_toView(NSPoint::new(0.0, lb.origin.y + lb.size.height), None)
        .y;
    let fenster_oben = w
        .contentView()
        .map(|v| v.frame().size.height)
        .unwrap_or(0.0);
    let versatz = fenster_oben - oben_in_fenster;
    let mitte_von_oben = kopf / 2.0 - versatz;
    let y = if leiste.isFlipped() {
        mitte_von_oben - groesse / 2.0
    } else {
        lb.size.height - mitte_von_oben - groesse / 2.0
    }
    .round();
    for (i, k) in knoepfe.iter().enumerate() {
        let ziel = NSPoint::new(einzug + i as f64 * 23.0, y);
        let ist = k.frame().origin;
        if (ist.x - ziel.x).abs() > 0.5 || (ist.y - ziel.y).abs() > 0.5 {
            k.setFrameOrigin(ziel);
        }
    }
}

// MARK: Anzeige beim Diktieren

use objc2_app_kit::{
    NSBackingStoreType, NSBox, NSBoxType, NSColor, NSFont, NSLineBreakMode, NSPanel, NSScreen,
    NSTextField, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSRect, NSSize};

use super::AnzeigeFarben;

fn farbe(c: [f32; 4]) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(c[0] as f64, c[1] as f64, c[2] as f64, c[3] as f64)
}

/// Ein nicht aktivierendes Panel wie in der Swift-Fassung: es erscheint über
/// allem, nimmt aber nie den Fokus — die Ziel-App behält die Tastatur.
pub struct Anzeige {
    panel: Retained<NSPanel>,
    flaeche: Retained<NSBox>,
    schein: Retained<NSBox>,
    punkt: Retained<NSBox>,
    titel: Retained<NSTextField>,
    text: Retained<NSTextField>,
    sichtbar: bool,
}

const BREITE: f64 = 400.0;
const HOEHE: f64 = 104.0;

impl Anzeige {
    pub fn neu() -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let rahmen = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(BREITE, HOEHE));
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            mtm.alloc(),
            rahmen,
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        // SAFETY: einfache Eigenschaften des eigenen Panels.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(true);
        panel.setLevel(25); // NSStatusWindowLevel
        panel.setIgnoresMouseEvents(true);
        panel.setHidesOnDeactivate(false);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary,
        );
        let inhalt = panel.contentView()?;
        let box_neu = |r: NSRect| {
            let b = NSBox::initWithFrame(mtm.alloc(), r);
            b.setBoxType(NSBoxType::Custom);
            b.setTitlePosition(objc2_app_kit::NSTitlePosition::NoTitle);
            b
        };
        let flaeche = box_neu(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(BREITE, HOEHE),
        ));
        flaeche.setCornerRadius(18.0);
        flaeche.setBorderWidth(1.0);
        inhalt.addSubview(&flaeche);
        let mitte = NSPoint::new(16.0 + 13.0, HOEHE - 14.0 - 13.0);
        let schein = box_neu(NSRect::new(
            NSPoint::new(mitte.x - 13.0, mitte.y - 13.0),
            NSSize::new(26.0, 26.0),
        ));
        schein.setCornerRadius(13.0);
        schein.setBorderWidth(0.0);
        inhalt.addSubview(&schein);
        let punkt = box_neu(NSRect::new(
            NSPoint::new(mitte.x - 5.0, mitte.y - 5.0),
            NSSize::new(10.0, 10.0),
        ));
        punkt.setCornerRadius(5.0);
        punkt.setBorderWidth(0.0);
        inhalt.addSubview(&punkt);
        let x = 16.0 + 26.0 + 12.0;
        let titel = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        titel.setFont(Some(&NSFont::boldSystemFontOfSize(11.0)));
        titel.setFrame(NSRect::new(
            NSPoint::new(x, HOEHE - 16.0 - 16.0),
            NSSize::new(BREITE - x - 16.0, 16.0),
        ));
        titel.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        inhalt.addSubview(&titel);
        let text = NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm);
        text.setFont(Some(&NSFont::systemFontOfSize(14.0)));
        text.setFrame(NSRect::new(
            NSPoint::new(x, 14.0),
            NSSize::new(BREITE - x - 16.0, 42.0),
        ));
        text.setMaximumNumberOfLines(2);
        text.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        inhalt.addSubview(&text);
        Some(Self {
            panel,
            flaeche,
            schein,
            punkt,
            titel,
            text,
            sichtbar: false,
        })
    }

    /// Zeigt oder aktualisiert die Anzeige. `puls` 0…1 lässt den Schein atmen.
    pub fn zeigen(
        &mut self,
        titel: &str,
        text: &str,
        leer: bool,
        erkennt: bool,
        puls: f32,
        f: &AnzeigeFarben,
    ) {
        self.flaeche.setFillColor(&farbe(f.flaeche));
        self.flaeche.setBorderColor(&farbe(f.rand));
        let p = if erkennt { f.warnung } else { f.akzent };
        self.punkt.setFillColor(&farbe(p));
        let mut s = f.akzent;
        s[3] *= 0.18 * (1.0 - 0.5 * puls);
        self.schein.setFillColor(&farbe(s));
        self.titel.setStringValue(&NSString::from_str(titel));
        self.titel.setTextColor(Some(&farbe(f.titel)));
        self.text.setStringValue(&NSString::from_str(text));
        self.text
            .setTextColor(Some(&farbe(if leer { f.leer } else { f.text })));
        if !self.sichtbar {
            self.sichtbar = true;
            // Unten mittig auf dem Bildschirm mit dem Mauszeiger.
            if let Some(mtm) = MainThreadMarker::new() {
                let zeiger = NSEvent::mouseLocation();
                let schirme = NSScreen::screens(mtm);
                let schirm = schirme
                    .iter()
                    .find(|s| {
                        let r = s.frame();
                        zeiger.x >= r.origin.x
                            && zeiger.x < r.origin.x + r.size.width
                            && zeiger.y >= r.origin.y
                            && zeiger.y < r.origin.y + r.size.height
                    })
                    .or_else(|| NSScreen::mainScreen(mtm));
                if let Some(s) = schirm {
                    let r = s.visibleFrame();
                    self.panel.setFrameOrigin(NSPoint::new(
                        r.origin.x + (r.size.width - BREITE) / 2.0,
                        r.origin.y + 96.0,
                    ));
                }
            }
            self.panel.orderFrontRegardless();
        }
    }

    pub fn verbergen(&mut self) {
        if self.sichtbar {
            self.sichtbar = false;
            self.panel.orderOut(None);
        }
    }
}

// MARK: Ziel-App, Ton, Anmelden

pub fn laufende_apps() -> Vec<(String, String)> {
    let ws = NSWorkspace::sharedWorkspace();
    let mut aus: Vec<(String, String)> = ws
        .runningApplications()
        .iter()
        .filter(|a| a.activationPolicy() == objc2_app_kit::NSApplicationActivationPolicy::Regular)
        .filter_map(|a| {
            let id = a.bundleIdentifier()?.to_string();
            if id == "de.weppelmann.phonondiktat" {
                return None;
            }
            Some((
                a.localizedName()
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| id.clone()),
                id,
            ))
        })
        .collect();
    aus.sort_by_key(|(n, _)| n.to_lowercase());
    aus.dedup_by(|a, b| a.1 == b.1);
    aus
}

/// Holt eine App nach vorn und wartet, bis sie es wirklich ist. Aus dem
/// Hintergrund ignoriert macOS `activate`; `open -b` geht, weil die Bitte dann
/// von LaunchServices kommt (gemessen in der Swift-Fassung).
fn nach_vorn(id: &str) -> bool {
    if vordergrund_app().as_deref() == Some(id) {
        return true;
    }
    let _ = std::process::Command::new("/usr/bin/open")
        .args(["-b", id])
        .status();
    let ende = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < ende {
        std::thread::sleep(Duration::from_millis(40));
        if vordergrund_app().as_deref() == Some(id) {
            // Kurz warten, bis das Fenster den Tastaturfokus hat.
            std::thread::sleep(Duration::from_millis(120));
            return true;
        }
    }
    false
}

pub fn ton(start: bool) {
    let name = if start { "Tink" } else { "Pop" };
    if let Some(t) = objc2_app_kit::NSSound::soundNamed(&NSString::from_str(name)) {
        t.play();
    }
}

pub fn beim_anmelden() -> bool {
    use objc2_service_management::{SMAppService, SMAppServiceStatus};
    // SAFETY: einfache Abfrage des eigenen Anmeldeobjekts.
    unsafe { SMAppService::mainAppService().status() == SMAppServiceStatus::Enabled }
}

pub fn beim_anmelden_setzen(an: bool) -> Result<(), String> {
    use objc2_service_management::SMAppService;
    // SAFETY: Registrieren/Abmelden des eigenen Bündels.
    let dienst = unsafe { SMAppService::mainAppService() };
    let ergebnis = unsafe {
        if an {
            dienst.registerAndReturnError()
        } else {
            dienst.unregisterAndReturnError()
        }
    };
    ergebnis.map_err(|f| f.localizedDescription().to_string())
}

/// Im Dock zeigen (normale App) oder nur in der Menüleiste (Zubehör-App).
pub fn im_dock(zeigen: bool) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
    let politik = if zeigen {
        objc2_app_kit::NSApplicationActivationPolicy::Regular
    } else {
        objc2_app_kit::NSApplicationActivationPolicy::Accessory
    };
    app.setActivationPolicy(politik);
    if zeigen {
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}

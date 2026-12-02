//! PhononCoreML über die Swift-Brücke (`phonon-bruecke/`).

use std::ffi::{c_char, c_void, CStr, CString};
use std::path::Path;
use std::sync::Mutex;

type Fortschritt = extern "C" fn(*mut c_void, *const c_char, f64);

extern "C" {
    fn phonon_laden(
        pfad: *const c_char,
        kontext: *mut c_void,
        fortschritt: Option<Fortschritt>,
        fehler: *mut *mut c_char,
    ) -> *mut c_void;
    fn phonon_erkennen(
        griff: *mut c_void,
        samples: *const f32,
        anzahl: isize,
        text: *mut *mut c_char,
        fehler: *mut *mut c_char,
    ) -> i32;
    fn phonon_freigeben(griff: *mut c_void);
    fn phonon_text_freigeben(text: *mut c_char);
}

/// Übernimmt eine Zeichenkette der Brücke und gibt sie dort frei.
fn nehmen(zeiger: *mut c_char) -> String {
    if zeiger.is_null() {
        return String::new();
    }
    // SAFETY: Die Brücke liefert eine mit strdup erzeugte, nullterminierte Kette.
    let text = unsafe { CStr::from_ptr(zeiger) }
        .to_string_lossy()
        .into_owned();
    // SAFETY: Genau einmal zurückgegeben, danach nicht mehr benutzt.
    unsafe { phonon_text_freigeben(zeiger) };
    text
}

struct Griff(*mut c_void);
// SAFETY: Der Transcriber ist ein Swift-Objekt ohne Thread-Bindung; Aufrufe
// laufen nur unter dem Mutex in `Innen`, also nie gleichzeitig.
unsafe impl Send for Griff {}

pub struct Innen {
    griff: Mutex<Griff>,
}

extern "C" fn melden(kontext: *mut c_void, stufe: *const c_char, wert: f64) {
    // SAFETY: `kontext` zeigt während `phonon_laden` auf die Rückmeldung unten.
    let rueckmeldung = unsafe { &mut *(kontext as *mut &mut dyn FnMut(&str, Option<f32>)) };
    let stufe = unsafe { CStr::from_ptr(stufe) }.to_string_lossy();
    let wert = (wert > 0.0 && wert <= 1.0).then_some(wert as f32);
    rueckmeldung(&stufe, wert);
}

impl Innen {
    pub fn laden(
        ordner: &Path,
        fortschritt: &mut dyn FnMut(&str, Option<f32>),
    ) -> Result<Self, String> {
        let pfad = CString::new(ordner.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        let mut fehler: *mut c_char = std::ptr::null_mut();
        let mut rueckmeldung: &mut dyn FnMut(&str, Option<f32>) = fortschritt;
        // SAFETY: Alle Zeiger leben bis zum Ende des Aufrufs; die Brücke ruft
        // `melden` nur während `phonon_laden`.
        let griff = unsafe {
            phonon_laden(
                pfad.as_ptr(),
                &mut rueckmeldung as *mut _ as *mut c_void,
                Some(melden),
                &mut fehler,
            )
        };
        if griff.is_null() {
            let grund = nehmen(fehler);
            return Err(if grund.is_empty() {
                "unbekannter Fehler".into()
            } else {
                grund
            });
        }
        Ok(Self {
            griff: Mutex::new(Griff(griff)),
        })
    }

    pub fn erkennen(&self, samples: &[f32]) -> Result<String, String> {
        let griff = self
            .griff
            .lock()
            .map_err(|_| "Erkenner blockiert".to_string())?;
        let mut text: *mut c_char = std::ptr::null_mut();
        let mut fehler: *mut c_char = std::ptr::null_mut();
        // SAFETY: `samples` lebt während des Aufrufs; der Griff ist gültig, bis
        // `Innen` fällt, und der Mutex verhindert gleichzeitige Aufrufe.
        let rc = unsafe {
            phonon_erkennen(
                griff.0,
                samples.as_ptr(),
                samples.len() as isize,
                &mut text,
                &mut fehler,
            )
        };
        if rc == 0 {
            Ok(nehmen(text))
        } else {
            Err(nehmen(fehler))
        }
    }
}

impl Drop for Innen {
    fn drop(&mut self) {
        if let Ok(griff) = self.griff.get_mut() {
            // SAFETY: Einmalige Freigabe beim Abbau.
            unsafe { phonon_freigeben(griff.0) };
        }
    }
}

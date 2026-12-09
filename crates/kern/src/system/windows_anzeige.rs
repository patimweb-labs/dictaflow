//! Windows: die kleine Anzeige beim Diktieren als natives Fenster.
//!
//! Die von egui gezeichnete Anzeige taugt unter Windows nicht: winit macht ein
//! mausdurchlässiges Fenster zum Layered-Window, ruft aber nie
//! `SetLayeredWindowAttributes` — Windows zeigt so ein Fenster gar nicht an.
//! Und ist DictaFlow minimiert, zeichnet eframe überhaupt nichts mehr.
//!
//! Darum hier wie auf dem Mac ein eigenes Fenster: Popup ohne Rahmen, immer
//! oben, nie aktiv, für die Maus durchlässig (`WS_EX_TRANSPARENT` plus
//! `HTTRANSPARENT`), gezeichnet mit GDI. Nur APIs, die unter Windows 10 und 11
//! gleich arbeiten: runde Ecken über `SetWindowRgn`, nicht über die DWM-Ecken
//! von Windows 11. Das Fenster gehört dem UI-Thread; dessen Nachrichtenschleife
//! (winit) stellt auch `WM_PAINT` zu, solange DictaFlow minimiert ist.

use std::cell::RefCell;

use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateRoundRectRgn, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, Ellipse, EndPaint,
    FillRect, GetMonitorInfoW, GetStockObject, InvalidateRect, MonitorFromPoint, RoundRect,
    SelectObject, SetBkMode, SetTextColor, SetWindowRgn, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, DT_EDITCONTROL, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE,
    DT_WORDBREAK, FW_NORMAL, FW_SEMIBOLD, HDC, MONITORINFO, MONITOR_DEFAULTTONEAREST, NULL_BRUSH,
    NULL_PEN, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetCursorPos, RegisterClassExW,
    SetLayeredWindowAttributes, SetWindowPos, ShowWindow, CS_HREDRAW, CS_VREDRAW, HTTRANSPARENT,
    HWND_TOPMOST, LWA_ALPHA, MA_NOACTIVATE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_ERASEBKGND,
    WM_MOUSEACTIVATE, WM_NCHITTEST, WM_PAINT, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use super::AnzeigeFarben;
use crate::protokoll;

/// Maße in Punkten (wie auf dem Mac), mit der DPI des Bildschirms skaliert.
const BREITE: f32 = 400.0;
const HOEHE: f32 = 104.0;
const ABSTAND_UNTEN: f32 = 96.0;
const ECKE: f32 = 18.0;

/// Was gezeichnet wird; `WM_PAINT` liest es (nur der UI-Thread).
struct Bild {
    titel: Vec<u16>,
    text: Vec<u16>,
    leer: bool,
    erkennt: bool,
    puls: f32,
    farben: AnzeigeFarben,
    skala: f32,
}

thread_local! {
    static BILD: RefCell<Option<Bild>> = const { RefCell::new(None) };
}

fn breit(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// sRGB 0…1 → `COLORREF` (0x00BBGGRR); Alpha zählt hier nicht.
fn farbe(c: [f32; 3]) -> COLORREF {
    let k = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    k(c[0]) | (k(c[1]) << 8) | (k(c[2]) << 16)
}

/// `oben` mit seinem Alpha über `unten` gelegt (GDI kennt kein Alpha).
fn ueber(oben: [f32; 4], unten: [f32; 4]) -> [f32; 3] {
    let a = oben[3].clamp(0.0, 1.0);
    [
        oben[0] * a + unten[0] * (1.0 - a),
        oben[1] * a + unten[1] * (1.0 - a),
        oben[2] * a + unten[2] * (1.0 - a),
    ]
}

fn px(v: f32, skala: f32) -> i32 {
    (v * skala).round() as i32
}

pub struct Anzeige {
    hwnd: HWND,
    sichtbar: bool,
}

impl Anzeige {
    pub fn neu() -> Option<Self> {
        let klasse = breit("DictaFlowAnzeige");
        // SAFETY: Klasse und Fenster gehören diesem Prozess; alle Zeiger leben
        // über den Aufruf hinaus (`klasse`, `titel`).
        unsafe {
            let modul = GetModuleHandleW(std::ptr::null());
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(anzeige_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: modul,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: klasse.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            // 0 heißt auch „gibt es schon“ — dann scheitert notfalls CreateWindowExW.
            RegisterClassExW(&wc);
            let titel = breit("DictaFlow Anzeige");
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE,
                klasse.as_ptr(),
                titel.as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                modul,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                protokoll::schreiben("anzeige: Fenster ließ sich nicht anlegen");
                return None;
            }
            // Ohne diesen Aufruf zeigt Windows ein Layered-Window nie an.
            SetLayeredWindowAttributes(hwnd, 0, 240, LWA_ALPHA);
            protokoll::schreiben("anzeige: natives Fenster bereit");
            Some(Self {
                hwnd,
                sichtbar: false,
            })
        }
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
        let skala = if self.sichtbar {
            BILD.with(|b| b.borrow().as_ref().map_or(1.0, |b| b.skala))
        } else {
            self.platzieren()
        };
        BILD.with(|b| {
            *b.borrow_mut() = Some(Bild {
                titel: titel.encode_utf16().collect(),
                text: text.encode_utf16().collect(),
                leer,
                erkennt,
                puls,
                farben: *f,
                skala,
            })
        });
        // SAFETY: eigenes Fenster.
        unsafe {
            if !self.sichtbar {
                self.sichtbar = true;
                let alpha = (f.flaeche[3].clamp(0.0, 1.0) * 255.0).round() as u8;
                SetLayeredWindowAttributes(self.hwnd, 0, alpha, LWA_ALPHA);
            }
            InvalidateRect(self.hwnd, std::ptr::null(), 0);
        }
    }

    /// Unten mittig auf dem Bildschirm mit dem Mauszeiger; liefert die Skala.
    fn platzieren(&self) -> f32 {
        // SAFETY: Abfragen des Systems und Setzen des eigenen Fensters.
        unsafe {
            let mut zeiger = POINT { x: 0, y: 0 };
            GetCursorPos(&mut zeiger);
            let schirm = MonitorFromPoint(zeiger, MONITOR_DEFAULTTONEAREST);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            let (mut dx, mut dy) = (96u32, 96u32);
            let skala =
                if GetDpiForMonitor(schirm, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) == 0 && dx > 0 {
                    dx as f32 / 96.0
                } else {
                    1.0
                };
            let arbeit = if GetMonitorInfoW(schirm, &mut info) != 0 {
                info.rcWork
            } else {
                RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                }
            };
            let (b, h) = (px(BREITE, skala), px(HOEHE, skala));
            let x = arbeit.left + (arbeit.right - arbeit.left - b) / 2;
            let y = arbeit.bottom - px(ABSTAND_UNTEN, skala) - h;
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                x,
                y,
                b,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let e = px(ECKE * 2.0, skala);
            // Das System übernimmt die Region; nicht selbst freigeben.
            SetWindowRgn(self.hwnd, CreateRoundRectRgn(0, 0, b + 1, h + 1, e, e), 1);
            skala
        }
    }

    pub fn verbergen(&mut self) {
        if self.sichtbar {
            self.sichtbar = false;
            // SAFETY: eigenes Fenster.
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        }
    }
}

impl Drop for Anzeige {
    fn drop(&mut self) {
        // SAFETY: eigenes Fenster, danach nicht mehr benutzt.
        unsafe { DestroyWindow(self.hwnd) };
    }
}

unsafe extern "system" fn anzeige_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            malen(hwnd);
            0
        }
        WM_ERASEBKGND => 1,
        // Klicks gehen an das Fenster darunter.
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

/// Zeichnet doppelt gepuffert, damit der Puls nicht flackert.
unsafe fn malen(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    let (w, h) = (rc.right, rc.bottom);
    if w > 0 && h > 0 {
        let mem = CreateCompatibleDC(hdc);
        let bmp = CreateCompatibleBitmap(hdc, w, h);
        let alt = SelectObject(mem, bmp);
        BILD.with(|b| {
            if let Some(b) = b.borrow().as_ref() {
                bild_malen(mem, &rc, b);
            }
        });
        BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
        SelectObject(mem, alt);
        DeleteObject(bmp);
        DeleteDC(mem);
    }
    EndPaint(hwnd, &ps);
}

unsafe fn bild_malen(dc: HDC, rc: &RECT, b: &Bild) {
    let f = &b.farben;
    let s = b.skala;
    let grund = [f.flaeche[0], f.flaeche[1], f.flaeche[2], 1.0];
    let pinsel = CreateSolidBrush(farbe(ueber(grund, grund)));
    FillRect(dc, rc, pinsel);
    DeleteObject(pinsel);

    // Rand.
    let stift = CreatePen(PS_SOLID, px(1.0, s).max(1), farbe(ueber(f.rand, grund)));
    let alt_stift = SelectObject(dc, stift);
    let alt_pinsel = SelectObject(dc, GetStockObject(NULL_BRUSH));
    let e = px(ECKE * 2.0, s);
    RoundRect(dc, 0, 0, rc.right, rc.bottom, e, e);
    SelectObject(dc, GetStockObject(NULL_PEN));

    // Pulsierender Punkt mit Schein.
    let (cx, cy) = (16.0 + 13.0, 14.0 + 13.0);
    let kreis = |r: f32, c: [f32; 3]| {
        let p = CreateSolidBrush(farbe(c));
        SelectObject(dc, p);
        Ellipse(
            dc,
            px(cx - r, s),
            px(cy - r, s),
            px(cx + r, s),
            px(cy + r, s),
        );
        SelectObject(dc, GetStockObject(NULL_BRUSH));
        DeleteObject(p);
    };
    let mut schein = f.akzent;
    schein[3] *= 0.18 * (1.0 - 0.5 * b.puls);
    kreis(13.0 * (0.9 + 0.25 * b.puls), ueber(schein, grund));
    let punkt = if b.erkennt { f.warnung } else { f.akzent };
    kreis(5.0, ueber(punkt, grund));
    SelectObject(dc, alt_pinsel);
    SelectObject(dc, alt_stift);
    DeleteObject(stift);

    // Texte in der Systemschrift, wie das Panel auf dem Mac.
    SetBkMode(dc, TRANSPARENT as i32);
    let x = 16.0 + 26.0 + 12.0;
    let schrift = |groesse: f32, gewicht: u32| {
        let name = breit("Segoe UI");
        CreateFontW(
            -px(groesse, s),
            0,
            0,
            0,
            gewicht as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            DEFAULT_PITCH as u32,
            name.as_ptr(),
        )
    };
    let text = |inhalt: &[u16], r: RECT, groesse: f32, gewicht: u32, c: [f32; 4], art: u32| {
        if inhalt.is_empty() {
            return;
        }
        let font = schrift(groesse, gewicht);
        let alt = SelectObject(dc, font);
        SetTextColor(dc, farbe(ueber(c, grund)));
        let mut r = r;
        DrawTextW(dc, inhalt.as_ptr(), inhalt.len() as i32, &mut r, art);
        SelectObject(dc, alt);
        DeleteObject(font);
    };
    let rechts = rc.right - px(16.0, s);
    text(
        &b.titel,
        RECT {
            left: px(x, s),
            top: px(16.0, s),
            right: rechts,
            bottom: px(34.0, s),
        },
        11.0,
        FW_SEMIBOLD,
        f.titel,
        DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
    text(
        &b.text,
        RECT {
            left: px(x, s),
            top: px(36.0, s),
            right: rechts,
            bottom: rc.bottom - px(12.0, s),
        },
        14.0,
        FW_NORMAL,
        if b.leer { f.leer } else { f.text },
        DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn farbe_ist_bgr() {
        assert_eq!(farbe([1.0, 0.0, 0.0]), 0x0000FF);
        assert_eq!(farbe([0.0, 0.0, 1.0]), 0xFF0000);
    }

    #[test]
    fn ueber_mischt_mit_alpha() {
        let c = ueber([1.0, 1.0, 1.0, 0.25], [0.0, 0.0, 0.0, 1.0]);
        assert!((c[0] - 0.25).abs() < 1e-6);
    }
}

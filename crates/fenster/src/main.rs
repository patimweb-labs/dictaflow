//! DictaFlow — Diktieren, lokal. Ein Fenster für macOS, Linux und Windows.

// Release-Builds laufen unter Windows ohne Konsolenfenster.
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use dictaflow_fenster::logik::App;
use dictaflow_fenster::modell::Plattform;
use dictaflow_oberflaeche::egui;

struct Fenster(App);

impl eframe::App for Fenster {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.0.takt(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.0.zeichnen(ui);
        self.0.bild_pruefen(ui.ctx());
        if cfg!(target_os = "macos") {
            dictaflow_kern::system::fensterknoepfe(
                frame,
                dictaflow_oberflaeche::thema::SIZE_KOPF as f64,
                dictaflow_oberflaeche::thema::SIZE_AMPEL_ABSTAND as f64,
            );
        }
    }
}

fn main() -> eframe::Result {
    // Ein Absturz (Panik) im Hauptthread beendet die App ohne Absturzbericht;
    // aus dem Finder/Startmenü gestartet geht stderr verloren. Deshalb Ort und
    // Meldung ins Protokoll — nie Audio oder Text, nur was der Code meldet.
    let vorher = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let meldung = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let ort = info
            .location()
            .map(|o| format!("{}:{}", o.file(), o.line()))
            .unwrap_or_default();
        let faden = std::thread::current().name().unwrap_or("?").to_string();
        dictaflow_kern::protokoll::schreiben(&format!("panik in {faden} bei {ort}: {meldung}"));
        vorher(info);
    }));
    let args: Vec<String> = std::env::args().collect();
    // `dictaflow --toggle`: an ein Tastenkürzel des Desktops binden.
    if args.iter().any(|a| a == "--toggle") {
        if dictaflow_kern::einzeln::senden("toggle") {
            return Ok(());
        }
        eprintln!("DictaFlow läuft nicht.");
        std::process::exit(1);
    }
    // Läuft schon eine? Dann nur nach vorn holen.
    if dictaflow_kern::einzeln::senden("zeigen") {
        return Ok(());
    }
    let plattform = if cfg!(target_os = "macos") {
        Plattform::Mac
    } else if cfg!(target_os = "windows") {
        Plattform::Windows
    } else {
        Plattform::Linux
    };
    // Mac: das Icon so, wie macOS es im Dock zeigt (Scripts/dock-icon.swift) —
    // ohne Fenstersymbol setzt eframe sein eigenes Logo. Linux/Windows: die Kachel.
    let symbol = match plattform {
        Plattform::Mac => {
            eframe::icon_data::from_png_bytes(include_bytes!("../../oberflaeche/icons/dock.png"))
                .ok()
        }
        _ => {
            eframe::icon_data::from_png_bytes(include_bytes!("../../oberflaeche/icons/appicon.png"))
                .ok()
        }
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("DictaFlow")
        .with_app_id("com.patimweb.DictaFlow")
        .with_inner_size([1080.0, 700.0])
        .with_min_inner_size([960.0, 620.0])
        .with_drag_and_drop(true);
    if let Some(s) = symbol {
        viewport = viewport.with_icon(s);
    }
    viewport = match plattform {
        // Inhalt bis unter die Titelleiste, Knöpfe bleiben nativ.
        Plattform::Mac => viewport
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false),
        // Eigene Knöpfe im Kopf, wie im Rest des Fensters gezeichnet.
        Plattform::Linux | Plattform::Windows => viewport.with_decorations(false),
    };
    // 4× MSAA: glättet auch die selbstgezeichneten Verläufe (Kugel, Welle).
    #[allow(unused_mut)]
    let mut optionen = eframe::NativeOptions {
        viewport,
        multisampling: 4,
        ..Default::default()
    };
    // Linux: über XWayland, damit Schließen in den Infobereich wie auf dem Mac
    // geht (siehe `system::x11_bevorzugen`).
    #[cfg(target_os = "linux")]
    if dictaflow_kern::system::x11_bevorzugen() {
        optionen.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::x11::EventLoopBuilderExtX11;
            b.with_x11();
        }));
    }
    eframe::run_native(
        "DictaFlow",
        optionen,
        Box::new(move |cc| Ok(Box::new(Fenster(App::neu(&cc.egui_ctx, plattform))))),
    )
}

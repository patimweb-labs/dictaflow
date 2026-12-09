//! Rendert alle Szenen als PNG nach `target/vorschau/` (zum Vergleich mit
//! der Swift-Fassung) und prüft nebenbei, dass jede Szene ohne Panik zeichnet.
//! `cargo test -p dictaflow-fenster --test vorschau -- --nocapture`

use dictaflow_domain::katalog::Motor;
use dictaflow_fenster::modell::Plattform;
use dictaflow_fenster::{ansicht, vorschau};
use dictaflow_oberflaeche::thema::{self, Thema};

fn rendern(plattform: Plattform, motor: Motor, ordner: &str, ppp: f32) {
    let ziel = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/vorschau")
        .join(ordner);
    std::fs::create_dir_all(&ziel).unwrap();
    for (name, modell, dunkel) in vorschau::szenen(plattform, motor) {
        let thema = if dunkel { Thema::Dunkel } else { Thema::Hell };
        let mut eingerichtet = false;
        // „…-schmal“: die kleinste Fenstergröße (min_inner_size in main.rs).
        let groesse = if name.ends_with("-schmal") {
            dictaflow_oberflaeche::egui::vec2(960.0, 620.0)
        } else {
            dictaflow_oberflaeche::egui::vec2(1080.0, 700.0)
        };
        let mut h = egui_kittest::Harness::builder()
            .with_size(groesse)
            .with_pixels_per_point(ppp)
            .build_ui(move |ui| {
                if !eingerichtet {
                    dictaflow_oberflaeche::einrichten(ui.ctx());
                    eingerichtet = true;
                }
                thema::anwenden(ui.ctx(), thema);
                let _ = ansicht::zeichnen(ui, &modell, thema.farben());
            });
        h.run_steps(4);
        let bild = h.render().expect("rendern");
        bild.save(ziel.join(format!("{name}.png"))).unwrap();
    }
}

#[test]
fn vorschau_mac() {
    rendern(Plattform::Mac, Motor::Phonon, "mac", 2.0);
    rendern(Plattform::Mac, Motor::Phonon, "mac-1x", 1.0);
}

#[test]
fn vorschau_linux() {
    rendern(Plattform::Linux, Motor::Onnx, "linux", 2.0);
}

#[test]
fn vorschau_windows() {
    rendern(Plattform::Windows, Motor::Onnx, "windows", 2.0);
}

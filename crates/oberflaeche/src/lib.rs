//! Der Bausatz des DictaFlow-Fensters: Themes aus den Token-Dateien,
//! eingebettete Schrift (Inter Tight), Icons (Lucide) und Bausteine.
//! Kennt weder Aufnahme noch Modell — nur Aussehen.

pub mod bausteine;
pub mod icons;
pub mod thema;

pub use egui;

/// Einmal beim Start: Schrift und Bildlader.
pub fn einrichten(ctx: &egui::Context) {
    thema::schriften(ctx);
    egui_extras::install_image_loaders(ctx);
}

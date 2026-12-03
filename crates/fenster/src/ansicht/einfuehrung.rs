//! Einführung: Modell wählen und laden, Fortschritt, Vorbereiten, Startfehler.

use dictaflow_domain::katalog::{self, Motor};
use dictaflow_oberflaeche::bausteine::{self, drehen, fortschritt, knopf, orb, Knopfart};
use dictaflow_oberflaeche::egui::{self, vec2, Sense, Ui};
use dictaflow_oberflaeche::icons::Icon;
use dictaflow_oberflaeche::thema::{self, schrift, Farben};

use crate::aktion::Aktion;
use crate::ansicht::wahl;
use crate::modell::{Modell, MotorStatus, Plattform};

pub fn zeichnen(ui: &mut Ui, m: &Modell, f: &Farben, a: &mut Vec<Aktion>) {
    let rest = ui.available_rect_before_wrap();
    let mut u = ui.new_child(egui::UiBuilder::new().max_rect(rest));
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(&mut u, |ui| {
            let breite = ui.available_width();
            let spalte = 460.0_f32.min(breite - 48.0);
            // Senkrecht mittig, wenn Platz ist.
            let geschaetzt = 120.0 + 22.0 + 90.0 + 80.0 + 300.0;
            ui.add_space(((rest.height() - geschaetzt) / 2.0).max(32.0));
            ui.vertical_centered(|ui| {
                ui.set_max_width(spalte);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                orb(ui, f);
                ui.add_space(22.0);
                ueberschrift(ui, m, f, spalte);
                ui.add_space(10.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(untertitel(m))
                            .font(schrift(14.0))
                            .color(f.text_muted)
                            .line_height(Some(20.0)),
                    )
                    .wrap(),
                );
                ui.add_space(24.0);
                inhalt(ui, m, f, a);
            });
            ui.add_space(32.0);
        });
}

fn ort(m: &Modell) -> &'static str {
    match m.plattform {
        Plattform::Mac => "diesem Mac.",
        Plattform::Windows => "diesem PC.",
        Plattform::Linux => "diesem Rechner.",
    }
}

fn ueberschrift(ui: &mut Ui, m: &Modell, f: &Farben, breite: f32) {
    let font = thema::schrift(thema::FONT_SIZE_HELD);
    let mut job = egui::text::LayoutJob::default();
    let normal = egui::TextFormat {
        font_id: font.clone(),
        color: f.text_default,
        line_height: Some(40.0),
        ..Default::default()
    };
    let akzent = egui::TextFormat {
        color: f.akzent_normal,
        ..normal.clone()
    };
    if matches!(m.status, MotorStatus::StartFehler(_)) {
        job.append("Das Modell ", 0.0, normal);
        job.append("startet nicht.", 0.0, akzent);
    } else {
        job.append("Dein Diktat bleibt ", 0.0, normal);
        job.append(&format!("auf {}", ort(m)), 0.0, akzent);
    }
    job.wrap.max_width = breite;
    job.halign = egui::Align::Center;
    ui.add(egui::Label::new(job));
}

fn untertitel(m: &Modell) -> String {
    let wo = if m.modell().motor == Motor::Phonon {
        "auf der Neural Engine"
    } else {
        "auf diesem Rechner"
    };
    match &m.status {
        MotorStatus::StartFehler(_) => "Beim Start des Modells ist etwas schiefgegangen. Meist hilft es, das Modell neu zu laden.".into(),
        MotorStatus::Startet { .. } if m.modell().motor == Motor::Phonon => "Das Modell wird für die Neural Engine vorbereitet. Beim ersten Mal dauert das etwa eine Minute.".into(),
        MotorStatus::Startet { .. } => "Das Modell wird gestartet. Das dauert ein paar Sekunden.".into(),
        _ => format!("Das Modell läuft komplett lokal {wo}. Einmal laden – danach braucht DictaFlow kein Internet mehr."),
    }
}

fn inhalt(ui: &mut Ui, m: &Modell, f: &Farben, a: &mut Vec<Aktion>) {
    match &m.status {
        MotorStatus::StartFehler(grund) => {
            ui.label(
                egui::RichText::new(grund)
                    .font(schrift(11.0))
                    .color(f.text_faint),
            );
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let b = 150.0 + 160.0;
                ui.add_space((ui.available_width() - b).max(0.0) / 2.0);
                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                if knopf(ui, f, Knopfart::Geist, None, "Erneut versuchen", true).clicked() {
                    a.push(Aktion::MotorNeuStarten);
                }
                if knopf(ui, f, Knopfart::Haupt, None, "Modell neu laden", true).clicked() {
                    a.push(Aktion::ModellNeuLaden);
                }
            });
        }
        MotorStatus::Download { anteil, text } => {
            let b = 400.0_f32.min(ui.available_width());
            ui.allocate_ui(vec2(b, 40.0), |ui| {
                fortschritt(ui, f, *anteil, b, 6.0);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{} · {text}", m.modell().titel))
                            .font(schrift(11.0))
                            .color(f.text_faint),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if knopf(ui, f, Knopfart::GeistKlein, None, "Abbrechen", true).clicked() {
                            a.push(Aktion::DownloadAbbrechen);
                        }
                    });
                });
            });
        }
        MotorStatus::Pruefen => warten(ui, m, f, "Prüfsummen werden geprüft …", None),
        MotorStatus::Startet { stufe, seit_s } => {
            let text = format!(
                "{} · {seit_s} s",
                if stufe.is_empty() {
                    "Wird vorbereitet"
                } else {
                    stufe
                }
            );
            warten(
                ui,
                m,
                f,
                &text,
                Some("Danach startet das Modell in etwa einer Sekunde."),
            );
        }
        _ => waehler(ui, m, f, a),
    }
}

fn warten(ui: &mut Ui, m: &Modell, f: &Farben, text: &str, zusatz: Option<&str>) {
    let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
    drehen(ui, r.center(), 6.0, f.akzent_normal, m.zeit);
    ui.add_space(10.0);
    ui.label(
        egui::RichText::new(text)
            .font(schrift(11.0))
            .color(f.text_faint),
    );
    if let Some(z) = zusatz {
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new(z)
                .font(schrift(12.0))
                .color(f.text_faint),
        );
    }
}

fn waehler(ui: &mut Ui, m: &Modell, f: &Farben, a: &mut Vec<Aktion>) {
    egui::Frame::new()
        .fill(f.bg_raised)
        .stroke(egui::Stroke::new(thema::SIZE_RAND, f.border_subtle))
        .corner_radius(egui::CornerRadius::same(12))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
            for k in katalog::alle(m.motor) {
                if let Some(x) = wahl::option(ui, m, f, k) {
                    a.push(x);
                }
            }
        });
    if let MotorStatus::LadenFehler(text) = &m.status {
        ui.add_space(16.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(text)
                    .font(schrift(12.0))
                    .color(f.akzent_normal),
            )
            .wrap(),
        );
    }
    ui.add_space(16.0);
    let k = m.modell();
    let titel = if matches!(m.status, MotorStatus::LadenFehler(_)) {
        "Erneut versuchen".to_string()
    } else {
        format!("{} laden · {} MB", k.titel, k.megabytes())
    };
    if knopf(ui, f, Knopfart::HauptGross, Some(Icon::Laden), &titel, true).clicked() {
        a.push(Aktion::ModellLaden);
    }
    ui.add_space(16.0);
    let quelle = if k.pruefsummen {
        "Quelle: Hugging Face · Prüfsummen werden nach dem Laden kontrolliert."
    } else {
        "Quelle: Hugging Face · Dateigrößen werden nach dem Laden kontrolliert."
    };
    ui.label(
        egui::RichText::new(quelle)
            .font(schrift(11.0))
            .color(f.text_faint),
    );
    let _ = bausteine::linie;
}

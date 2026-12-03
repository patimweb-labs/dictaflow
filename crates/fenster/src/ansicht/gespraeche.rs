//! Der Gesprächs-Bereich: Startansicht, laufendes Gespräch und beendetes
//! Gespräch. Reine Darstellung — jede Entscheidung kommt als [`Aktion`] zurück.

use dictaflow_domain::gespraech::{Gespraech, ICH};
use dictaflow_oberflaeche::bausteine::{self, knopf, schalter, Knopfart};
use dictaflow_oberflaeche::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, Layout, Margin, Rect, Sense, Stroke, Ui,
};
use dictaflow_oberflaeche::icons::Icon;
use dictaflow_oberflaeche::thema::{self, schrift, schrift_halbfett, schrift_mittel, Farben};

use crate::aktion::Aktion;
use crate::modell::{GespraechLauf, GespraechZustand, Modell, Offen, Plattform};

/// „mm:ss“ aus Millisekunden.
fn zeit(ms: u64) -> String {
    let s = ms / 1000;
    format!("{:02}:{:02}", s / 60, s % 60)
}

pub fn zeichnen(ui: &mut Ui, m: &Modell, f: &Farben, a: &mut Vec<Aktion>) {
    match &m.gespraech {
        GespraechZustand::Start => start(ui, m, f, a),
        GespraechZustand::Laeuft(lauf) => laeuft(ui, m, f, a, lauf),
        GespraechZustand::Angesehen(g) => angesehen(ui, m, f, a, g),
    }
}

fn start(ui: &mut Ui, m: &Modell, f: &Farben, a: &mut Vec<Aktion>) {
    let ganz = ui.available_rect_before_wrap();
    let breite = 560.0;
    let spalte = Rect::from_center_size(ganz.center(), vec2(breite, ganz.height()));
    let mut kind = ui.new_child(egui::UiBuilder::new().max_rect(spalte));
    let ui = &mut kind;
    ui.add_space(30.0);

    // Großer Startknopf, zentriert.
    ui.vertical_centered(|ui| {
        let (rect, r) = ui.allocate_exact_size(vec2(112.0, 112.0), Sense::click());
        let p = ui.painter();
        p.circle_filled(rect.center() + vec2(0.0, 0.0), 56.0, f.akzent_normal);
        p.circle_filled(
            rect.center() - vec2(15.0, 15.0),
            56.0,
            bausteine::mit_alpha(f.akzent_hell, 0.35),
        );
        Icon::Personen.malen(
            ui,
            Rect::from_center_size(rect.center(), vec2(40.0, 40.0)),
            f.text_on_accent,
        );
        if bausteine::klickbar(r, true, "Gespräch starten").clicked() {
            a.push(Aktion::GespraechStarten);
        }

        ui.add_space(24.0);
        ui.label(
            egui::RichText::new("Gespräch mitschreiben")
                .font(schrift_halbfett(30.0))
                .color(f.text_default),
        );
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new("Alles bleibt auf diesem Rechner. Gespeichert wird nur der Text.")
                .font(schrift(14.0))
                .color(f.text_muted),
        );
    });

    ui.add_space(26.0);

    // Quelle.
    bausteine::ueberschrift(ui, f, "WAS MITGESCHRIEBEN WIRD");
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
        let karten_breite = (ui.available_width() - 8.0) / 2.0;
        quellenkarte(
            ui,
            f,
            karten_breite,
            "Alles",
            "jeder Ton des Rechners",
            true,
        );
        quellenkarte(ui, f, karten_breite, "Nur App", "folgt", false);
    });

    ui.add_space(14.0);

    // „Mein Mikrofon als Ich“.
    egui::Frame::new()
        .fill(f.bg_raised)
        .stroke(Stroke::new(thema::SIZE_RAND, f.border_subtle))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(12.0, 0.0);
                let mut an = m.gespraech_mikrofon_ich;
                if schalter(ui, f, &mut an, true, "Mein Mikrofon als Ich").changed() {
                    a.push(Aktion::GespraechMikrofonIch(an));
                }
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("Mein Mikrofon als „Ich“")
                            .font(schrift(14.0))
                            .color(f.text_default),
                    );
                    let mikroname = m
                        .mikrofon()
                        .map(str::to_string)
                        .unwrap_or_else(|| "Kein Mikrofon".into());
                    ui.label(
                        egui::RichText::new(mikroname)
                            .font(schrift(12.0))
                            .color(f.text_faint),
                    );
                });
            });
        });

    ui.add_space(12.0);

    // Einwilligungs-Hinweis.
    egui::Frame::new()
        .fill(bausteine::mit_alpha(f.warnung_normal, 0.10))
        .stroke(Stroke::new(
            thema::SIZE_RAND,
            bausteine::mit_alpha(f.warnung_normal, 0.25),
        ))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                Icon::Hinweis.malen(
                    ui,
                    Rect::from_min_size(ui.cursor().min + vec2(0.0, 2.0), vec2(14.0, 14.0)),
                    f.warnung_normal,
                );
                ui.add_space(20.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(
                            "Bitte informiere alle Teilnehmenden, dass mitgeschrieben wird. Während das Gespräch läuft, zeigt DictaFlow das deutlich an.",
                        )
                        .font(schrift(12.5))
                        .color(f.text_muted),
                    )
                    .wrap(),
                );
            });
        });

    // Auf dem Mac folgt der Systemton erst in Etappe 1b.
    if m.plattform == Plattform::Mac {
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new(
                "Systemton auf dem Mac folgt — das Gespräch läuft vorerst nur mit dem Mikrofon.",
            )
            .font(schrift(12.0))
            .color(f.text_faint),
        );
    }
}

fn quellenkarte(ui: &mut Ui, f: &Farben, breite: f32, titel: &str, untertitel: &str, aktiv: bool) {
    let (rect, r) = ui.allocate_exact_size(
        vec2(breite, 76.0),
        if aktiv {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let ecke = CornerRadius::same(10);
    let p = ui.painter();
    if aktiv {
        p.rect_filled(rect, ecke, bausteine::mit_alpha(f.akzent_normal, 0.08));
        p.rect_stroke(
            rect,
            ecke,
            Stroke::new(1.5, f.akzent_normal),
            egui::StrokeKind::Inside,
        );
    } else {
        p.rect_filled(rect, ecke, f.bg_raised);
        p.rect_stroke(
            rect,
            ecke,
            Stroke::new(thema::SIZE_RAND, f.border_subtle),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().text(
        pos2(rect.left() + 14.0, rect.top() + 18.0),
        Align2::LEFT_CENTER,
        titel,
        schrift_halbfett(14.0),
        if aktiv { f.text_default } else { f.text_faint },
    );
    ui.painter().text(
        pos2(rect.left() + 14.0, rect.top() + 40.0),
        Align2::LEFT_CENTER,
        untertitel,
        schrift(12.0),
        f.text_faint,
    );
    if aktiv {
        let _ = bausteine::klickbar(r, true, titel);
    }
}

fn laeuft(ui: &mut Ui, m: &Modell, f: &Farben, a: &mut Vec<Aktion>, lauf: &GespraechLauf) {
    kopfband(
        ui,
        m,
        f,
        a,
        None,
        lauf.gespraech.dauer,
        &lauf.gespraech.sprecher,
    );
    chat(
        ui,
        f,
        a,
        &lauf.gespraech,
        &lauf.offen,
        lauf.systemton_hinweis.as_deref(),
    );
}

fn angesehen(ui: &mut Ui, m: &Modell, f: &Farben, a: &mut Vec<Aktion>, g: &Gespraech) {
    kopfband(ui, m, f, a, Some(g), g.dauer, &g.sprecher);
    chat(ui, f, a, g, &[], None);
}

/// Kopf eines Gesprächs: Titel (bzw. „LÄUFT“), Dauer, Teilnehmer, Knöpfe.
#[allow(clippy::too_many_arguments)]
fn kopfband(
    ui: &mut Ui,
    m: &Modell,
    f: &Farben,
    a: &mut Vec<Aktion>,
    gesehen: Option<&Gespraech>,
    dauer_ms: u64,
    sprecher: &[dictaflow_domain::gespraech::Sprecher],
) {
    let breite = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(breite, 78.0), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(thema::SIZE_RAND, f.border_subtle),
    );
    let innen = rect.shrink2(vec2(28.0, 0.0));
    let mut kind = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(innen)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let ui = &mut kind;
    ui.spacing_mut().item_spacing = vec2(8.0, 0.0);

    // Links: LÄUFT oder Titel + Dauer.
    ui.vertical(|ui| match gesehen {
        None => {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                let (p, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                bausteine::punkt(ui, p.center(), 8.0, f.warnung_normal, true);
                ui.label(bausteine::gesperrt(
                    "LÄUFT",
                    schrift_halbfett(11.0),
                    f.text_muted,
                    0.9,
                ));
            });
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(zeit(dauer_ms))
                    .font(schrift(thema::FONT_SIZE_UHR))
                    .color(f.text_default),
            );
        }
        Some(g) => {
            if m.gespraech_titel_bearbeiten {
                let mut titel = g.titel.clone();
                let r = ui.add(
                    egui::TextEdit::singleline(&mut titel)
                        .font(schrift_halbfett(17.0))
                        .text_color(f.text_default)
                        .desired_width(340.0),
                );
                if r.changed() {
                    a.push(Aktion::GespraechTitel(titel));
                }
            } else {
                ui.add_space(24.0);
                ui.label(
                    egui::RichText::new(&g.titel)
                        .font(schrift_halbfett(17.0))
                        .color(f.text_default),
                );
            }
        }
    });

    // Teilnehmer-Chips.
    for s in sprecher {
        let name = if s.ist_ich {
            "Ich".to_string()
        } else {
            s.name.clone().unwrap_or_else(|| "Andere".into())
        };
        teilnehmer_chip(ui, f, &name, f.person(s.farbe_index));
    }

    // Rechts: Aktionen.
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
        if gesehen.is_none() {
            if knopf(ui, f, Knopfart::Geist, Some(Icon::Stopp), "Beenden", true).clicked() {
                a.push(Aktion::GespraechBeenden);
            }
        } else {
            if knopf(
                ui,
                f,
                Knopfart::GeistKlein,
                Some(Icon::Papierkorb),
                "Löschen",
                true,
            )
            .clicked()
            {
                a.push(Aktion::Oeffnen(Offen::GespraechLoeschen));
            }
            if knopf(
                ui,
                f,
                Knopfart::GeistKlein,
                Some(Icon::Sichern),
                "Markdown …",
                true,
            )
            .clicked()
            {
                a.push(Aktion::GespraechAlsMarkdown);
            }
            if knopf(
                ui,
                f,
                Knopfart::GeistKlein,
                Some(Icon::Kopieren),
                "Kopieren",
                true,
            )
            .clicked()
            {
                a.push(Aktion::GespraechKopieren);
            }
            let (icon, name) = if m.gespraech_titel_bearbeiten {
                (Icon::Haken, "Fertig")
            } else {
                (Icon::Bearbeiten, "Titel")
            };
            if knopf(ui, f, Knopfart::GeistKlein, Some(icon), name, true).clicked() {
                a.push(Aktion::GespraechTitelBearbeiten(
                    !m.gespraech_titel_bearbeiten,
                ));
            }
        }
    });
}

/// Teilnehmer-Chip: farbiger Punkt + Name.
fn teilnehmer_chip(ui: &mut Ui, f: &Farben, name: &str, farbe: Color32) {
    let g = ui
        .painter()
        .layout_no_wrap(name.to_string(), schrift_mittel(12.5), f.text_default);
    let breite = 12.0 + 8.0 + 6.0 + g.size().x + 12.0;
    let (rect, _) = ui.allocate_exact_size(vec2(breite, 30.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(255), f.bg_hover);
    p.rect_stroke(
        rect,
        CornerRadius::same(255),
        Stroke::new(thema::SIZE_RAND, f.border_subtle),
        egui::StrokeKind::Inside,
    );
    bausteine::punkt(
        ui,
        pos2(rect.left() + 16.0, rect.center().y),
        8.0,
        farbe,
        false,
    );
    p.galley(
        pos2(rect.left() + 28.0, rect.center().y - g.size().y / 2.0),
        g,
        f.text_default,
    );
}

fn chat(
    ui: &mut Ui,
    f: &Farben,
    a: &mut Vec<Aktion>,
    g: &Gespraech,
    offen: &[crate::modell::OffenerAbschnitt],
    systemton_hinweis: Option<&str>,
) {
    // Hinweis, wenn der Systemton fehlt.
    if let Some(h) = systemton_hinweis {
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_space(28.0);
            Icon::Hinweis.malen(
                ui,
                Rect::from_min_size(ui.cursor().min, vec2(13.0, 13.0)),
                f.warnung_normal,
            );
            ui.add_space(7.0);
            ui.label(
                egui::RichText::new(h)
                    .font(schrift(12.0))
                    .color(f.text_muted),
            );
        });
    }

    // Chatfläche (Blasen), automatisch unten — außer der Nutzer scrollt hoch.
    let fuss_hoehe = 56.0;
    let flaeche_h = (ui.available_height() - fuss_hoehe).max(80.0);
    let (flaeche, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), flaeche_h), Sense::hover());
    let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(flaeche));
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(&mut cu, |ui| {
            ui.set_width(ui.available_width());
            for abs in &g.abschnitte {
                let name = g.sprecher_name(&abs.sprecher_id);
                let farbe_index = g
                    .sprecher
                    .iter()
                    .find(|x| x.id == abs.sprecher_id)
                    .map(|x| x.farbe_index)
                    .unwrap_or(0);
                let ist_ich = abs.sprecher_id == ICH;
                blase(
                    ui,
                    f,
                    &name,
                    farbe_index,
                    ist_ich,
                    abs.start_ms,
                    Some(&abs.text),
                );
            }
            for o in offen {
                let name = g.sprecher_name(&o.sprecher_id);
                let farbe_index = g
                    .sprecher
                    .iter()
                    .find(|x| x.id == o.sprecher_id)
                    .map(|x| x.farbe_index)
                    .unwrap_or(0);
                let ist_ich = o.sprecher_id == ICH;
                blase(ui, f, &name, farbe_index, ist_ich, o.start_ms, None);
            }
            ui.add_space(12.0);
        });

    // Fuß: Hinweis + Knöpfe.
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.add_space(28.0);
        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
        Icon::Hinweis.malen(
            ui,
            Rect::from_min_size(ui.cursor().min + vec2(0.0, 2.0), vec2(12.0, 12.0)),
            f.text_faint,
        );
        ui.add_space(14.0);
        ui.label(
            egui::RichText::new("Nur Text wird gespeichert, kein Audio.")
                .font(schrift(12.0))
                .color(f.text_faint),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let aktiv = !g.abschnitte.is_empty();
            if knopf(
                ui,
                f,
                Knopfart::Geist,
                Some(Icon::Kopieren),
                "Kopieren",
                aktiv,
            )
            .clicked()
            {
                a.push(Aktion::GespraechKopieren);
            }
            if knopf(
                ui,
                f,
                Knopfart::Geist,
                Some(Icon::Sichern),
                "Als Markdown sichern …",
                aktiv,
            )
            .clicked()
            {
                a.push(Aktion::GespraechAlsMarkdown);
            }
        });
    });
}

/// Eine Sprechblase: links die Anderen, rechts „Ich“ in Akzentfarbe. `None`
/// als Text zeichnet „…“ (der Abschnitt wird gerade erkannt).
fn blase(
    ui: &mut Ui,
    f: &Farben,
    name: &str,
    farbe_index: u8,
    ist_ich: bool,
    start_ms: u64,
    text: Option<&str>,
) {
    let farbe = f.person(farbe_index);
    let inhalt = text.unwrap_or("…");
    let breite = (ui.available_width() * 0.78).min(640.0);
    let text_breite = (breite - 28.0 - 12.0 - 28.0).max(120.0);

    let layout = if ist_ich {
        Layout::right_to_left(Align::Min)
    } else {
        Layout::left_to_right(Align::Min)
    };
    ui.with_layout(layout, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        // Avatar.
        let (ar, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
        ui.painter().circle_filled(ar.center(), 14.0, farbe);
        let initial: String = name
            .chars()
            .next()
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_default();
        ui.painter().text(
            ar.center(),
            Align2::CENTER_CENTER,
            initial,
            schrift_halbfett(12.0),
            f.text_on_accent,
        );
        ui.add_space(12.0);

        ui.vertical(|ui| {
            // Name + Zeit.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
                if ist_ich {
                    ui.label(
                        egui::RichText::new(zeit(start_ms))
                            .font(schrift(11.5))
                            .color(f.text_faint),
                    );
                    ui.label(
                        egui::RichText::new(name)
                            .font(schrift_halbfett(12.0))
                            .color(farbe),
                    );
                } else {
                    ui.label(
                        egui::RichText::new(name)
                            .font(schrift_halbfett(12.0))
                            .color(farbe),
                    );
                    ui.label(
                        egui::RichText::new(zeit(start_ms))
                            .font(schrift(11.5))
                            .color(f.text_faint),
                    );
                }
            });
            ui.add_space(3.0);
            // Blase.
            let ecke = if ist_ich {
                CornerRadius {
                    nw: 14,
                    ne: 4,
                    sw: 14,
                    se: 14,
                }
            } else {
                CornerRadius {
                    nw: 4,
                    ne: 14,
                    sw: 14,
                    se: 14,
                }
            };
            egui::Frame::new()
                .fill(if ist_ich {
                    bausteine::mit_alpha(f.akzent_normal, 0.09)
                } else {
                    f.bg_raised
                })
                .stroke(Stroke::new(
                    if ist_ich { 1.2 } else { 1.0 },
                    if ist_ich {
                        bausteine::mit_alpha(f.akzent_normal, 0.30)
                    } else {
                        f.border_subtle
                    },
                ))
                .corner_radius(ecke)
                .inner_margin(Margin {
                    left: 14,
                    right: 14,
                    top: 10,
                    bottom: 10,
                })
                .show(ui, |ui| {
                    ui.set_max_width(text_breite);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(inhalt)
                                .font(schrift(15.0))
                                .color(f.text_default),
                        )
                        .wrap(),
                    );
                });
        });
    });
    ui.add_space(12.0);
}

//! Der Gesprächs-Bereich: Startansicht, laufendes Gespräch und beendetes
//! Gespräch. Reine Darstellung — jede Entscheidung kommt als [`Aktion`] zurück.

use dictaflow_domain::gespraech::{self, Gespraech, ICH};
use dictaflow_oberflaeche::bausteine::{self, knopf, schalter, Knopfart};
use dictaflow_oberflaeche::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, Layout, Margin, Rect, Sense, Stroke, Ui,
};
use dictaflow_oberflaeche::icons::Icon;
use dictaflow_oberflaeche::thema::{self, schrift, schrift_halbfett, schrift_mittel, Farben};

use crate::aktion::Aktion;
use crate::modell::{GespraechLauf, GespraechZustand, Modell, Offen};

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

    ui.add_space(8.0);
    ui.add(
        egui::Label::new(
            egui::RichText::new(
                "Der Mitschnitt nimmt immer den gesamten Systemton auf — auch was auf Kopfhörern läuft. Die Lautsprecher-Wahl des Echo-Filters gilt nur fürs Diktat.",
            )
            .font(schrift(11.5))
            .color(f.text_faint),
        )
        .wrap(),
    );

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
                        .gespraech_mikrofon()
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

    // Eingabegerät für den Mitschnitt (Vorgabe: das Diktat-Mikrofon).
    egui::Frame::new()
        .fill(f.bg_raised)
        .stroke(Stroke::new(thema::SIZE_RAND, f.border_subtle))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(12.0, 0.0);
                ui.label(
                    egui::RichText::new("Mikrofon")
                        .font(schrift(14.0))
                        .color(f.text_default),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mut namen: Vec<&str> = vec!["Wie beim Diktat"];
                    namen.extend(m.geraete.iter().map(String::as_str));
                    let aktuell = match &m.einstellungen.gespraech_mikrofon {
                        Some(name) if m.geraete.iter().any(|g| g == name) => name.as_str(),
                        _ => "Wie beim Diktat",
                    };
                    if let Some(i) = crate::ansicht::wahl::aufklapp(
                        ui,
                        f,
                        "Mikrofon für Gespräch",
                        aktuell,
                        &namen,
                        !m.beschaeftigt(),
                    ) {
                        a.push(Aktion::GespraechMikrofon(if i == 0 {
                            None
                        } else {
                            Some(namen[i].to_string())
                        }));
                    }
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

    // Warum der Systemton fehlt (auf dem Mac: macOS < 14.2). `None` heißt,
    // er ist da — dann gibt es keinen Hinweis.
    if let Some(h) = &m.systemton_hinweis {
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new(format!(
                "{h} — das Gespräch läuft dann nur mit dem Mikrofon."
            ))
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
    let (band, _) = ui.allocate_exact_size(vec2(breite, 88.0), Sense::hover());
    ui.painter().hline(
        band.x_range(),
        band.bottom() - 0.5,
        Stroke::new(thema::SIZE_RAND, f.border_subtle),
    );
    let innen = band.shrink2(vec2(28.0, 0.0));
    let mitte = innen.center().y;

    // Links: „LÄUFT“ + Dauer (bzw. Titel). Die Dauer ist der Anker und sitzt
    // exakt mittig im Band; Chips und Knöpfe richten sich an derselben Mittellinie aus.
    let links_breite = match gesehen {
        None => {
            let dauer_g = ui.painter().layout_no_wrap(
                zeit(dauer_ms),
                schrift(thema::FONT_SIZE_UHR),
                f.text_default,
            );
            let laeuft_g = ui.painter().layout_job(bausteine::gesperrt(
                "LÄUFT",
                schrift_halbfett(11.0),
                f.text_muted,
                0.9,
            ));
            let dauer_oben = mitte - dauer_g.size().y / 2.0;
            let zeile_h = laeuft_g.size().y.max(8.0);
            let zeile_oben = dauer_oben - 4.0 - zeile_h;
            bausteine::punkt(
                ui,
                pos2(innen.left() + 4.0, zeile_oben + zeile_h / 2.0),
                8.0,
                f.warnung_normal,
                true,
            );
            ui.painter().galley(
                pos2(
                    innen.left() + 16.0,
                    zeile_oben + (zeile_h - laeuft_g.size().y) / 2.0,
                ),
                laeuft_g.clone(),
                f.text_muted,
            );
            ui.painter().galley(
                pos2(innen.left(), dauer_oben),
                dauer_g.clone(),
                f.text_default,
            );
            (16.0 + laeuft_g.size().x).max(dauer_g.size().x)
        }
        Some(g) => {
            if m.gespraech_titel_bearbeiten {
                let breite_titel = 340.0;
                let mut titel = g.titel.clone();
                let r = ui.put(
                    Rect::from_center_size(
                        pos2(innen.left() + breite_titel / 2.0, mitte),
                        vec2(breite_titel, 34.0),
                    ),
                    egui::TextEdit::singleline(&mut titel)
                        .font(schrift_halbfett(17.0))
                        .text_color(f.text_default)
                        .desired_width(breite_titel),
                );
                if r.changed() {
                    a.push(Aktion::GespraechTitel(titel));
                }
                breite_titel
            } else {
                let titel_g = ui.painter().layout_no_wrap(
                    g.titel.clone(),
                    schrift_halbfett(17.0),
                    f.text_default,
                );
                ui.painter().galley(
                    pos2(innen.left(), mitte - titel_g.size().y / 2.0),
                    titel_g.clone(),
                    f.text_default,
                );
                titel_g.size().x
            }
        }
    };

    // Chips und Aktionen in einer Reihe, vertikal mittig zum Band.
    let mut kind = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_max(
                pos2(innen.left() + links_breite + 24.0, innen.top()),
                innen.right_bottom(),
            ))
            .layout(Layout::left_to_right(Align::Center)),
    );
    let ui = &mut kind;
    ui.spacing_mut().item_spacing = vec2(8.0, 0.0);

    for s in sprecher {
        let name = if s.ist_ich {
            "Ich".to_string()
        } else {
            s.name.clone().unwrap_or_else(|| "Andere".into())
        };
        teilnehmer_chip(ui, f, &name, f.person(s.farbe_index));
    }

    // Während eines laufenden Gesprächs: das gewählte Mikrofon als Chip.
    if gesehen.is_none() {
        if let Some(name) = m.gespraech_mikrofon() {
            mikrofon_chip(ui, f, name);
        }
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

/// Mikrofon-Chip im laufenden Gespräch: Mikrofon-Symbol + Gerätename.
fn mikrofon_chip(ui: &mut Ui, f: &Farben, name: &str) {
    let g = ui
        .painter()
        .layout_no_wrap(name.to_string(), schrift_mittel(12.5), f.text_default);
    let breite = 16.0 + 13.0 + 6.0 + g.size().x + 12.0;
    let (rect, _) = ui.allocate_exact_size(vec2(breite, 30.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(255), f.bg_hover);
    p.rect_stroke(
        rect,
        CornerRadius::same(255),
        Stroke::new(thema::SIZE_RAND, f.border_subtle),
        egui::StrokeKind::Inside,
    );
    Icon::Mikrofon.malen(
        ui,
        Rect::from_center_size(pos2(rect.left() + 16.0, rect.center().y), vec2(13.0, 13.0)),
        f.text_muted,
    );
    p.galley(
        pos2(
            rect.left() + 16.0 + 13.0 + 6.0,
            rect.center().y - g.size().y / 2.0,
        ),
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
    // Innenabstand links/rechts wie im Rest der App, damit Blasen und Avatare
    // nicht an der Linie zur Seitenleiste (bzw. am Fensterrand) kleben.
    let rand = 28.0;
    let verfuegbar = ui.available_rect_before_wrap();
    let innen = Rect::from_min_max(
        pos2(verfuegbar.left() + rand, verfuegbar.top()),
        pos2(verfuegbar.right() - rand, verfuegbar.bottom()),
    );
    let mut kind = ui.new_child(egui::UiBuilder::new().max_rect(innen));
    let ui = &mut kind;
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

    // Hinweis, wenn der Systemton fehlt.
    if let Some(h) = systemton_hinweis {
        ui.add_space(10.0);
        ui.horizontal(|ui| {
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
            for b in gespraech::blasen(&g.abschnitte) {
                let name = g.sprecher_name(&b.sprecher_id);
                let farbe_index = g
                    .sprecher
                    .iter()
                    .find(|x| x.id == b.sprecher_id)
                    .map(|x| x.farbe_index)
                    .unwrap_or(0);
                let ist_ich = b.sprecher_id == ICH;
                blase(
                    ui,
                    f,
                    &name,
                    farbe_index,
                    ist_ich,
                    b.start_ms,
                    Some(&b.text),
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

    // Fuß: Hinweis links, Knöpfe rechts — mit demselben Innenabstand.
    ui.add_space(12.0);
    ui.horizontal(|ui| {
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
            // Rechteste Aktion zuerst („Als Markdown …“), dann links davon „Kopieren“.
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
    // Höchstens ~75 % der Spalte, damit rechts („Ich“) bzw. links (Andere)
    // immer Luft zum Rand bleibt und lange Sätze sauber umbrechen.
    let breite = (ui.available_width() * 0.75).min(640.0);
    let text_breite = (breite - 28.0 - 12.0 - 28.0).max(120.0);

    // Breite der Blase aus dem gesetzten Text, damit „Ich“ rechtsbündig sitzen
    // kann, ohne dass ein Rechts-nach-links-Layout die ganze Höhe belegt
    // (egui: with_layout/right_to_left füllt die restliche Fläche).
    let schrift_text = schrift(15.0);
    let text_w = ui
        .fonts_mut(|fo| {
            fo.layout(
                inhalt.to_owned(),
                schrift_text.clone(),
                f.text_default,
                text_breite,
            )
        })
        .size()
        .x;
    let kopf = kopfzeile(f, name, farbe, start_ms, ist_ich);
    let kopf_w = ui.fonts_mut(|fo| fo.layout_job(kopf.clone())).size().x;
    let spalte = (text_w + 28.0).max(kopf_w);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        if ist_ich {
            ui.add_space((ui.available_width() - spalte - 12.0 - 28.0).max(0.0));
        } else {
            avatar(ui, f, name, farbe, ist_ich);
            ui.add_space(12.0);
        }
        let ausrichtung = if ist_ich { Align::Max } else { Align::Min };
        ui.allocate_ui_with_layout(vec2(spalte, 0.0), Layout::top_down(ausrichtung), |ui| {
            ui.label(kopf);
            ui.add_space(3.0);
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
                    // Text in der Blase immer linksbündig, auch bei „Ich“.
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(inhalt)
                                    .font(schrift_text.clone())
                                    .color(f.text_default),
                            )
                            .wrap(),
                        );
                    });
                });
        });
        if ist_ich {
            ui.add_space(12.0);
            avatar(ui, f, name, farbe, ist_ich);
        }
    });
    ui.add_space(12.0);
}

/// Avatar: „Ich“ schreibt sich aus, andere zeigen ihren Anfangsbuchstaben.
fn avatar(ui: &mut Ui, f: &Farben, name: &str, farbe: egui::Color32, ist_ich: bool) {
    let (ar, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
    ui.painter().circle_filled(ar.center(), 14.0, farbe);
    let (zeichen, groesse) = if ist_ich {
        ("Ich".to_owned(), 11.0)
    } else {
        let initial: String = name
            .chars()
            .next()
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_default();
        (initial, 12.0)
    };
    ui.painter().text(
        ar.center(),
        Align2::CENTER_CENTER,
        zeichen,
        schrift_halbfett(groesse),
        f.text_on_accent,
    );
}

/// „Andere · 00:01“ bzw. „00:06 · Ich“ als eine Zeile.
fn kopfzeile(
    f: &Farben,
    name: &str,
    farbe: egui::Color32,
    start_ms: u64,
    ist_ich: bool,
) -> egui::text::LayoutJob {
    use egui::text::{LayoutJob, TextFormat};
    let mut job = LayoutJob::default();
    let name_fmt = TextFormat::simple(schrift_halbfett(12.0), farbe);
    let leise = TextFormat::simple(schrift(11.5), f.text_faint);
    let zeit = zeit(start_ms);
    if ist_ich {
        job.append(&zeit, 0.0, leise.clone());
        job.append(" · ", 0.0, leise);
        job.append(name, 0.0, name_fmt);
    } else {
        job.append(name, 0.0, name_fmt);
        job.append(" · ", 0.0, leise.clone());
        job.append(&zeit, 0.0, leise);
    }
    job
}

//! Auswahllisten: Modelle (Popover, Einführung, Einstellungen) und kleine
//! Aufklapplisten.

use dictaflow_domain::katalog::{self, Modell as KModell};
use dictaflow_oberflaeche::bausteine::{self, abzeichen, fortschritt, radio, textknopf};
use dictaflow_oberflaeche::egui::{self, pos2, vec2, CornerRadius, Rect, Sense, Stroke, Ui};
use dictaflow_oberflaeche::icons::Icon;
use dictaflow_oberflaeche::thema::{self, schrift, schrift_halbfett, Farben};

use crate::aktion::Aktion;
use crate::modell::{Modell, MotorStatus, Offen, Reiter};

/// Das Popover „Modell“ (Kopf und Karte).
pub fn modellwahl(ui: &mut Ui, m: &Modell, f: &Farben, a: &mut Vec<Aktion>) {
    ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
    ui.horizontal(|ui| {
        ui.add_space(10.0);
        bausteine::ueberschrift(ui, f, "MODELL");
    });
    ui.add_space(4.0);
    let hoehe = (ui.ctx().content_rect().height() - 190.0).max(220.0);
    egui::ScrollArea::vertical()
        .max_height(hoehe)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
            for k in katalog::alle(m.motor) {
                if let Some(x) = option(ui, m, f, k) {
                    a.push(x);
                    if m.ist_installiert(k) {
                        a.push(Aktion::Schliessen);
                    }
                }
            }
        });
    if !m.darf_wechseln() {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.label(
                egui::RichText::new("Wechseln geht, sobald Aufnahme oder Laden fertig sind.")
                    .font(schrift(11.0))
                    .color(f.text_blass),
            );
        });
    }
    bausteine::linie(ui, f, 10.0);
    ui.horizontal(|ui| {
        ui.add_space(10.0);
        let ort = "Alles läuft lokal auf diesem Gerät.";
        ui.label(
            egui::RichText::new(ort)
                .font(schrift(11.0))
                .color(f.text_blass),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(10.0);
            if textknopf(ui, f, "Verwalten …", 11.5).clicked() {
                a.push(Aktion::Oeffnen(Offen::Einstellungen(Reiter::Modelle)));
            }
        });
    });
}

/// Eine wählbare Zeile: Radio, Titel, Abzeichen, Größe oder Fortschritt.
pub fn option(ui: &mut Ui, m: &Modell, f: &Farben, k: &'static KModell) -> Option<Aktion> {
    let gewaehlt = m.modell().id == k.id;
    let installiert = m.ist_installiert(k);
    let laedt = m.laedt == Some(k.id);
    let aktiv = m.darf_wechseln() || gewaehlt;
    let breite = ui.available_width();
    let beschreibung = ui.painter().layout(
        k.beschreibung.into(),
        schrift(11.5),
        f.text_leise,
        breite - 47.0 - 120.0,
    );
    let extra = (beschreibung.size().y - 15.0).max(0.0);
    let hoehe = if laedt { 78.0 } else { 56.0 } + extra;
    let (rect, r) = ui.allocate_exact_size(
        vec2(breite, hoehe),
        if aktiv {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let p = ui.painter();
    let ecke = CornerRadius::same(9);
    if gewaehlt {
        p.rect_filled(rect, ecke, f.bg_flaeche_2);
        p.rect_stroke(
            rect,
            ecke,
            Stroke::new(thema::SIZE_RAND, f.linie_normal),
            egui::StrokeKind::Inside,
        );
    } else if r.hovered() && aktiv {
        p.rect_filled(rect, ecke, bausteine::mit_alpha(f.bg_flaeche_2, 0.6));
    }
    radio(ui, pos2(rect.left() + 18.0, rect.top() + 19.0), gewaehlt, f);
    let x = rect.left() + 37.0;
    let titel = ui
        .painter()
        .layout_no_wrap(k.titel.into(), schrift_halbfett(13.0), f.text_normal);
    let tb = titel.size().x;
    ui.painter()
        .galley(pos2(x, rect.top() + 10.0), titel, f.text_normal);
    let mut kind = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(
                pos2(x + tb + 6.0, rect.top() + 11.0),
                vec2(200.0, 16.0),
            ))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    if katalog::ist_empfohlen(m.motor, k) {
        abzeichen(&mut kind, "Empfohlen", f.glut_normal, f.glut_sanft);
    }
    // Rechts: Fortschritt, „Geladen“ oder Größe.
    let rechts = pos2(rect.right() - 10.0, rect.top() + 18.0);
    if laedt {
        let t = format!("{} %", (m.download_anteil() * 100.0) as u32);
        ui.painter().text(
            rechts,
            egui::Align2::RIGHT_CENTER,
            t,
            schrift(10.5),
            f.bernstein_normal,
        );
    } else if installiert {
        let mut k2 = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_size(
                    rechts - vec2(56.0, 8.0),
                    vec2(56.0, 18.0),
                ))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        abzeichen(&mut k2, "Geladen", f.signal_normal, f.signal_sanft);
    } else {
        let t = format!("{} MB", k.megabytes());
        let g = ui.painter().layout_no_wrap(t, schrift(10.5), f.text_blass);
        let gx = rechts.x - g.size().x;
        ui.painter()
            .galley(pos2(gx, rechts.y - g.size().y / 2.0), g, f.text_blass);
        Icon::Laden.malen(
            ui,
            Rect::from_center_size(pos2(gx - 9.0, rechts.y), vec2(11.0, 11.0)),
            f.text_blass,
        );
    }
    ui.painter()
        .galley(pos2(x, rect.top() + 32.0), beschreibung, f.text_leise);
    // Genauigkeit und Tempo als kleine Balken rechts (grob, nach Benchmarks).
    if breite > 330.0 {
        for (i, (name, wert)) in [("Genauigkeit", k.genauigkeit), ("Tempo", k.tempo)]
            .into_iter()
            .enumerate()
        {
            let y = rect.top() + 33.0 + i as f32 * 11.0;
            let rechts = rect.right() - 10.0;
            let spur = Rect::from_min_max(pos2(rechts - 44.0, y), pos2(rechts, y + 4.0));
            ui.painter()
                .rect_filled(spur, CornerRadius::same(2), f.bg_flaeche_2);
            let voll = Rect::from_min_size(spur.min, vec2(spur.width() * wert as f32 / 5.0, 4.0));
            ui.painter()
                .rect_filled(voll, CornerRadius::same(2), f.glut_normal);
            ui.painter().text(
                pos2(spur.left() - 6.0, y + 2.0),
                egui::Align2::RIGHT_CENTER,
                name,
                schrift(9.5),
                f.text_blass,
            );
        }
    }
    let mut aktion = None;
    if laedt {
        let mut k3 = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
            pos2(x, rect.top() + 54.0 + extra),
            vec2(rect.right() - x - 10.0, 14.0),
        )));
        k3.horizontal(|ui| {
            fortschritt(ui, f, m.download_anteil(), ui.available_width() - 70.0, 4.0);
            ui.add_space(8.0);
            if textknopf(ui, f, "Abbrechen", 11.0).clicked() {
                aktion = Some(Aktion::DownloadAbbrechen);
            }
        });
    }
    let r = bausteine::klickbar(r, aktiv, k.titel);
    if r.clicked() && aktion.is_none() {
        aktion = Some(Aktion::ModellWaehlen(k.id));
    }
    if installiert && !gewaehlt {
        r.context_menu(|ui| {
            if ui.button(format!("{} löschen", k.titel)).clicked() {
                aktion = Some(Aktion::Oeffnen(Offen::ModellLoeschen(k.id)));
                ui.close();
            }
        });
    }
    let _ = MotorStatus::Fehlt;
    aktion
}

/// Aufklappliste im DictaFlow-Stil: Rahmen, Wert, ⌃⌄; das Menü zeigt die
/// Einträge mit Haken. Gibt den Index der neuen Wahl zurück. `name` ist
/// zugleich Kennung und Name für Bildschirmleser.
pub fn aufklapp(
    ui: &mut Ui,
    f: &Farben,
    name: &str,
    aktuell: &str,
    optionen: &[&str],
    aktiv: bool,
) -> Option<usize> {
    let g = ui
        .painter()
        .layout_no_wrap(aktuell.to_string(), schrift(12.5), f.text_normal);
    let breite = g.size().x + 12.0 + 8.0 + 12.0 + 10.0;
    let (rect, r) = ui.allocate_exact_size(
        vec2(breite, 26.0),
        if aktiv {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let alpha = if aktiv { 1.0 } else { 0.4 };
    let ecke = CornerRadius::same(7);
    let flaeche = if aktiv && r.hovered() {
        f.bg_flaeche_2
    } else {
        f.bg_flaeche
    };
    ui.painter()
        .rect_filled(rect, ecke, bausteine::mit_alpha(flaeche, alpha));
    ui.painter().rect_stroke(
        rect,
        ecke,
        Stroke::new(thema::SIZE_RAND, bausteine::mit_alpha(f.linie_stark, alpha)),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        pos2(rect.left() + 10.0, rect.center().y - g.size().y / 2.0),
        g,
        bausteine::mit_alpha(f.text_normal, alpha),
    );
    Icon::Auswahl.malen(
        ui,
        Rect::from_center_size(pos2(rect.right() - 14.0, rect.center().y), vec2(11.0, 11.0)),
        bausteine::mit_alpha(f.text_blass, alpha),
    );
    let wert = aktuell.to_string();
    let n = name.to_string();
    r.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::ComboBox, aktiv, format!("{n}: {wert}"))
    });
    let r = if aktiv {
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        r
    };
    let mut neu = None;
    egui::Popup::menu(&r)
        .gap(4.0)
        .frame(
            egui::Frame::new()
                .fill(f.bg_flaeche)
                .stroke(Stroke::new(thema::SIZE_RAND, f.linie_stark))
                .corner_radius(CornerRadius::same(thema::RADIUS_KARTE as u8))
                .shadow(egui::Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 0,
                    color: egui::Color32::from_black_alpha(40),
                })
                .inner_margin(egui::Margin::same(5)),
        )
        .show(|ui| {
            ui.set_min_width(breite.max(180.0));
            ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
            for (i, o) in optionen.iter().enumerate() {
                if bausteine::menuezeile(ui, f, o, None, *o == aktuell, true).clicked() {
                    neu = Some(i);
                    ui.close();
                }
            }
        });
    neu
}

/// Liste mit Haken (Sprache, Mikrofon).
pub fn liste(
    ui: &mut Ui,
    f: &Farben,
    titel: &str,
    eintraege: &[(String, Option<String>, bool)],
    aktiv: bool,
) -> Option<usize> {
    ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        bausteine::ueberschrift(ui, f, titel);
    });
    ui.add_space(4.0);
    let mut neu = None;
    for (i, (name, zusatz, gewaehlt)) in eintraege.iter().enumerate() {
        if bausteine::menuezeile(ui, f, name, zusatz.as_deref(), *gewaehlt, aktiv).clicked() {
            neu = Some(i);
        }
    }
    neu
}

/// Auswahl der Push-to-Talk-Taste: die vier empfohlenen, die eigene (falls
/// gewählt) und „Aufnehmen …“ für jede andere Taste oder Maustaste.
/// Kompakt fürs Popover: die Taste als Kappe; ein Klick nimmt eine neue auf.
pub fn tastenkappe(ui: &mut Ui, m: &Modell, f: &Farben, a: &mut Vec<Aktion>, aktiv: bool) {
    let text = if m.taste_aufnehmen {
        "Taste drücken …".to_string()
    } else {
        m.einstellungen.ptt_taste.kurz_fuer(m.plattform.kennung())
    };
    let farbe = if m.taste_aufnehmen {
        f.glut_normal
    } else {
        f.text_normal
    };
    let g = ui.painter().layout_no_wrap(text, schrift(12.5), farbe);
    let (rect, r) = ui.allocate_exact_size(
        vec2(g.size().x + 20.0, 26.0),
        if aktiv {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let alpha = if aktiv { 1.0 } else { 0.4 };
    let ecke = CornerRadius::same(7);
    ui.painter().rect_filled(
        rect,
        ecke,
        bausteine::mit_alpha(
            if r.hovered() {
                f.bg_flaeche
            } else {
                f.bg_flaeche_2
            },
            alpha,
        ),
    );
    ui.painter().rect_stroke(
        rect,
        ecke,
        Stroke::new(
            thema::SIZE_RAND,
            bausteine::mit_alpha(
                if m.taste_aufnehmen {
                    f.glut_normal
                } else {
                    f.linie_stark
                },
                alpha,
            ),
        ),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        rect.center() - g.size() / 2.0,
        g,
        bausteine::mit_alpha(farbe, alpha),
    );
    let r = bausteine::klickbar(r, aktiv, "Push-to-Talk-Taste ändern")
        .on_hover_text("Klicken und die neue Taste oder Maustaste drücken");
    if r.clicked() {
        a.push(Aktion::TasteAufnehmen(!m.taste_aufnehmen));
    }
    if m.taste_aufnehmen {
        ui.ctx().request_repaint();
    }
}

pub fn tastenwahl(ui: &mut Ui, m: &Modell, f: &Farben, a: &mut Vec<Aktion>, aktiv: bool) {
    use dictaflow_domain::einstellungen::Taste;
    use dictaflow_oberflaeche::bausteine::{knopf, Knopfart};
    let aktuell = m.einstellungen.ptt_taste;
    if m.taste_aufnehmen {
        if knopf(ui, f, Knopfart::GeistKlein, None, "Abbrechen", true).clicked() {
            a.push(Aktion::TasteAufnehmen(false));
        }
        ui.label(
            egui::RichText::new("Jetzt Taste oder Maustaste drücken …")
                .font(schrift(12.0))
                .color(f.glut_normal),
        );
        ui.ctx().request_repaint();
        return;
    }
    if knopf(ui, f, Knopfart::GeistKlein, None, "Aufnehmen …", aktiv)
        .on_hover_text("Jede Taste oder eine Maustaste ab der mittleren (z. B. Seitentasten)")
        .clicked()
    {
        a.push(Aktion::TasteAufnehmen(true));
    }
    let mut liste: Vec<Taste> = Taste::ALLE.to_vec();
    if !liste.contains(&aktuell) {
        liste.push(aktuell);
    }
    let namen: Vec<String> = liste
        .iter()
        .map(|t| t.titel_fuer(m.plattform.kennung()))
        .collect();
    let refs: Vec<&str> = namen.iter().map(String::as_str).collect();
    if let Some(i) = aufklapp(
        ui,
        f,
        "Taste",
        &aktuell.titel_fuer(m.plattform.kennung()),
        &refs,
        aktiv,
    ) {
        a.push(Aktion::PttTaste(liste[i]));
    }
}

/// Feste Ziel-App: „Aktives Fenster“ oder eine laufende App.
pub fn zielwahl(ui: &mut Ui, m: &Modell, f: &Farben, a: &mut Vec<Aktion>, aktiv: bool) {
    let e = &m.einstellungen;
    let mut namen: Vec<String> = vec!["Aktives Fenster".into()];
    let mut ids: Vec<Option<(String, String)>> = vec![None];
    if let (Some(id), Some(name)) = (&e.ziel_app, &e.ziel_name) {
        if !m.laufende_apps.iter().any(|(_, i)| i == id) {
            namen.push(format!("{name} (läuft nicht)"));
            ids.push(Some((name.clone(), id.clone())));
        }
    }
    for (name, id) in &m.laufende_apps {
        namen.push(name.clone());
        ids.push(Some((name.clone(), id.clone())));
    }
    let aktuell = e
        .ziel_name
        .clone()
        .filter(|_| e.ziel_app.is_some())
        .unwrap_or_else(|| "Aktives Fenster".into());
    let refs: Vec<&str> = namen.iter().map(String::as_str).collect();
    if let Some(i) = aufklapp(ui, f, "Ziel", &aktuell, &refs, aktiv) {
        a.push(Aktion::ZielApp(ids[i].clone()));
    }
}

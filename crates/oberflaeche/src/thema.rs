//! Drei Themes: hell, dunkel, mono (AGENTS.md §2.7). Die Werte kommen aus den
//! Token-Dateien; hier wird nur zugeordnet, welcher Token welche Fläche färbt.

use std::sync::Arc;

use egui::{CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle};

include!(concat!(env!("OUT_DIR"), "/tokens.rs"));

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Thema {
    #[default]
    Hell,
    Dunkel,
    Mono,
}

impl Thema {
    pub const ALLE: [Thema; 3] = [Thema::Hell, Thema::Dunkel, Thema::Mono];

    pub fn aus_name(name: &str) -> Option<Self> {
        match name {
            "light" => Some(Thema::Hell),
            "dark" => Some(Thema::Dunkel),
            "mono" => Some(Thema::Mono),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Thema::Hell => "light",
            Thema::Dunkel => "dark",
            Thema::Mono => "mono",
        }
    }

    pub fn titel(self) -> &'static str {
        match self {
            Thema::Hell => "Hell",
            Thema::Dunkel => "Dunkel",
            Thema::Mono => "Mono",
        }
    }

    pub fn farben(self) -> &'static Farben {
        match self {
            Thema::Hell => &HELL,
            Thema::Dunkel => &DUNKEL,
            Thema::Mono => &MONO,
        }
    }

    pub fn dunkel(self) -> bool {
        self == Thema::Dunkel
    }
}

/// Schriftfamilien neben der normalen (Regular).
pub fn mittel() -> FontFamily {
    FontFamily::Name("mittel".into())
}

pub fn halbfett() -> FontFamily {
    FontFamily::Name("halbfett".into())
}

pub fn schrift(groesse: f32) -> FontId {
    FontId::proportional(groesse)
}

pub fn schrift_mittel(groesse: f32) -> FontId {
    FontId::new(groesse, mittel())
}

pub fn schrift_halbfett(groesse: f32) -> FontId {
    FontId::new(groesse, halbfett())
}

pub fn schriften(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    let mut dazu = |name: &str, bytes: &'static [u8]| {
        defs.font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    };
    dazu(
        "inter",
        include_bytes!("../schriften/InterTight-Regular.ttf"),
    );
    dazu(
        "inter-mittel",
        include_bytes!("../schriften/InterTight-Medium.ttf"),
    );
    dazu(
        "inter-halbfett",
        include_bytes!("../schriften/InterTight-SemiBold.ttf"),
    );
    let rueckfall = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    defs.families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "inter".into());
    defs.families
        .entry(FontFamily::Monospace)
        .or_default()
        .insert(0, "inter".into());
    for (familie, datei) in [(mittel(), "inter-mittel"), (halbfett(), "inter-halbfett")] {
        let mut liste = vec![datei.to_string()];
        liste.extend(rueckfall.iter().cloned());
        defs.families.insert(familie, liste);
    }
    ctx.set_fonts(defs);
}

pub fn anwenden(ctx: &egui::Context, thema: Thema) {
    let f = thema.farben();
    let mut style = (*ctx.global_style()).clone();
    let mut v = if thema.dunkel() {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    let ecke = CornerRadius::same(RADIUS_KNOPF as u8);
    v.override_text_color = Some(f.text_default);
    v.panel_fill = f.bg_panel;
    v.window_fill = f.bg_raised;
    v.window_stroke = Stroke::new(SIZE_RAND, f.border_strong);
    v.window_corner_radius = CornerRadius::same(RADIUS_KARTE as u8);
    v.menu_corner_radius = CornerRadius::same(RADIUS_KARTE as u8);
    v.window_shadow = egui::Shadow {
        offset: [0, 8],
        blur: 28,
        spread: 0,
        color: f.border_strong,
    };
    v.popup_shadow = v.window_shadow;
    v.extreme_bg_color = f.bg_raised;
    v.faint_bg_color = f.bg_hover;
    v.hyperlink_color = f.akzent_normal;
    v.warn_fg_color = f.warnung_normal;
    v.error_fg_color = f.akzent_tief;
    v.selection.bg_fill = f.akzent_sanft;
    v.selection.stroke = Stroke::new(SIZE_RAND, f.akzent_normal);
    v.text_cursor.stroke = Stroke::new(2.0, f.akzent_normal);
    // Hand auf allem Klickbaren (AGENTS.md §2.12).
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);
    let w = &mut v.widgets;
    for (z, flaeche, linie) in [
        (&mut w.noninteractive, f.bg_panel, f.border_subtle),
        (&mut w.inactive, f.bg_raised, f.border_subtle),
        (&mut w.hovered, f.bg_hover, f.border_strong),
        (&mut w.active, f.bg_hover, f.border_strong),
        (&mut w.open, f.bg_hover, f.border_strong),
    ] {
        z.bg_fill = flaeche;
        z.weak_bg_fill = flaeche;
        z.bg_stroke = Stroke::new(SIZE_RAND, linie);
        z.fg_stroke = Stroke::new(1.5, f.text_default);
        z.corner_radius = ecke;
        z.expansion = 0.0;
    }
    style.visuals = v;
    let s = &mut style.spacing;
    s.item_spacing = egui::vec2(SPACE_2, SPACE_2);
    s.button_padding = egui::vec2(SPACE_3, SPACE_1);
    s.interact_size.y = SIZE_KNOPF;
    s.icon_spacing = SPACE_2;
    s.window_margin = egui::Margin::same(SPACE_4 as i8);
    s.menu_margin = egui::Margin::same(SPACE_1 as i8);
    s.scroll = egui::style::ScrollStyle::floating();
    style.text_styles = [
        (TextStyle::Small, schrift(FONT_SIZE_SM)),
        (TextStyle::Body, schrift(FONT_SIZE_MD)),
        (TextStyle::Button, schrift_mittel(FONT_SIZE_MD)),
        (TextStyle::Monospace, schrift(FONT_SIZE_SM)),
        (TextStyle::Heading, schrift_halbfett(FONT_SIZE_TITEL)),
    ]
    .into();
    ctx.set_global_style(style);
}

/// Bedeutung einer Textfarbe — Ansichten wählen Bedeutungen, keine Farben.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ton {
    Normal,
    Leise,
    Blass,
    Akzent,
    Ok,
    Warnung,
}

pub fn ton(f: &Farben, t: Ton) -> Color32 {
    match t {
        Ton::Normal => f.text_default,
        Ton::Leise => f.text_muted,
        Ton::Blass => f.text_faint,
        Ton::Akzent => f.akzent_normal,
        Ton::Ok => f.ok_normal,
        Ton::Warnung => f.warnung_normal,
    }
}

impl Farben {
    /// Personenfarben 0…6: 0 ist die Akzentfarbe („Ich“), 1…6 die
    /// Personenfarben aus den Tokens (Etappe 2: Person 1, 2, …).
    pub fn person(&self, index: u8) -> Color32 {
        match index {
            0 => self.akzent_normal,
            1 => self.person_1,
            2 => self.person_2,
            3 => self.person_3,
            4 => self.person_4,
            5 => self.person_5,
            _ => self.person_6,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leuchtdichte(c: Color32) -> f32 {
        let k = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * k(c.r()) + 0.7152 * k(c.g()) + 0.0722 * k(c.b())
    }

    fn kontrast(a: Color32, b: Color32) -> f32 {
        let (x, y) = (leuchtdichte(a), leuchtdichte(b));
        let (h, d) = if x > y { (x, y) } else { (y, x) };
        (h + 0.05) / (d + 0.05)
    }

    #[test]
    fn namen_hin_und_zurueck() {
        for t in Thema::ALLE {
            assert_eq!(Thema::aus_name(t.name()), Some(t));
        }
        assert_eq!(Thema::aus_name("rosa"), None);
    }

    #[test]
    fn text_ist_lesbar() {
        for (n, f) in [("hell", &HELL), ("dunkel", &DUNKEL), ("mono", &MONO)] {
            for flaeche in [f.bg_panel, f.bg_raised, f.bg_canvas] {
                assert!(kontrast(f.text_default, flaeche) >= 7.0, "{n}: Text");
                assert!(kontrast(f.text_muted, flaeche) >= 4.5, "{n}: leiser Text");
            }
            assert!(
                kontrast(f.text_on_accent, f.haupt_normal) >= 7.0,
                "{n}: Hauptknopf"
            );
        }
    }

    #[test]
    fn mass_der_swift_fassung() {
        assert_eq!(SIZE_KOPF, 48.0);
        assert_eq!(SIZE_SEITENLEISTE, 264.0);
        assert_eq!(RADIUS_PAPIER, 14.0);
    }

    #[test]
    fn personenfarben_sind_unterscheidbar() {
        // Die sechs Personenfarben (plus Akzent für „Ich“) dürfen sich nicht
        // gleichen — sonst kann man Sprecher nicht auseinanderhalten.
        for (name, f) in [("hell", &HELL), ("dunkel", &DUNKEL)] {
            let mut farben = vec![f.akzent_normal];
            for i in 1..=6 {
                farben.push(f.person(i));
            }
            for i in 0..farben.len() {
                for j in (i + 1)..farben.len() {
                    assert_ne!(farben[i], farben[j], "{name}: Farbe {i} == {j}");
                }
            }
        }
    }
}

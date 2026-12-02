//! Das Symbol in der Menüleiste (macOS) bzw. im Infobereich (Linux, über
//! StatusNotifierItem): Aufnahme starten/stoppen, Fenster zeigen, Beenden.
//! So läuft DictaFlow mit geschlossenem Fenster weiter.

use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::protokoll;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeistenBefehl {
    Umschalten,
    Zeigen,
    Beenden,
}

pub struct Leiste {
    _symbol: TrayIcon,
    aufnahme: MenuItem,
    ids: [MenuId; 3],
    ereignisse: Receiver<MenuId>,
}

impl Leiste {
    /// Muss auf dem Haupt-Thread laufen, während die Ereignisschleife läuft.
    pub fn neu(wecken: Arc<dyn Fn() + Send + Sync>) -> Option<Self> {
        let bild =
            image::load_from_memory(include_bytes!("../../../../packaging/icons/leiste.png"))
                .ok()?
                .into_rgba8();
        let (b, h) = bild.dimensions();
        let icon = Icon::from_rgba(bild.into_raw(), b, h).ok()?;
        let aufnahme = MenuItem::new("Aufnahme starten", true, None);
        let zeigen = MenuItem::new("DictaFlow zeigen", true, None);
        let beenden = MenuItem::new("DictaFlow beenden", true, None);
        let menue = Menu::new();
        menue.append(&aufnahme).ok()?;
        menue.append(&zeigen).ok()?;
        menue.append(&PredefinedMenuItem::separator()).ok()?;
        menue.append(&beenden).ok()?;
        let (tx, ereignisse) = channel();
        MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
            let _ = tx.send(e.id);
            wecken();
        }));
        // macOS färbt eine Vorlage passend zur Menüleiste; Linux nimmt das Bild so.
        #[cfg(target_os = "macos")]
        let bauer = TrayIconBuilder::new().with_icon_templated(icon);
        #[cfg(not(target_os = "macos"))]
        let bauer = TrayIconBuilder::new().with_icon(icon);
        let symbol = match bauer
            .with_tooltip("DictaFlow")
            .with_menu(Box::new(menue))
            .build()
        {
            Ok(s) => s,
            Err(f) => {
                protokoll!("leiste: kein Symbol ({f})");
                return None;
            }
        };
        let ids = [
            aufnahme.id().clone(),
            zeigen.id().clone(),
            beenden.id().clone(),
        ];
        Some(Self {
            _symbol: symbol,
            aufnahme,
            ids,
            ereignisse,
        })
    }

    pub fn befehle(&self) -> Vec<LeistenBefehl> {
        let mut aus = Vec::new();
        while let Ok(id) = self.ereignisse.try_recv() {
            if id == self.ids[0] {
                aus.push(LeistenBefehl::Umschalten);
            } else if id == self.ids[1] {
                aus.push(LeistenBefehl::Zeigen);
            } else if id == self.ids[2] {
                aus.push(LeistenBefehl::Beenden);
            }
        }
        aus
    }

    pub fn aufnahme_anzeigen(&self, laeuft: bool) {
        self.aufnahme.set_text(if laeuft {
            "Aufnahme beenden"
        } else {
            "Aufnahme starten"
        });
    }
}

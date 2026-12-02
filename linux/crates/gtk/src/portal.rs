//! Push-to-talk via the xdg-desktop-portal GlobalShortcuts interface.
//!
//! This is the Wayland-friendly path: the compositor (KDE Plasma ≥ 6.2, GNOME
//! ≥ 48) owns the shortcut and tells us when it is pressed. It is entirely
//! optional — when the portal or the backend does not offer the interface, we
//! log it and the CLI `--toggle` fallback keeps working.

use std::thread;
use std::time::Instant;

use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use futures_util::StreamExt;

use dictaflow_core::logging;

/// What the shortcut did. Press and release arrive separately so the main loop
/// can offer both styles with one key: hold to talk, or tap to start and tap
/// again to stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hotkey {
    Down(Instant),
    Up(Instant),
}

/// Starts the portal session on its own thread and forwards press and release
/// of the "toggle" shortcut to `tx`.
pub fn start(tx: std::sync::mpsc::Sender<Hotkey>) {
    thread::Builder::new()
        .name("portal-shortcuts".into())
        .spawn(move || run(tx))
        .ok();
}

fn run(tx: std::sync::mpsc::Sender<Hotkey>) {
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => {
            logging::log(&format!("portal: kein Laufzeit-System: {error}"));
            return;
        }
    };

    let outcome = runtime.block_on(async {
        let shortcuts = GlobalShortcuts::new().await?;
        let session = shortcuts.create_session().await?;
        let _request = shortcuts
            .bind_shortcuts(
                &session,
                &[NewShortcut::new("toggle", "Diktat starten oder stoppen")],
                None,
            )
            .await?;

        let activated = shortcuts
            .receive_activated()
            .await?
            .filter(|event| std::future::ready(event.shortcut_id() == "toggle"))
            .map(|_| Hotkey::Down(Instant::now()));
        let deactivated = shortcuts
            .receive_deactivated()
            .await?
            .filter(|event| std::future::ready(event.shortcut_id() == "toggle"))
            .map(|_| Hotkey::Up(Instant::now()));
        logging::log("portal: globaler Hotkey registriert");
        let mut events = futures_util::stream::select(activated, deactivated);
        while let Some(event) = events.next().await {
            if tx.send(event).is_err() {
                break;
            }
        }
        Ok::<(), ashpd::Error>(())
    });

    if let Err(error) = outcome {
        logging::log(&format!(
            "portal: globaler Hotkey nicht verfügbar ({error}) — CLI --toggle nutzen"
        ));
    }
}

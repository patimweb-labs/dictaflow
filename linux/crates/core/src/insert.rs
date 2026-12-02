//! Getting the text into the app that has the focus.
//!
//! Linux has no single answer to this. Wayland deliberately has no API for
//! injecting keys into other windows, X11 has one, and both need a helper
//! installed. The order is: type it if a typing tool exists, otherwise put it on
//! the clipboard and paste it. Never silently do nothing.
//!
//! When pasting, the previous clipboard is put back afterwards — but only if no
//! other program changed it in the meantime.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use anyhow::{bail, Result};

use crate::config::InsertMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Session {
    Wayland,
    X11,
    Unknown,
}

pub fn session() -> Session {
    match std::env::var("XDG_SESSION_TYPE").as_deref() {
        Ok("wayland") => Session::Wayland,
        Ok("x11") => Session::X11,
        _ => {
            if std::env::var_os("WAYLAND_DISPLAY").is_some() {
                Session::Wayland
            } else if std::env::var_os("DISPLAY").is_some() {
                Session::X11
            } else {
                Session::Unknown
            }
        }
    }
}

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

/// Which tool would type for us, if any.
pub fn typing_tool() -> Option<(&'static str, PathBuf)> {
    match session() {
        Session::Wayland => which("wtype").or_else(|| which("ydotool")).map(|path| {
            let name = if path.ends_with("wtype") {
                "wtype"
            } else {
                "ydotool"
            };
            (name, path)
        }),
        Session::X11 => which("xdotool").map(|path| ("xdotool", path)),
        Session::Unknown => None,
    }
}

/// The tool that can write the clipboard, if any.
fn clipboard_write_tool() -> Option<(&'static str, PathBuf)> {
    match session() {
        Session::Wayland => which("wl-copy").map(|path| ("wl-copy", path)),
        Session::X11 => xclip_or_xsel(),
        Session::Unknown => None,
    }
}

/// The tool that can read the clipboard, if any.
fn clipboard_read_tool() -> Option<(&'static str, PathBuf)> {
    match session() {
        Session::Wayland => which("wl-paste").map(|path| ("wl-paste", path)),
        Session::X11 => xclip_or_xsel(),
        Session::Unknown => None,
    }
}

fn xclip_or_xsel() -> Option<(&'static str, PathBuf)> {
    if let Some(path) = which("xclip") {
        return Some(("xclip", path));
    }
    which("xsel").map(|path| ("xsel", path))
}

/// What actually happened, so the caller can say something true in the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Delivered {
    Typed(&'static str),
    Pasted(&'static str),
    Copied(&'static str),
    NotPossible(String),
}

/// Delivers `text` to the focused app according to `mode`.
///
/// `on_copied` is invoked only when the text landed on the clipboard without a
/// paste, so the caller can tell the user to paste manually.
pub fn deliver(text: &str, mode: InsertMode) -> Delivered {
    match mode {
        InsertMode::Type => type_text(text),
        InsertMode::Paste => paste_with_restore(text),
        InsertMode::Auto => {
            if let Some((name, path)) = typing_tool() {
                if type_with(name, &path, text).is_ok() {
                    return Delivered::Typed(name);
                }
            }
            paste_with_restore(text)
        }
    }
}

fn type_text(text: &str) -> Delivered {
    match typing_tool() {
        Some((name, path)) => match type_with(name, &path, text) {
            Ok(()) => Delivered::Typed(name),
            Err(error) => Delivered::NotPossible(error.to_string()),
        },
        None => Delivered::NotPossible(
            "Kein Tipp-Werkzeug gefunden — bitte wtype (Wayland), ydotool oder \
             xdotool (X11) installieren."
                .to_string(),
        ),
    }
}

fn paste_with_restore(text: &str) -> Delivered {
    // Save what was on the clipboard so we can put it back afterwards.
    let previous = read_clipboard();

    if !write_clipboard(text) {
        return Delivered::NotPossible(
            "Kein Werkzeug für die Zwischenablage — bitte wl-clipboard (Wayland) \
             oder xclip/xsel (X11) installieren."
                .to_string(),
        );
    }

    // Paste into the focused app when a typing tool can send Ctrl+V.
    if let Some((name, path)) = typing_tool() {
        if paste_with(name, &path).is_ok() {
            // Give the target app a moment to consume the paste.
            std::thread::sleep(std::time::Duration::from_millis(120));
            restore_clipboard(previous.as_deref(), text);
            return Delivered::Pasted(name);
        }
    }

    // No paste possible: leave the text on the clipboard.
    Delivered::Copied("Zwischenablage")
}

/// Restores the previous clipboard content, but only when it still holds what we
/// put there. Returns `true` when a restore was attempted.
pub fn restore_clipboard(previous: Option<&str>, ours: &str) -> bool {
    let now = read_clipboard();
    if !should_restore(previous, ours, now.as_deref()) {
        return false;
    }
    match previous {
        Some(text) => write_clipboard(text),
        None => false,
    }
}

/// Pure decision: restore `previous` iff the clipboard currently still contains
/// exactly `ours` — i.e. nothing else changed it while we were pasting.
pub fn should_restore(previous: Option<&str>, ours: &str, now: Option<&str>) -> bool {
    if now != Some(ours) {
        return false;
    }
    // Nothing to restore when we never had a previous value.
    previous.is_some()
}

/// Writes `text` to the clipboard without pasting, for the “Kopieren” button.
pub fn copy_to_clipboard(text: &str) -> bool {
    write_clipboard(text)
}

fn read_clipboard() -> Option<String> {
    let (name, path) = clipboard_read_tool()?;
    let mut command = Command::new(&path);
    match name {
        "wl-paste" => {}
        "xclip" => {
            command.args(["-selection", "clipboard", "-o"]);
        }
        "xsel" => {
            command.args(["--clipboard", "--output"]);
        }
        _ => return None,
    }
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn write_clipboard(text: &str) -> bool {
    let Some((name, path)) = clipboard_write_tool() else {
        return false;
    };
    let mut command = Command::new(&path);
    match name {
        "wl-copy" => {}
        "xclip" => {
            command.args(["-selection", "clipboard"]);
        }
        "xsel" => {
            command.args(["--clipboard", "--input"]);
        }
        _ => return false,
    }
    let Ok(mut child) = command.stdin(Stdio::piped()).spawn() else {
        return false;
    };
    let mut stdin = match child.stdin.take() {
        Some(stdin) => stdin,
        None => return false,
    };
    if stdin.write_all(text.as_bytes()).is_err() {
        return false;
    }
    drop(stdin);
    child.wait().map(|status| status.success()).unwrap_or(false)
}

fn type_with(name: &str, path: &PathBuf, text: &str) -> Result<()> {
    let mut command = Command::new(path);
    match name {
        "wtype" => {
            command.arg("--").arg(text);
        }
        "ydotool" => {
            command.arg("type").arg("--").arg(text);
        }
        "xdotool" => {
            command
                .arg("type")
                .arg("--clearmodifiers")
                .arg("--")
                .arg(text);
        }
        _ => bail!("unbekanntes Tipp-Werkzeug {name}"),
    }
    let status = command.status()?;
    if !status.success() {
        bail!("{name} beendet mit {status}");
    }
    Ok(())
}

fn paste_with(name: &str, path: &PathBuf) -> Result<()> {
    let mut command = Command::new(path);
    match name {
        "wtype" => {
            command.args(["-M", "ctrl", "-k", "v", "-m", "ctrl"]);
        }
        "ydotool" => {
            command.args(["key", "29:1", "47:1", "47:0", "29:0"]);
        }
        "xdotool" => {
            command.args(["key", "--clearmodifiers", "ctrl+v"]);
        }
        _ => bail!("unbekanntes Tipp-Werkzeug {name}"),
    }
    let status = command.status()?;
    if !status.success() {
        bail!("{name} beendet mit {status}");
    }
    Ok(())
}

/// Simulates Return, for the "Enter nach dem Einfügen" option.
pub fn press_return() {
    let Some((name, path)) = typing_tool() else {
        return;
    };
    let mut command = Command::new(&path);
    match name {
        "wtype" => {
            command.args(["-k", "Return"]);
        }
        "ydotool" => {
            command.args(["key", "28:1", "28:0"]);
        }
        _ => {
            command.args(["key", "Return"]);
        }
    }
    let _ = command.status();
}

/// A small note that does not need a tray icon: notify-send is everywhere.
pub fn notify(summary: &str, body: &str) {
    if let Some(path) = which("notify-send") {
        let _ = Command::new(path).arg(summary).arg(body).status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_when_clipboard_still_holds_ours() {
        assert!(should_restore(Some("alt"), "neu", Some("neu")));
    }

    #[test]
    fn do_not_restore_when_something_changed_it() {
        assert!(!should_restore(Some("alt"), "neu", Some("was anderes")));
    }

    #[test]
    fn do_not_restore_when_we_never_read_a_previous_value() {
        assert!(!should_restore(None, "neu", Some("neu")));
    }

    #[test]
    fn do_not_restore_when_clipboard_is_now_empty() {
        assert!(!should_restore(Some("alt"), "neu", None));
    }

    #[test]
    fn delivered_pasted_is_consistent_with_typing_mode() {
        // The decision logic has no side effects; just confirm the variants compare.
        assert_ne!(
            Delivered::Typed("wtype"),
            Delivered::Copied("Zwischenablage")
        );
        assert_eq!(Delivered::Copied("xclip"), Delivered::Copied("xclip"));
    }
}

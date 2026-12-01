//! Getting the text into the app that has the focus.
//!
//! Linux has no single answer to this. Wayland deliberately has no API for injecting
//! keys into other windows, X11 has one, and both need a helper installed. So the
//! order is: type it if a typing tool exists, otherwise put it on the clipboard and
//! tell the user to paste. Never silently do nothing.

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
        Session::Wayland => which("wtype")
            .or_else(|| which("ydotool"))
            .map(|path| {
                let name = if path.ends_with("wtype") { "wtype" } else { "ydotool" };
                (name, path)
            }),
        Session::X11 => which("xdotool").map(|path| ("xdotool", path)),
        Session::Unknown => None,
    }
}

fn clipboard_tool() -> Option<(&'static str, PathBuf)> {
    match session() {
        Session::Wayland => which("wl-copy").map(|path| ("wl-copy", path)),
        _ => which("xclip")
            .map(|path| ("xclip", path))
            .or_else(|| which("xsel").map(|path| ("xsel", path))),
    }
}

/// What actually happened, so the caller can say something true in the UI.
pub enum Delivered {
    Typed(&'static str),
    Copied(&'static str),
    NotPossible(String),
}

pub fn deliver(text: &str, mode: InsertMode) -> Delivered {
    let want_typing = matches!(mode, InsertMode::Type | InsertMode::Auto);

    if want_typing {
        if let Some((name, path)) = typing_tool() {
            match type_with(name, &path, text) {
                Ok(()) => return Delivered::Typed(name),
                Err(error) => {
                    if mode == InsertMode::Type {
                        return Delivered::NotPossible(error.to_string());
                    }
                }
            }
        } else if mode == InsertMode::Type {
            return Delivered::NotPossible(
                "Kein Tipp-Werkzeug gefunden (wtype/ydotool/xdotool).".to_string(),
            );
        }
    }

    if let Some((name, path)) = clipboard_tool() {
        if copy_with(name, &path, text).is_ok() {
            return Delivered::Copied(name);
        }
    }

    Delivered::NotPossible(
        "Weder Tippen noch Zwischenablage möglich — Text steht im Fenster.".to_string(),
    )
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
            command.arg("type").arg("--clearmodifiers").arg("--").arg(text);
        }
        _ => bail!("unknown typing tool {name}"),
    }
    let status = command.status()?;
    if !status.success() {
        bail!("{name} beendet mit {status}");
    }
    Ok(())
}

fn copy_with(name: &str, path: &PathBuf, text: &str) -> Result<()> {
    let mut command = Command::new(path);
    match name {
        "wl-copy" => {}
        "xclip" => {
            command.args(["-selection", "clipboard"]);
        }
        "xsel" => {
            command.args(["--clipboard", "--input"]);
        }
        _ => bail!("unknown clipboard tool {name}"),
    }
    let mut child = command.stdin(Stdio::piped()).spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes())?;
    }
    let status = child.wait()?;
    if !status.success() {
        bail!("{name} beendet mit {status}");
    }
    Ok(())
}

/// Simulates Return, for the "Enter after insert" option.
pub fn press_return() {
    if let Some((name, path)) = typing_tool() {
        let mut command = Command::new(path);
        match name {
            "wtype" => {
                command.arg("-k").arg("Return");
            }
            "ydotool" => {
                command.arg("key").arg("28:1").arg("28:0");
            }
            _ => {
                command.arg("key").arg("Return");
            }
        }
        let _ = command.status();
    }
}

/// A small note that does not need a tray icon: notify-send is everywhere.
pub fn notify(summary: &str, body: &str) {
    if let Some(path) = which("notify-send") {
        let _ = Command::new(path).arg(summary).arg(body).status();
    }
}

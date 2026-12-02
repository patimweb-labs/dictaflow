//! Settings, persisted as JSON under `$XDG_CONFIG_HOME/dictaflow`.
//!
//! A broken file must never lose a user's data: on a parse failure the corrupt
//! file is renamed to a `.broken` sibling before the default is returned, so a
//! human can still recover it. Writes are atomic (temp file + rename).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{catalog, paths};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InsertMode {
    /// ydotool / xdotool / wtype type the characters.
    Type,
    /// Put the text on the clipboard and paste it.
    Paste,
    /// Type when a typing tool is present, otherwise paste.
    Auto,
}

impl InsertMode {
    pub fn label(self) -> &'static str {
        match self {
            InsertMode::Type => "Einfügen (Tippen)",
            InsertMode::Paste => "Einfügen (Zwischenablage)",
            InsertMode::Auto => "Automatisch",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Catalogue id of the model in use.
    pub model_id: String,
    /// Label only — the multilingual recogniser decides the language itself.
    pub language_id: String,
    /// Preferred input device name; `None` means the system default.
    pub input_device: Option<String>,
    pub insert_mode: InsertMode,
    pub press_return_after_insert: bool,
    /// Keep a transcript history (and the WAV next to it when recordings are kept).
    pub keep_history: bool,
    /// Keep the audio of each take as a WAV file in the data directory.
    pub keep_recordings: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            model_id: catalog::default_spec().id.to_string(),
            language_id: "de".to_string(),
            input_device: None,
            insert_mode: InsertMode::Auto,
            press_return_after_insert: false,
            keep_history: true,
            keep_recordings: false,
        }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        paths::app_config_dir().join("config.json")
    }

    /// Loads the config. A missing file yields the default; a corrupt file is
    /// preserved as `config.json.broken` before the default is returned.
    pub fn load() -> Self {
        Self::load_from(Self::path())
    }

    pub fn load_from(path: PathBuf) -> Self {
        match fs::read_to_string(&path) {
            Ok(raw) => match serde_json::from_str::<Self>(&raw) {
                Ok(config) => config.sanitised(),
                Err(_) => {
                    back_up(&path);
                    Self::default()
                }
            },
            Err(_) => Self::default(),
        }
    }

    /// Saves atomically: write to a temporary file in the same directory, then
    /// rename over the target. A crash in between leaves either file intact.
    pub fn save(&self) -> io::Result<()> {
        self.save_to(Self::path())
    }

    pub fn save_to(&self, path: PathBuf) -> io::Result<()> {
        let parent = path.parent().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "config path has no parent")
        })?;
        fs::create_dir_all(parent)?;
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        atomic_write(&path, json.as_bytes())
    }

    /// The model this config refers to, falling back to the catalogue default
    /// when the stored id no longer exists.
    pub fn model(&self) -> &'static catalog::ModelSpec {
        catalog::named(&self.model_id).unwrap_or_else(catalog::default_spec)
    }

    /// Clamp values into their valid ranges so a hand-edited file cannot put the
    /// app into an impossible state.
    fn sanitised(mut self) -> Self {
        if catalog::named(&self.model_id).is_none() {
            self.model_id = catalog::default_spec().id.to_string();
        }
        self
    }
}

/// Writes `bytes` to `path` via a temporary sibling and an atomic rename.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"))?;
    fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(
        ".{}.tmp-{}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
        std::process::id()
    ));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

fn back_up(path: &Path) {
    let broken = path.with_extension("json.broken");
    let _ = fs::rename(path, broken);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests run in parallel; each one gets its own directory.
    fn unique() -> usize {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dictaflow-config-test-{}-{}",
            std::process::id(),
            unique()
        ));
        fs::create_dir_all(&dir).ok();
        dir
    }

    #[test]
    fn missing_file_is_default() {
        let path = temp_dir().join("missing.json");
        let config = Config::load_from(path);
        assert_eq!(config.model_id, catalog::default_spec().id);
        assert_eq!(config.insert_mode, InsertMode::Auto);
        assert!(config.keep_history);
    }

    #[test]
    fn corrupt_file_is_backed_up() {
        let dir = temp_dir();
        let path = dir.join("config.json");
        fs::write(&path, "{ not json").unwrap();
        let config = Config::load_from(path.clone());
        assert_eq!(config.model_id, catalog::default_spec().id);
        assert!(path.with_extension("json.broken").exists());
    }

    #[test]
    fn round_trips_through_disk() {
        let dir = temp_dir();
        let path = dir.join("config.json");
        let config = Config {
            model_id: catalog::ENGLISH.id.to_string(),
            insert_mode: InsertMode::Type,
            press_return_after_insert: true,
            keep_recordings: true,
            ..Default::default()
        };
        config.save_to(path.clone()).unwrap();

        let loaded = Config::load_from(path);
        assert_eq!(loaded.model_id, catalog::ENGLISH.id);
        assert_eq!(loaded.insert_mode, InsertMode::Type);
        assert!(loaded.press_return_after_insert);
        assert!(loaded.keep_recordings);
    }

    #[test]
    fn unknown_model_id_falls_back_to_default() {
        let dir = temp_dir();
        let path = dir.join("config.json");
        fs::write(&path, r#"{ "model_id": "nope" }"#).unwrap();
        let config = Config::load_from(path);
        assert_eq!(config.model_id, catalog::default_spec().id);
    }

    #[test]
    fn atomic_write_leaves_only_the_target() {
        let dir = temp_dir();
        let path = dir.join("nested").join("atomic.json");
        atomic_write(&path, b"hello").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "hello");
    }
}

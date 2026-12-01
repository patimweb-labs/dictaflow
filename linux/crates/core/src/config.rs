//! Where the Linux build keeps its settings and models.
//!
//! The keys mirror the macOS `UserDefaults`, so a config file can be carried over:
//! `modelID`, `languageID`, `pressReturnAfterInsert`, `targetApp`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::catalog;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Catalogue id of the model in use.
    pub model_id: String,
    /// Etikett only — the recogniser decides the language itself.
    pub language_id: String,
    /// Which speech pipeline to drive. A bound app is brought forward first.
    pub target_app: Option<String>,
    pub insert_mode: InsertMode,
    pub press_return_after_insert: bool,
    /// Keep the text after inserting, in a plain file next to the config.
    pub keep_history: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InsertMode {
    /// ydotool / xdotool type the characters.
    Type,
    /// Put the text on the clipboard and paste it.
    Paste,
    /// Type when a typing tool is present, otherwise paste.
    Auto,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            model_id: catalog::MULTILINGUAL.id.to_string(),
            language_id: "de".to_string(),
            target_app: None,
            insert_mode: InsertMode::Auto,
            press_return_after_insert: false,
            keep_history: true,
        }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("dictaflow")
            .join("config.json")
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self)?)
    }

    pub fn model(&self) -> &'static catalog::ModelSpec {
        catalog::named(&self.model_id).unwrap_or(&catalog::MULTILINGUAL)
    }
}

pub fn models_root() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("dictaflow")
        .join("models")
}

pub fn history_path() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("dictaflow")
        .join("history.jsonl")
}

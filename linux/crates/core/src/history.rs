//! The transcript history, kept as a JSON array under `$XDG_DATA_HOME/dictaflow`.
//!
//! At most [`MAX_ITEMS`] entries survive; the newest is first. Writes are atomic
//! and a corrupt file is preserved rather than silently dropped.

use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::config::atomic_write;
use crate::paths;

pub const MAX_ITEMS: usize = 30;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryItem {
    pub id: String,
    pub text: String,
    /// Audio length in seconds.
    pub seconds: f64,
    /// Decode speed: how much faster than real time the model ran.
    pub factor: f64,
    /// Unix timestamp, seconds since the epoch.
    pub timestamp: i64,
    /// Whether a WAV file was kept alongside this entry.
    pub has_audio: bool,
}

impl HistoryItem {
    pub fn new(text: String, seconds: f64, factor: f64, has_audio: bool) -> Self {
        let timestamp = chrono::Utc::now().timestamp();
        Self {
            id: Uuid::new_v4().to_string(),
            text,
            seconds,
            factor,
            timestamp,
            has_audio,
        }
    }

    /// A compact label for the list: today → "14:02", yesterday → "Gestern",
    /// anything older → "3. Apr".
    pub fn date_label(&self) -> String {
        use chrono::TimeZone;
        let local = chrono::Local.timestamp_opt(self.timestamp, 0);
        let date = match local.single() {
            Some(date) => date.date_naive(),
            None => return String::new(),
        };
        let today = chrono::Local::now().date_naive();
        if date == today {
            local
                .single()
                .map(|dt| dt.format("%H:%M").to_string())
                .unwrap_or_default()
        } else if date == today - chrono::Days::new(1) {
            "Gestern".to_string()
        } else {
            date.format("%d. %b").to_string()
        }
    }

    /// The audio length as "m:ss".
    pub fn duration_label(&self) -> String {
        let total = self.seconds.round() as i64;
        format!("{}:{:02}", total / 60, total % 60)
    }
}

#[derive(Debug, Default)]
pub struct History {
    items: Vec<HistoryItem>,
}

impl History {
    pub fn load() -> Self {
        Self::load_from(paths::history_path())
    }

    pub fn load_from(path: PathBuf) -> Self {
        let raw = match std::fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(_) => return Self::default(),
        };
        match serde_json::from_str::<Vec<HistoryItem>>(&raw) {
            Ok(mut items) => {
                items.truncate(MAX_ITEMS);
                Self { items }
            }
            Err(_) => {
                let broken = path.with_extension("json.broken");
                let _ = std::fs::rename(&path, broken);
                Self::default()
            }
        }
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_to(paths::history_path())
    }

    pub fn save_to(&self, path: PathBuf) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(&self.items)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        atomic_write(&path, json.as_bytes())
    }

    pub fn items(&self) -> &[HistoryItem] {
        &self.items
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Adds an item at the front, trimming to [`MAX_ITEMS`].
    pub fn push(&mut self, item: HistoryItem) {
        self.items.insert(0, item);
        self.items.truncate(MAX_ITEMS);
    }

    pub fn remove(&mut self, id: &str) -> Option<HistoryItem> {
        let index = self.items.iter().position(|item| item.id == id)?;
        Some(self.items.remove(index))
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn get(&self, id: &str) -> Option<&HistoryItem> {
        self.items.iter().find(|item| item.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path() -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        std::env::temp_dir().join(format!(
            "dictaflow-history-test-{}-{}.json",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
    }

    fn item(text: &str) -> HistoryItem {
        HistoryItem::new(text.to_string(), 5.0, 60.0, false)
    }

    #[test]
    fn missing_file_is_empty() {
        let history = History::load_from(PathBuf::from("/nonexistent/dictaflow/history.json"));
        assert!(history.is_empty());
    }

    #[test]
    fn corrupt_file_is_backed_up() {
        let path = temp_path();
        std::fs::write(&path, "not json").unwrap();
        let history = History::load_from(path.clone());
        assert!(history.is_empty());
        assert!(path.with_extension("json.broken").exists());
        let _ = std::fs::remove_file(path.with_extension("json.broken"));
    }

    #[test]
    fn round_trips_through_disk() {
        let path = temp_path();
        let mut history = History::default();
        history.push(item("hallo"));
        history.push(item("welt"));
        history.save_to(path.clone()).unwrap();

        let loaded = History::load_from(path.clone());
        assert_eq!(loaded.len(), 2);
        // Newest first.
        assert_eq!(loaded.items()[0].text, "welt");
        assert_eq!(loaded.items()[1].text, "hallo");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn caps_at_thirty_items() {
        let mut history = History::default();
        for i in 0..50 {
            history.push(item(&format!("eintrag {i}")));
        }
        assert_eq!(history.len(), MAX_ITEMS);
        assert_eq!(history.items()[0].text, "eintrag 49");
    }

    #[test]
    fn remove_and_clear_work() {
        let mut history = History::default();
        let first = item("a");
        let id = first.id.clone();
        history.push(first);
        history.push(item("b"));
        assert_eq!(history.len(), 2);

        assert!(history.remove(&id).is_some());
        assert_eq!(history.len(), 1);
        assert!(history.remove(&id).is_none());

        history.clear();
        assert!(history.is_empty());
    }

    #[test]
    fn duration_label_is_mm_ss() {
        let mut i = item("x");
        i.seconds = 65.0;
        assert_eq!(i.duration_label(), "1:05");
        i.seconds = 9.6;
        assert_eq!(i.duration_label(), "0:10");
    }
}

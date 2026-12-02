//! A tiny rotating file log.
//!
//! The GUI writes nothing to stdout, so a log file is where a misbehaving
//! microphone, model or portal shows up. Rotation keeps the file bounded: when
//! it passes 1 MiB it is moved to `dictaflow.log.1` and a fresh file starts.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

use crate::paths;

const MAX_BYTES: u64 = 1 << 20;

struct Logger {
    path: std::path::PathBuf,
}

static LOGGER: Mutex<Option<Logger>> = Mutex::new(None);

/// Opens (or re-opens) the log file for this process.
pub fn init() {
    let Ok(mut guard) = LOGGER.lock() else {
        return;
    };
    if guard.is_some() {
        return;
    }
    *guard = Some(Logger {
        path: paths::log_path(),
    });
}

/// Appends a line. Timestamps in UTC so the file is easy to correlate with CI.
pub fn log(message: &str) {
    init();
    let line = format!(
        "{} {}\n",
        chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ"),
        message
    );
    let Ok(mut guard) = LOGGER.lock() else {
        return;
    };
    let Some(logger) = guard.as_mut() else {
        return;
    };
    if let Some(parent) = logger.path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    rotate_if_needed(&logger.path);

    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&logger.path)
    {
        let _ = file.write_all(line.as_bytes());
    }
}

fn rotate_if_needed(path: &Path) {
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    if meta.len() < MAX_BYTES {
        return;
    }
    let rotated = path.with_extension("log.1");
    let _ = fs::rename(path, &rotated);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_moves_oversized_file() {
        let dir = std::env::temp_dir().join(format!("dictaflow-log-rotate-{}", std::process::id()));
        fs::create_dir_all(&dir).ok();
        let path = dir.join("dictaflow.log");
        fs::write(&path, vec![b'x'; MAX_BYTES as usize]).unwrap();

        rotate_if_needed(&path);

        assert!(!path.exists(), "original should be rotated away");
        assert!(dir.join("dictaflow.log.1").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn small_file_is_untouched() {
        let dir = std::env::temp_dir().join(format!("dictaflow-log-small-{}", std::process::id()));
        fs::create_dir_all(&dir).ok();
        let path = dir.join("dictaflow.log");
        fs::write(&path, b"kurz").unwrap();

        rotate_if_needed(&path);
        assert!(path.exists());
        assert!(!dir.join("dictaflow.log.1").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}

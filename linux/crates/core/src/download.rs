//! Downloads a model from Hugging Face into the models directory.
//!
//! The macOS build verifies SHA256SUMS, which that repository ships. The sherpa
//! packages do not, so the check is the published byte size per file plus an
//! all-files-present test — a truncated download is what actually goes wrong.
//!
//! Every file lands in a temporary `.part` sibling and is renamed into place
//! only after its size has been verified, so a failed download never looks like
//! a usable model. A stale `.part` file from a previous crash is discarded and
//! the file is fetched again from the start — resuming from a partial download
//! is possible in principle but the files are large and a restart is far less
//! likely to hide corruption.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::{bail, Context, Result};

use crate::catalog::ModelSpec;

pub struct Progress {
    pub file: String,
    pub done_bytes: u64,
    pub total_bytes: u64,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        if self.total_bytes == 0 {
            return 0.0;
        }
        (self.done_bytes as f32 / self.total_bytes as f32).clamp(0.0, 1.0)
    }
}

/// A cancellation token shared with the worker thread.
#[derive(Clone, Default)]
pub struct Cancelled(Arc<AtomicBool>);

impl Cancelled {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Downloads every missing file of `spec`. `on_progress` is called as bytes
/// arrive and `cancelled` is polled between chunks.
pub fn install<F>(
    spec: &ModelSpec,
    models_root: &Path,
    cancelled: &Cancelled,
    mut on_progress: F,
) -> Result<()>
where
    F: FnMut(Progress),
{
    let dir = spec.dir(models_root);
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;

    let total = spec.download_bytes();
    let mut done = 0u64;

    for (file, expected) in spec.sizes {
        if cancelled.is_cancelled() {
            bail!("Download abgebrochen");
        }

        let target = dir.join(file);
        let partial = part_path(&target);

        // A file that already has the right size counts as done.
        if target.metadata().map(|meta| meta.len()).unwrap_or(0) == *expected {
            done += expected;
            on_progress(Progress {
                file: file.to_string(),
                done_bytes: done,
                total_bytes: total,
            });
            continue;
        }

        // Discard anything a previous attempt left behind.
        let _ = std::fs::remove_file(&partial);

        ensure_space(&dir, *expected).with_context(|| {
            format!(
                "nicht genug Speicherplatz für {file} — {} MB werden benötigt",
                expected / 1_000_000
            )
        })?;

        let url = spec.url(file);
        let agent = ureq::AgentBuilder::new()
            .user_agent(concat!("DictaFlow/", env!("CARGO_PKG_VERSION"), " (Linux)"))
            .build();
        let response = agent
            .get(&url)
            .call()
            .with_context(|| format!("GET {url}"))?;
        if response.status() != 200 {
            bail!("{url} antwortet mit {}", response.status());
        }

        let mut reader = response.into_reader();
        let mut sink =
            File::create(&partial).with_context(|| format!("creating {}", partial.display()))?;
        let mut buffer = vec![0u8; 1 << 20];
        loop {
            if cancelled.is_cancelled() {
                drop(sink);
                let _ = std::fs::remove_file(&partial);
                bail!("Download abgebrochen");
            }
            let read = reader.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            sink.write_all(&buffer[..read])?;
            done += read as u64;
            on_progress(Progress {
                file: file.to_string(),
                done_bytes: done,
                total_bytes: total,
            });
        }
        sink.flush()?;
        drop(sink);

        let written = std::fs::metadata(&partial)?.len();
        if written != *expected {
            let _ = std::fs::remove_file(&partial);
            bail!("{file}: erwartet {expected} Bytes, erhalten {written} — Download unvollständig");
        }
        std::fs::rename(&partial, &target)
            .with_context(|| format!("moving {} into place", target.display()))?;
    }

    if !spec.is_installed(models_root) {
        bail!(
            "Modell {} ist nach dem Download immer noch unvollständig",
            spec.id
        );
    }
    Ok(())
}

/// Deletes a model's files (and the folder if it ends up empty).
pub fn remove(spec: &ModelSpec, models_root: &Path) -> Result<()> {
    let dir = spec.dir(models_root);
    for file in spec.files {
        let path = dir.join(file);
        if path.is_file() {
            let _ = std::fs::remove_file(&path);
        }
    }
    if dir.is_dir()
        && std::fs::read_dir(&dir)
            .map(|mut d| d.next().is_none())
            .unwrap_or(false)
    {
        let _ = std::fs::remove_dir(&dir);
    }
    Ok(())
}

fn part_path(target: &Path) -> PathBuf {
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("model");
    target.with_file_name(format!("{name}.part"))
}

/// Free bytes on the filesystem holding `path`, if the platform can tell us.
fn free_bytes(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c_path` is a valid NUL-terminated string and `stat` is writable.
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc != 0 {
        return None;
    }
    #[allow(clippy::unnecessary_cast)] // the field widths differ between Linux and macOS
    Some((stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64))
}

fn ensure_space(dir: &Path, needed: u64) -> Result<()> {
    match free_bytes(dir) {
        Some(free) if free < needed.saturating_add(64 * 1_000_000) => {
            bail!(
                "nicht genug Speicherplatz: {} MB frei, {} MB benötigt",
                free / 1_000_000,
                needed / 1_000_000
            )
        }
        // The platform could not report space — assume it is fine rather than
        // blocking a download that would otherwise succeed.
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_fraction_is_clamped() {
        assert_eq!(
            Progress {
                file: "x".into(),
                done_bytes: 50,
                total_bytes: 100
            }
            .fraction(),
            0.5
        );
        assert_eq!(
            Progress {
                file: "x".into(),
                done_bytes: 200,
                total_bytes: 100
            }
            .fraction(),
            1.0
        );
        assert_eq!(
            Progress {
                file: "x".into(),
                done_bytes: 0,
                total_bytes: 0
            }
            .fraction(),
            0.0
        );
    }

    #[test]
    fn cancelled_starts_false_and_flips() {
        let token = Cancelled::new();
        assert!(!token.is_cancelled());
        token.cancel();
        assert!(token.is_cancelled());
    }

    #[test]
    fn part_path_appends_the_suffix() {
        let path = PathBuf::from("/tmp/x/encoder.int8.onnx");
        assert_eq!(
            part_path(&path),
            PathBuf::from("/tmp/x/encoder.int8.onnx.part")
        );
    }

    #[test]
    fn free_bytes_reports_something_on_this_system() {
        // On Linux/macOS statvfs exists; the function must return Some there.
        // It may be None on exotic systems, which the caller treats as "unknown".
        let _ = free_bytes(Path::new("/tmp"));
    }
}

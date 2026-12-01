//! Downloads a model from Hugging Face into the models directory.
//!
//! The macOS build verifies SHA256SUMS, which that repository ships. These sherpa
//! packages do not, so the check is the published byte size per file plus an
//! all-files-present test — a truncated download is what actually goes wrong.

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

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

pub fn install<F>(spec: &ModelSpec, models_root: &Path, mut on_progress: F) -> Result<()>
where
    F: FnMut(Progress),
{
    let dir = spec.dir(models_root);
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;

    let total = spec.download_bytes();
    let mut done = 0u64;

    for (file, expected) in spec.sizes {
        let target = dir.join(file);
        if target.metadata().map(|meta| meta.len()).unwrap_or(0) == *expected {
            done += expected;
            on_progress(Progress {
                file: file.to_string(),
                done_bytes: done,
                total_bytes: total,
            });
            continue;
        }

        let url = spec.url(file);
        let agent = ureq::AgentBuilder::new()
            .user_agent(concat!("DictaFlow/", env!("CARGO_PKG_VERSION"), " (Linux)"))
            .build();
        let response = agent.get(&url).call().with_context(|| format!("GET {url}"))?;
        if response.status() != 200 {
            bail!("{url} answered {}", response.status());
        }

        let mut reader = response.into_reader();
        let partial = target.with_extension("part");
        let mut sink = File::create(&partial)?;
        let mut buffer = vec![0u8; 1 << 20];
        loop {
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
            bail!("{file}: expected {expected} bytes, got {written} — download incomplete");
        }
        std::fs::rename(&partial, &target)?;
    }

    if !spec.is_installed(models_root) {
        bail!("model {} is still incomplete after the download", spec.id);
    }
    Ok(())
}

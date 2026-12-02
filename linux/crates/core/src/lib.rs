//! DictaFlow on Linux — the parts that are not the window.
//!
//! Everything here is independent of GTK so it can be tested and reused from
//! the command line. No module performs blocking work on the caller's thread
//! unless it has to; the GUI drives the long-running pieces from workers.

pub mod asr;
pub mod audio;
pub mod catalog;
pub mod config;
pub mod decode;
pub mod download;
pub mod history;
pub mod insert;
pub mod logging;
pub mod paths;
pub mod text;

pub use config::Config;
pub use paths::{app_data_dir, history_path, models_root, recordings_dir};

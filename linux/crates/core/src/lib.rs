//! DictaFlow on Linux — the parts that are not the window.

pub mod asr;
pub mod audio;
pub mod catalog;
pub mod config;
pub mod download;
pub mod insert;

pub use config::{models_root, Config};

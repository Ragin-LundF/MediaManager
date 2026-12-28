//! Headless UI tests, one module per feature.

mod backend;
mod harness;
mod library;
#[cfg(target_os = "macos")]
mod pictures;
mod shell;

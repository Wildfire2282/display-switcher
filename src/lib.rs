//! Display Switcher: Windows tray tool for switching monitor topologies.
//!
//! Library crate holds all logic; `main.rs` is a minimal entry point.
//!
//! # Architecture
//!
//! - `app` — runtime state, `Action` dispatch, message pump
//! - `domain` — CCD display topology (pure business logic, no UI)
//! - `hotkey` — global hotkeys mapped into [`app::Action`]
//! - `platform` — Windows wrappers (instance, autostart, dialog, shell)
//! - `ui` — tray icon, menu, tooltip
//!
//! One-way dependencies: `main` -> `app` -> {`ui`, `domain`} -> `platform`.
//! `ui` never calls Win32 directly; `domain` never depends on `ui`/`app`.
// Remaining multiple-crate-version duplicates are baseline-inherent (`syn`
// 2 via tracing-attributes/windows-implement vs `syn` 3 via serde_derive /
// thiserror-impl); re-check on dependency bumps with `cargo tree -d`.
#![allow(clippy::multiple_crate_versions)]

/// Kebab-case tool id: mutex name and config/log directory base.
pub const TOOL_ID_KEBAB: &str = "display-switcher";
/// PascalCase tool id: autostart display name only.
pub const TOOL_ID_PASCAL: &str = "DisplaySwitcher";
/// Canonical single-instance mutex name derived from [`TOOL_ID_KEBAB`].
pub const SINGLE_INSTANCE_ID: &str = "display-switcher-single-instance-v1";

pub mod app;
pub mod domain;
pub mod hotkey;
pub mod platform;
pub mod ui;

pub use app::{App, RunError};
pub use platform::SingleInstanceGuard;

/// Install the `tracing` file sink under `%LOCALAPPDATA%\<Tool>\logs\`.
///
/// Called once from `main` before anything else; libraries only emit events.
pub fn init_logging() {
    use tracing_subscriber::fmt::writer::MakeWriterExt as _;

    let dir = std::env::var("LOCALAPPDATA")
        .map(|base| {
            std::path::PathBuf::from(base)
                .join(TOOL_ID_PASCAL)
                .join("logs")
        })
        .ok();
    let file_appender = dir.and_then(|dir| {
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join("display-switcher.log");
        // Bound growth: a resident process appending at debug level for
        // months would otherwise grow the log without limit. Oversized
        // files start over at launch (the previous run's tail is the
        // least valuable part to keep).
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > 1_048_576) {
            let _ = std::fs::remove_file(&path);
        }
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()?;
        Some(tracing_subscriber::fmt::writer::BoxMakeWriter::new(
            std::sync::Mutex::new(file),
        ))
    });
    // Windowless release builds have no console: prefer the log file and fall
    // back to stderr (visible under a debugger or a dev console).
    let writer = file_appender.unwrap_or_else(|| {
        tracing_subscriber::fmt::writer::BoxMakeWriter::new(
            std::io::stderr.with_max_level(tracing::Level::WARN),
        )
    });
    // Static level gate, not `EnvFilter`: the regex engine behind env-filter
    // costs ~200KB of tables for a resident tray that always wants the same
    // file verbosity (debug log, warnings on stderr fallback).
    let subscriber = tracing_subscriber::fmt()
        .with_writer(writer)
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    let _ = tracing::subscriber::set_global_default(subscriber);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_id_mapping_is_stable() {
        assert_eq!(TOOL_ID_KEBAB, "display-switcher");
        assert_eq!(TOOL_ID_PASCAL, "DisplaySwitcher");
        assert_eq!(
            SINGLE_INSTANCE_ID,
            format!("{TOOL_ID_KEBAB}-single-instance-v1")
        );
    }
}

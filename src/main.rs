//! Binary entry: install logging and guards, then hand off to [`App::run`].
#![windows_subsystem = "windows"]
// Same baseline-inherent duplicates as the lib (see `lib.rs`); the binary is
// a separate crate root so the allow must repeat here.
#![allow(clippy::multiple_crate_versions)]

use display_switcher::{
    App, SingleInstanceGuard, TOOL_ID_PASCAL, platform::show_critical, platform::show_error,
};
use std::process::exit;

fn main() {
    init_logging();
    // Dialog only, no `exit`: returning lets unwinding run destructors
    // (hotkey unregister, tray removal) before the process exits 101.
    std::panic::set_hook(Box::new(|info| {
        show_error(&info.to_string());
    }));
    let Some(_guard) = SingleInstanceGuard::acquire().unwrap_or_else(|err| {
        show_error(&err.to_string());
        exit(1);
    }) else {
        exit(0);
    };
    let mut app = App::new();
    let result = app.run();
    drop(app);
    if let Err(err) = result {
        show_critical(&err.to_string());
        exit(1);
    }
}

/// Install the `tracing` file sink under `%LOCALAPPDATA%\<Tool>\logs\`.
///
/// Subscriber installation is a binary-entry concern: the library crate
/// only emits events and never installs a global subscriber.
fn init_logging() {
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

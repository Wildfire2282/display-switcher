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

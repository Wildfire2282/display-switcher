//! Display Switcher: Windows tray tool for switching monitor topologies.
//!
//! Library crate holds all logic; `main.rs` is a minimal entry point.
//!
//! # Architecture
//!
//! - `app` — runtime state, `Action` dispatch, message pump
//! - `domain` — CCD display topology (pure business logic, no UI)
//! - `platform` — Windows wrappers (hotkeys, instance, autostart, dialog, shell, logging, CCD)
//! - `ui` — tray icon, menu, tooltip
//!
//! One-way dependencies: `main` -> `app` -> {`ui`, `domain`} -> `platform`.
//! `ui` never calls Win32 directly; `domain` never depends on `ui`/`app`.
// Baseline-inherent duplicates in the graph this crate builds for Windows:
// `windows`' proc-macros are on syn 2 while thiserror-impl 2 is on syn 3,
// and windows-sys (via muda/tray-icon) carries windows-link beside
// windows-core's. Locked: removing one is a dependency decision, not a
// code change; re-check with `cargo tree -d` on dependency bumps — a new
// duplicate in the graph we build is a review failure, not a line to
// add here.
#![allow(clippy::multiple_crate_versions)]

/// Kebab-case tool id: mutex name and config/log directory base.
pub const TOOL_ID_KEBAB: &str = "display-switcher";
/// PascalCase tool id: autostart display name only.
pub const TOOL_ID_PASCAL: &str = "DisplaySwitcher";
/// Canonical single-instance mutex name derived from [`TOOL_ID_KEBAB`].
pub const SINGLE_INSTANCE_ID: &str = "display-switcher-single-instance-v1";

pub mod app;
pub mod domain;
pub(crate) mod platform;
pub(crate) mod ui;

pub use app::{App, RunError};
// Curated re-exports for the binary entry point and the live autostart
// test: `main` (a separate crate) names these by hand, so they are `pub`
// with this justification; the rest of `platform`/`ui` stays crate-private.
pub use platform::autostart::{AutostartState, autostart_state, set_autostart};
pub use platform::dialog::{show_critical, show_error};
pub use platform::instance::SingleInstanceGuard;
pub use platform::logging::init_logging;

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

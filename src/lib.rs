//! Display Switcher — Windows tray tool for switching monitor topologies.
//!
//! Library crate holds all logic; `main.rs` installs logging and the
//! single-instance guard, then hands off to `App::run`.
//!
//! # Architecture
//!
//! - `app` — runtime state and loop policy: `Action` dispatch
//!   (`app::action`), event routing (`app::handler`), per-frame drains
//!   (`app::poll`), startup wiring (`app::setup`), pure step math
//!   (`app::steps`)
//! - `domain` — CCD topology over neutral path records: pure derivation
//!   plus the [`DisplayBackend`](crate::domain::DisplayBackend) port; no
//!   Win32, no UI
//! - `platform` — every Win32 call: CCD backend (`platform::ccd`),
//!   hotkeys, single instance, autostart, dialogs, links, pump, logging
//! - `ui` — tray icon, menu, tooltip, i18n; renders a `UiState` snapshot
//!
//! One-way dependencies: `main` -> `app` -> {`ui`, `domain`} -> `platform`.
//! `platform::ccd` and `platform`'s other leaves own the Win32 surface;
//! `tests/architecture.rs` enforces that instead of trusting a reader.
//!
//! # Where to look
//!
//! Unit tests live in a sibling `tests.rs` next to the module they test
//! (an inline `mod tests` is capped at 50 lines), so a production read
//! never drags them along.
//!
//! - switch modes / no-op rules → `domain::DisplayBackend` docs,
//!   `platform::ccd`
//! - which monitor is checked / tooltip text → `ui::menu`, `ui::tooltip`
//! - tray clicks, menu events, hotkey ids → `app::poll`, `app::handler`,
//!   `app::action`
//! - burst debounce → `app::steps`; the loop itself → `app`
//! - autostart → `platform::autostart`; single instance → `platform::instance`
//! - language resolution → `platform::locale`, `ui::i18n`
//!
//! # Behaviour
//!
//! - **Single display** lights one connected monitor by its stable
//!   hardware id; **Duplicate** clones one image onto every lit target;
//!   **Extend** spans distinct sources. Exactly one menu entry is
//!   checked. A switch to the already-live topology is a no-op (no
//!   modeset flash); Duplicate on a single lit target also stays put.
//! - A monitor is keyed by `(adapterId.LowPart, targetId)`, sorted
//!   ascending; enumeration, menu order and hotkey slots follow that
//!   sort. CCD target ids are driver-assigned: after replug or driver
//!   update the same panel may reappear under a new id — Refresh
//!   re-enumerates, re-pick if the choice looks stale.
//! - The tooltip names the live topology (single: the monitor's name;
//!   several lit: `Extended (N)` / `Duplicate (N)`; none: the tool name).
//! - Left-clicking the tray icon refreshes without opening the menu
//!   (right-click opens it). Display-change bursts coalesce through a
//!   100ms debounce into exactly one refresh.
//! - Language is session-scoped (Follow System / 中文 / English); a
//!   runtime `intl` change rebuilds labels in Follow-System mode.
//!   Traditional-Chinese locales fall back to English (untranslated).
//! - Autostart is the per-user `Run` value holding the quoted current
//!   exe path; a stale/unquoted entry is rewritten canonically at
//!   startup, preserving a Task Manager disable. The toggle is inert
//!   while the state cannot be read.
//! - Logging: file at `%LOCALAPPDATA%\DisplaySwitcher\logs\` (DEBUG,
//!   oversized files restart at launch), stderr fallback at WARN.
//!
//! # Invariants
//!
//! - The tray tooltip is the feedback channel here (unlike the sibling
//!   audio-switcher overlay): keep it one line within its budget.
//! - `MonitorKey`'s two halves are both plain `u32`s; never swap them at
//!   a call site, and never key anything by enumeration order.
//!
//! # Comments
//!
//! Default to none. One test decides whether a comment survives: delete
//! it — would a competent reader then write a wrong change? Only what
//! the code does not contain passes: an external fact (Win32/CCD
//! behaviour, units), a cross-file invariant, or the cost a bug had.
//! `// SAFETY:` is mandatory on every `unsafe` block.
//!
//! # Verification
//!
//! The gate is `scripts/smoke.ps1`. A green test run does not clear a UI
//! change: check the tray menu opens, the tooltip updates, and idle CPU
//! stays near zero. Minimum real-machine acceptance: mixed-DPI dual
//! screen (single/duplicate/extend, no flash on no-op clicks), reboot
//! with autostart on, unplug/replug coalescing to one refresh, and
//! sleep-resume recovery via Refresh.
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

//! Startup wiring that is not part of the `App` state: autostart entry
//! self-heal and hotkey registration. Both run once, from `run`.

use crate::platform::hotkey::{HotkeyGuard, register_all};
use crate::platform::{normalize_autostart_entry, show_error};

/// Rewrite a stale autostart entry to the canonical quoted-exe form;
/// failure only warns (the menu still shows the probed state).
pub(super) fn prepare_autostart() {
    if let Err(err) = normalize_autostart_entry() {
        tracing::warn!(error = %err, "autostart entry normalization failed");
    }
}

/// Register the fixed hotkey set. A conflict dialogs and registration is
/// skipped for the session; the tray itself still starts.
pub(super) fn register_hotkeys() -> Option<HotkeyGuard> {
    match register_all() {
        Ok(guard) => Some(guard),
        Err(err) => {
            show_error(&err.to_string());
            None
        }
    }
}

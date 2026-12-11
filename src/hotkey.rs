//! Global hotkeys for monitor switching, mapped into [`crate::app::Action`].
//!
//! Registration failures report every occupied combination together with the
//! Win32 error code; [`HotkeyGuard`] unregisters on drop.

use thiserror::Error;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_CONTROL, MOD_SHIFT, RegisterHotKey, UnregisterHotKey,
};

/// Hotkey id for the first monitor slot (Ctrl+Shift+Z).
pub const HOTKEY_ID_MONITOR_1: i32 = 1;
/// Hotkey id for the second monitor slot (Ctrl+Shift+X).
pub const HOTKEY_ID_MONITOR_2: i32 = 2;
/// Hotkey id for extend (Ctrl+Shift+C).
pub const HOTKEY_ID_EXTEND: i32 = 3;

const VK_Z: u32 = 0x5A;
const VK_X: u32 = 0x58;
const VK_C: u32 = 0x43;

/// Hotkey registration failure.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum HotkeyError {
    /// One or more combinations are already taken; each entry carries its own
    /// Win32 error, and `code` repeats the first for programmatic use
    /// (e.g. 1409 `ERROR_HOTKEY_ALREADY_REGISTERED`).
    #[error("global hotkey(s) {combinations} unavailable (Win32 error {code})")]
    AlreadyInUse {
        /// Human-readable entries, e.g. `"Ctrl+Shift+Z (Win32 error 1409), ..."`.
        combinations: String,
        /// First failure's raw Win32 error code for diagnostics.
        code: i32,
    },
}

/// Meaning of a hotkey id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum HotkeyAction {
    /// Switch to the monitor at this 0-based slot.
    MonitorIndex(usize),
    /// Extend across all monitors.
    Extend,
}

/// Map a hotkey id to its action; unknown ids yield `None`.
#[must_use]
pub fn action_for_hotkey(id: i32) -> Option<HotkeyAction> {
    match id {
        HOTKEY_ID_MONITOR_1 => Some(HotkeyAction::MonitorIndex(0)),
        HOTKEY_ID_MONITOR_2 => Some(HotkeyAction::MonitorIndex(1)),
        HOTKEY_ID_EXTEND => Some(HotkeyAction::Extend),
        _ => None,
    }
}

/// Human-readable form of a hotkey id, shown in menus and error dialogs.
#[must_use]
pub fn describe_hotkey(id: i32) -> &'static str {
    match id {
        HOTKEY_ID_MONITOR_1 => "Ctrl+Shift+Z",
        HOTKEY_ID_MONITOR_2 => "Ctrl+Shift+X",
        HOTKEY_ID_EXTEND => "Ctrl+Shift+C",
        _ => "unknown hotkey",
    }
}

fn modifiers() -> HOT_KEY_MODIFIERS {
    MOD_CONTROL | MOD_SHIFT
}

/// Win32 error code from a windows-core `Error` (an HRESULT wrapping it via
/// `HRESULT_FROM_WIN32`); the plain code is the low word.
fn win32_code(err: &windows::core::Error) -> i32 {
    (err.code().0 as u32 & 0xFFFF) as i32
}

/// RAII guard: unregisters every held hotkey id on drop.
#[derive(Debug)]
pub struct HotkeyGuard {
    ids: Vec<i32>,
}

impl Drop for HotkeyGuard {
    fn drop(&mut self) {
        for id in &self.ids {
            // SAFETY: unregisters ids this guard registered on the same
            // thread; a stray failure (already removed) is harmless.
            let _ = unsafe { UnregisterHotKey(None, *id) };
        }
    }
}

/// Register all three hotkeys, collecting every occupied combination.
///
/// # Errors
///
/// Returns [`HotkeyError::AlreadyInUse`] listing all taken combinations when
/// any registration fails; successfully registered ids are released first so
/// a retry starts clean.
pub fn register_all() -> Result<HotkeyGuard, HotkeyError> {
    let mut registered = Vec::new();
    let mut failed = Vec::new();
    let mut code = 0;
    for (id, vk) in [
        (HOTKEY_ID_MONITOR_1, VK_Z),
        (HOTKEY_ID_MONITOR_2, VK_X),
        (HOTKEY_ID_EXTEND, VK_C),
    ] {
        // SAFETY: `hwnd=None` binds the hotkey to this thread's message queue,
        // which `app::App::run` pumps; `id`/`vk` are module constants.
        match unsafe { RegisterHotKey(None, id, modifiers(), vk) } {
            Ok(()) => registered.push(id),
            Err(err) => {
                // Every combination keeps its own code (drivers can fail them
                // differently); `code` carries the first for programmatic use.
                if failed.is_empty() {
                    code = win32_code(&err);
                }
                failed.push(format!(
                    "{} (Win32 error {})",
                    describe_hotkey(id),
                    win32_code(&err)
                ));
            }
        }
    }
    if failed.is_empty() {
        Ok(HotkeyGuard { ids: registered })
    } else {
        for id in registered {
            // SAFETY: paired cleanup for this function's own registrations.
            let _ = unsafe { UnregisterHotKey(None, id) };
        }
        Err(HotkeyError::AlreadyInUse {
            combinations: failed.join(", "),
            code,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_id_maps_to_action() {
        assert_eq!(
            action_for_hotkey(HOTKEY_ID_MONITOR_1),
            Some(HotkeyAction::MonitorIndex(0))
        );
        assert_eq!(
            action_for_hotkey(HOTKEY_ID_MONITOR_2),
            Some(HotkeyAction::MonitorIndex(1))
        );
        assert_eq!(
            action_for_hotkey(HOTKEY_ID_EXTEND),
            Some(HotkeyAction::Extend)
        );
        assert_eq!(action_for_hotkey(9999), None);
    }

    #[test]
    fn hotkey_describes_its_combination() {
        assert_eq!(describe_hotkey(HOTKEY_ID_MONITOR_1), "Ctrl+Shift+Z");
        assert_eq!(describe_hotkey(HOTKEY_ID_MONITOR_2), "Ctrl+Shift+X");
        assert_eq!(describe_hotkey(HOTKEY_ID_EXTEND), "Ctrl+Shift+C");
        assert_eq!(describe_hotkey(9999), "unknown hotkey");
    }

    #[test]
    fn hotkey_error_keeps_win32_code() {
        let err = HotkeyError::AlreadyInUse {
            combinations: "Ctrl+Shift+Z".to_string(),
            code: 1409,
        };
        let text = err.to_string();
        assert!(text.contains("Ctrl+Shift+Z"), "{text}");
        assert!(text.contains("1409"), "{text}");
    }

    #[test]
    fn win32_code_extracts_low_word() {
        use windows::core::{Error, HRESULT};
        // HRESULT_FROM_WIN32(1409) must surface as plain 1409, not the
        // packed negative HRESULT.
        let wrapped = Error::from_hresult(HRESULT(0x8007_0581u32 as i32));
        assert_eq!(win32_code(&wrapped), 1409);
        let plain = Error::from_hresult(HRESULT(5));
        assert_eq!(win32_code(&plain), 5);
    }
}

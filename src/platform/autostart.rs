//! Run-at-login via `auto-launch`, plus pre-migration legacy key cleanup.
//!
//! Three typed functions form the whole contract: [`get_exe_path`],
//! [`set_autostart`], [`autostart_state`]. A read failure is
//! [`AutostartState::Unknown`] (UI grays the toggle); the app never writes in
//! that state. Legacy `Run` values left by the pre-`auto-launch` build are
//! removed by [`ensure_migrated`] when they point at a stale location.

use std::path::PathBuf;

use auto_launch::{AutoLaunch, WindowsEnableMode};
use thiserror::Error;

/// Registry subkey holding per-user Run entries.
pub const RUN_SUBKEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
/// Value name used by both the legacy build and `auto-launch` (locked by test).
pub const RUN_VALUE_NAME: &str = "DisplaySwitcher";
/// Scratch subkey for opt-in live registry tests (never production state).
pub const TEST_SUBKEY: &str = r"SOFTWARE\DisplaySwitcher\__tests__";

/// Autostart backend failure.
#[derive(Debug, Error)]
pub enum AutostartError {
    /// The current executable path cannot be determined.
    #[error("cannot determine executable path")]
    NoExePath,
    /// The `auto-launch` backend call failed.
    #[error("autostart backend failed")]
    Backend(#[source] auto_launch::Error),
    /// Raw registry access failed (migration path only).
    #[error("registry access failed")]
    Registry(#[from] std::io::Error),
}

/// Readable autostart state; `Unknown` carries the diagnostic detail.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub enum AutostartState {
    /// Run entry present.
    Enabled,
    /// Run entry absent.
    Disabled,
    /// State could not be read; UI must gray out, never assume off.
    Unknown(String),
}

/// Current executable path, if determinable.
#[must_use]
pub fn get_exe_path() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

fn autolaunch_for_current_exe() -> Result<AutoLaunch, AutostartError> {
    let exe = get_exe_path().ok_or(AutostartError::NoExePath)?;
    Ok(AutoLaunch::new(
        crate::TOOL_ID_PASCAL,
        &exe.to_string_lossy(),
        WindowsEnableMode::CurrentUser,
        &[] as &[&str],
    ))
}

/// Enable or disable run-at-login.
///
/// # Errors
///
/// Returns [`AutostartError`] when the exe path is unknown or the backend
/// registry write fails.
pub fn set_autostart(enabled: bool) -> Result<(), AutostartError> {
    let auto = autolaunch_for_current_exe()?;
    if enabled {
        auto.enable().map_err(AutostartError::Backend)
    } else {
        auto.disable().map_err(AutostartError::Backend)
    }
}

fn state_for_result(result: Result<bool, auto_launch::Error>) -> AutostartState {
    match result {
        Ok(true) => AutostartState::Enabled,
        Ok(false) => AutostartState::Disabled,
        Err(err) => AutostartState::Unknown(err.to_string()),
    }
}

/// Readable autostart state; never writes.
#[must_use]
pub fn autostart_state() -> AutostartState {
    match autolaunch_for_current_exe() {
        Err(err) => AutostartState::Unknown(err.to_string()),
        Ok(auto) => state_for_result(auto.is_enabled()),
    }
}

/// Raw `Run`-key access, abstracted so migration logic is unit-testable.
pub trait RunKeyStore {
    /// Read a string value; `None` covers missing values and read failures
    /// (failures surface as `Unknown`, never as writes).
    fn read_value(&self, subkey: &str, name: &str) -> Option<String>;
    /// Delete a value; missing values are success.
    ///
    /// # Errors
    ///
    /// Returns [`AutostartError::Registry`] on real access failures.
    fn delete_value(&self, subkey: &str, name: &str) -> Result<(), AutostartError>;
}

/// Live `HKEY_CURRENT_USER` implementation over the Win32 Registry API.
pub struct WindowsRunKey;

impl RunKeyStore for WindowsRunKey {
    fn read_value(&self, subkey: &str, name: &str) -> Option<String> {
        read_reg_string(subkey, name)
    }

    fn delete_value(&self, subkey: &str, name: &str) -> Result<(), AutostartError> {
        delete_reg_value(subkey, name)
    }
}

/// Remove the legacy `Run` value when it points at a stale location.
///
/// Returns `true` when a value was removed. Values naming the current exe
/// (legacy quoted form or `auto-launch` form) and unreadable keys are left
/// alone: this function never writes on `Unknown`.
///
/// # Errors
///
/// Returns [`AutostartError`] when the exe path is unknown or deletion fails.
pub fn ensure_migrated<S: RunKeyStore>(store: &S) -> Result<bool, AutostartError> {
    let Some(current) = store.read_value(RUN_SUBKEY, RUN_VALUE_NAME) else {
        return Ok(false);
    };
    let exe = get_exe_path().ok_or(AutostartError::NoExePath)?;
    let exe_str = exe.to_string_lossy();
    let normalized = current.trim().trim_matches('"').trim();
    if normalized == exe_str {
        return Ok(false);
    }
    store.delete_value(RUN_SUBKEY, RUN_VALUE_NAME)?;
    tracing::info!(
        value = RUN_VALUE_NAME,
        "removed stale legacy autostart entry"
    );
    Ok(true)
}

#[cfg(windows)]
fn wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn read_reg_string(subkey: &str, name: &str) -> Option<String> {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    struct Close(HKEY);
    impl Drop for Close {
        fn drop(&mut self) {
            // SAFETY: handle came from a successful `RegOpenKeyExW`.
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }

    let subkey_w = wide_nul(subkey);
    let name_w = wide_nul(name);
    let mut key = HKEY::default();
    // SAFETY: buffers are NUL-terminated and outlive the call; `key` is a
    // stack out-param checked against `ERROR_SUCCESS` before use.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            None,
            KEY_READ,
            &mut key,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let _guard = Close(key);

    let mut len: u32 = 0;
    let mut value_type = REG_SZ;
    // SAFETY: size probe with no data buffer; lengths come back in `len`.
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut len),
        )
    };
    if status != ERROR_SUCCESS || len == 0 || len % 2 != 0 {
        return None;
    }
    let count = (len / 2) as usize;
    let mut buf = vec![0u16; count];
    // SAFETY: `buf` is sized from the probe above; `len` is refreshed by the API.
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&mut value_type),
            Some(buf.as_mut_ptr().cast::<u8>()),
            Some(&mut len),
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let used = (len as usize / 2).min(count);
    let end = buf[..used].iter().position(|&c| c == 0).unwrap_or(used);
    String::from_utf16(&buf[..end]).ok()
}

#[cfg(windows)]
fn delete_reg_value(subkey: &str, name: &str) -> Result<(), AutostartError> {
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
    };
    use windows::core::PCWSTR;

    let subkey_w = wide_nul(subkey);
    let name_w = wide_nul(name);
    let mut key = HKEY::default();
    // SAFETY: same open contract as `read_reg_string`.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            None,
            KEY_SET_VALUE,
            &mut key,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    if status != ERROR_SUCCESS {
        return Err(AutostartError::Registry(std::io::Error::from_raw_os_error(
            status.0 as i32,
        )));
    }
    // SAFETY: `key` is open; deleting a missing value is success.
    let status = unsafe { RegDeleteValueW(key, PCWSTR(name_w.as_ptr())) };
    // SAFETY: handle came from a successful open.
    let _ = unsafe { RegCloseKey(key) };
    if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(AutostartError::Registry(std::io::Error::from_raw_os_error(
            status.0 as i32,
        )))
    }
}

#[cfg(not(windows))]
fn read_reg_string(_subkey: &str, _name: &str) -> Option<String> {
    // Non-Windows stub: real-machine acceptance happens on Windows (see SPEC).
    None
}

#[cfg(not(windows))]
fn delete_reg_value(_subkey: &str, _name: &str) -> Result<(), AutostartError> {
    // Non-Windows stub: real-machine acceptance happens on Windows (see SPEC).
    Ok(())
}

/// In-memory [`RunKeyStore`] for unit tests.
#[cfg(test)]
pub(crate) struct MockStore {
    values: std::collections::HashMap<(String, String), String>,
    pub(crate) deletes: std::cell::RefCell<Vec<(String, String)>>,
    pub(crate) fail_read: bool,
}

#[cfg(test)]
impl MockStore {
    pub(crate) fn with_value(subkey: &str, name: &str, data: &str) -> Self {
        let mut values = std::collections::HashMap::new();
        values.insert((subkey.to_string(), name.to_string()), data.to_string());
        Self {
            values,
            deletes: std::cell::RefCell::new(Vec::new()),
            fail_read: false,
        }
    }

    pub(crate) fn empty() -> Self {
        Self {
            values: std::collections::HashMap::new(),
            deletes: std::cell::RefCell::new(Vec::new()),
            fail_read: false,
        }
    }
}

#[cfg(test)]
impl RunKeyStore for MockStore {
    fn read_value(&self, subkey: &str, name: &str) -> Option<String> {
        if self.fail_read {
            return None;
        }
        self.values
            .get(&(subkey.to_string(), name.to_string()))
            .cloned()
    }

    fn delete_value(&self, subkey: &str, name: &str) -> Result<(), AutostartError> {
        self.deletes
            .borrow_mut()
            .push((subkey.to_string(), name.to_string()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_key_constants_are_stable() {
        assert!(RUN_SUBKEY.contains(r"CurrentVersion\Run"));
        // Pre-auto-launch value name; migration and backend must agree on it.
        assert_eq!(RUN_VALUE_NAME, "DisplaySwitcher");
        assert_eq!(RUN_VALUE_NAME, crate::TOOL_ID_PASCAL);
    }

    #[test]
    fn state_mapping_covers_enabled_disabled_unknown() {
        assert_eq!(state_for_result(Ok(true)), AutostartState::Enabled);
        assert_eq!(state_for_result(Ok(false)), AutostartState::Disabled);
        match state_for_result(Err(auto_launch::Error::UnsupportedOS)) {
            AutostartState::Unknown(detail) => assert!(!detail.is_empty()),
            other => panic!("expected Unknown, got {other:?}"),
        }
    }

    #[test]
    fn migration_ignores_missing_values() {
        let store = MockStore::empty();
        assert!(!ensure_migrated(&store).expect("migration must succeed"));
        assert!(store.deletes.borrow().is_empty());
    }

    #[test]
    fn migration_keeps_current_exe_entries() {
        let exe = get_exe_path().expect("test runner has an exe path");
        let exe_str = exe.to_string_lossy();
        for data in [format!("\"{exe_str}\""), format!("{exe_str} ")] {
            let store = MockStore::with_value(RUN_SUBKEY, RUN_VALUE_NAME, &data);
            assert!(
                !ensure_migrated(&store).expect("migration must succeed"),
                "data: {data}"
            );
            assert!(store.deletes.borrow().is_empty(), "data: {data}");
        }
    }

    #[test]
    fn migration_removes_stale_entries() {
        let store = MockStore::with_value(
            RUN_SUBKEY,
            RUN_VALUE_NAME,
            r"C:\old\location\display-switcher.exe",
        );
        assert!(ensure_migrated(&store).expect("migration must succeed"));
        assert_eq!(
            store.deletes.borrow().as_slice(),
            &[(RUN_SUBKEY.to_string(), RUN_VALUE_NAME.to_string())]
        );
    }

    #[test]
    fn migration_never_writes_on_unknown() {
        let mut store = MockStore::empty();
        store.fail_read = true;
        assert!(!ensure_migrated(&store).expect("migration must succeed"));
        assert!(store.deletes.borrow().is_empty());
    }

    #[test]
    fn exe_path_is_absolute() {
        let exe = get_exe_path().expect("test runner has an exe path");
        assert!(exe.is_absolute());
    }
}

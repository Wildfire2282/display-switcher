//! Run-at-login via the per-user `Run` key (`HKCU\...\Run\DisplaySwitcher`).
//!
//! Direct Win32 registry calls; no backend crate. The stored value is the
//! quoted current-exe path (`"C:\path with spaces\display-switcher.exe"`).
//! [`normalize_autostart_entry`] rewrites a stale or unquoted entry to that
//! form at startup (preserving a Task Manager disable), so enabling survives
//! an exe move instead of pointing at a dead path.
//!
//! A read failure is [`AutostartState::Unknown`] (UI grays the toggle); the
//! app never writes in that state.

use std::path::{Path, PathBuf};

use thiserror::Error;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_EXPAND_SZ, REG_SAM_FLAGS, REG_SZ,
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::PCWSTR;

/// Registry subkey holding per-user Run entries.
pub const RUN_SUBKEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
/// Task Manager StartupApproved subkey: presence of a value whose first byte
/// is `3` means the user disabled the entry in Task Manager.
const APPROVED_SUBKEY: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
/// Value name for this tool.
pub const RUN_VALUE_NAME: &str = "DisplaySwitcher";

/// Autostart backend failure.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum AutostartError {
    /// The current executable path cannot be determined.
    #[error("cannot determine executable path")]
    NoExePath,
    /// Raw registry access failed.
    #[error("registry access failed: {0}")]
    Registry(#[from] std::io::Error),
}

/// Readable autostart state; `Unknown` carries the diagnostic detail.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AutostartState {
    /// Run entry present and not disabled in Task Manager.
    Enabled,
    /// Run entry absent, or disabled in Task Manager.
    Disabled,
    /// State could not be read; UI must gray out, never assume off.
    Unknown(String),
}

/// Current executable path, if determinable.
#[must_use]
pub fn get_exe_path() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

/// Stored `Run` value for `exe`: quoted so paths with spaces survive.
fn run_value_for(exe: &Path) -> String {
    format!("\"{}\"", exe.to_string_lossy())
}

/// Whether a stored value already names `exe` in canonical quoted form
/// (case-insensitive, surrounding whitespace ignored).
fn entry_matches(current: &str, exe: &Path) -> bool {
    current.trim().eq_ignore_ascii_case(&run_value_for(exe))
}

/// Combine Run-key presence with the StartupApproved marker into a state.
/// Pure so every Task Manager interaction branch is unit-tested.
fn classify(registered: bool, approved_first_byte: Option<u8>) -> AutostartState {
    if registered && approved_first_byte != Some(3) {
        AutostartState::Enabled
    } else {
        AutostartState::Disabled
    }
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: handle came from a successful `RegOpenKeyExW`.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

fn wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn registry_err(status: WIN32_ERROR) -> AutostartError {
    AutostartError::Registry(std::io::Error::from_raw_os_error(status.0 as i32))
}

/// Open `subkey`; `Ok(None)` when the key does not exist.
fn open_key(subkey: &str, access: REG_SAM_FLAGS) -> Result<Option<Key>, AutostartError> {
    let subkey_w = wide_nul(subkey);
    let mut handle = HKEY::default();
    // SAFETY: `subkey_w` is NUL-terminated and outlives the call; `handle` is
    // a stack out-param checked against `ERROR_SUCCESS` before use.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            None,
            access,
            &mut handle,
        )
    };
    match status {
        ERROR_SUCCESS => Ok(Some(Key(handle))),
        ERROR_FILE_NOT_FOUND => Ok(None),
        _ => Err(registry_err(status)),
    }
}

/// Read a string value from an open key. `Ok(None)` covers a missing value
/// and `ERROR_FILE_NOT_FOUND` from either read.
fn read_string_value(key: &Key, name: &str) -> Result<Option<String>, AutostartError> {
    let name_w = wide_nul(name);
    // SAFETY: `name_w` is NUL-terminated and outlives the call; no data
    // buffer on the probe, so only the length out-param is written.
    let (status, mut len, mut value_type) = unsafe {
        let mut len: u32 = 0;
        let mut value_type = REG_SZ;
        let status = RegQueryValueExW(
            key.0,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut len),
        );
        (status, len, value_type)
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(registry_err(status));
    }
    if value_type != REG_SZ && value_type != REG_EXPAND_SZ {
        return Err(AutostartError::Registry(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Run value is not a string",
        )));
    }
    if len == 0 || len % 2 != 0 {
        return Err(AutostartError::Registry(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Run value has invalid length",
        )));
    }
    let count = (len / 2) as usize;
    let mut buf = vec![0u16; count];
    // SAFETY: `buf` covers `len` bytes as `u16`s; `len` is refreshed by the API.
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&mut value_type),
            Some(buf.as_mut_ptr().cast::<u8>()),
            Some(&mut len),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(registry_err(status));
    }
    let used = (len as usize / 2).min(count);
    let end = buf[..used].iter().position(|&c| c == 0).unwrap_or(used);
    String::from_utf16(&buf[..end]).map(Some).map_err(|err| {
        AutostartError::Registry(std::io::Error::new(std::io::ErrorKind::InvalidData, err))
    })
}

fn read_run_value() -> Result<Option<String>, AutostartError> {
    match open_key(RUN_SUBKEY, KEY_READ)? {
        Some(key) => read_string_value(&key, RUN_VALUE_NAME),
        None => Ok(None),
    }
}

/// First byte of the StartupApproved value (3 = disabled in Task Manager).
fn approved_first_byte() -> Result<Option<u8>, AutostartError> {
    let Some(key) = open_key(APPROVED_SUBKEY, KEY_READ)? else {
        return Ok(None);
    };
    let name_w = wide_nul(RUN_VALUE_NAME);
    let mut len: u32 = 0;
    // SAFETY: probe with no data buffer; `key`/`name_w` outlive the call.
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(name_w.as_ptr()),
            None,
            None,
            None,
            Some(&mut len),
        )
    };
    if status == ERROR_FILE_NOT_FOUND || len == 0 {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(registry_err(status));
    }
    let mut buf = vec![0u8; len as usize];
    // SAFETY: buffer sized from the probe and outlives the call.
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(name_w.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr()),
            Some(&mut len),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(registry_err(status));
    }
    Ok(buf.first().copied())
}

fn delete_value(key: &Key, name: &str) -> Result<(), AutostartError> {
    let name_w = wide_nul(name);
    // SAFETY: `key` is open and `name_w` is NUL-terminated for the call.
    let status = unsafe { RegDeleteValueW(key.0, PCWSTR(name_w.as_ptr())) };
    if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(registry_err(status))
    }
}

/// Write the canonical quoted-exe `Run` value. Does not touch
/// StartupApproved; enabling clears that separately.
fn write_run_value(exe: &Path) -> Result<(), AutostartError> {
    let Some(key) = open_key(RUN_SUBKEY, KEY_SET_VALUE)? else {
        return Err(registry_err(ERROR_FILE_NOT_FOUND));
    };
    let name_w = wide_nul(RUN_VALUE_NAME);
    let value_w = wide_nul(&run_value_for(exe));
    let bytes: Vec<u8> = value_w.iter().flat_map(|c| c.to_le_bytes()).collect();
    // SAFETY: `key` is open; both buffers are NUL-terminated for the call and
    // the byte slice mirrors `value_w` exactly.
    let status =
        unsafe { RegSetValueExW(key.0, PCWSTR(name_w.as_ptr()), None, REG_SZ, Some(&bytes)) };
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(registry_err(status))
    }
}

/// Readable autostart state; never writes.
#[must_use]
pub fn autostart_state() -> AutostartState {
    match read_run_value() {
        Err(err) => AutostartState::Unknown(err.to_string()),
        Ok(None) => AutostartState::Disabled,
        Ok(Some(_)) => match approved_first_byte() {
            Ok(byte) => classify(true, byte),
            Err(err) => AutostartState::Unknown(err.to_string()),
        },
    }
}

/// Enable or disable run-at-login.
///
/// # Errors
///
/// Returns [`AutostartError`] when the exe path is unknown or a registry
/// call fails.
pub fn set_autostart(enabled: bool) -> Result<(), AutostartError> {
    if enabled {
        let exe = get_exe_path().ok_or(AutostartError::NoExePath)?;
        write_run_value(&exe)?;
        // Clear any Task Manager disable so the fresh entry takes effect.
        if let Some(key) = open_key(APPROVED_SUBKEY, KEY_SET_VALUE)? {
            delete_value(&key, RUN_VALUE_NAME)?;
        }
        Ok(())
    } else {
        match open_key(RUN_SUBKEY, KEY_SET_VALUE)? {
            Some(key) => delete_value(&key, RUN_VALUE_NAME),
            None => Ok(()),
        }
    }
}

/// Rewrite an existing `Run` entry to the canonical quoted current-exe form
/// when it is stale, unquoted, or carries arguments. Returns `true` when a
/// value was rewritten. A Task Manager disable is preserved (StartupApproved
/// is never written here), and unreadable entries are left alone.
///
/// # Errors
///
/// Returns [`AutostartError`] when the exe path is unknown, the entry cannot
/// be read, or the rewrite fails.
pub fn normalize_autostart_entry() -> Result<bool, AutostartError> {
    let Some(current) = read_run_value()? else {
        return Ok(false);
    };
    let exe = get_exe_path().ok_or(AutostartError::NoExePath)?;
    if entry_matches(&current, &exe) {
        return Ok(false);
    }
    write_run_value(&exe)?;
    tracing::info!(
        value = RUN_VALUE_NAME,
        "normalized autostart entry to current exe"
    );
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_key_constants_are_stable() {
        assert!(RUN_SUBKEY.contains(r"CurrentVersion\Run"));
        assert_eq!(RUN_VALUE_NAME, "DisplaySwitcher");
        assert_eq!(RUN_VALUE_NAME, crate::TOOL_ID_PASCAL);
    }

    #[test]
    fn classify_covers_task_manager_states() {
        assert_eq!(classify(true, None), AutostartState::Enabled);
        assert_eq!(classify(true, Some(2)), AutostartState::Enabled);
        assert_eq!(classify(true, Some(3)), AutostartState::Disabled);
        assert_eq!(classify(false, None), AutostartState::Disabled);
        assert_eq!(classify(false, Some(2)), AutostartState::Disabled);
    }

    #[test]
    fn run_value_is_quoted_for_paths_with_spaces() {
        let exe = Path::new(r"C:\Users\John Smith\display-switcher.exe");
        assert_eq!(
            run_value_for(exe),
            "\"C:\\Users\\John Smith\\display-switcher.exe\""
        );
    }

    #[test]
    fn entry_matches_only_canonical_form() {
        let exe = Path::new(r"C:\Users\John Smith\display-switcher.exe");
        // Canonical quoted form, case and surrounding space aside.
        assert!(entry_matches(
            "\"C:\\Users\\John Smith\\display-switcher.exe\"",
            exe
        ));
        assert!(entry_matches(
            " \"c:\\users\\john smith\\DISPLAY-SWITCHER.EXE\" ",
            exe
        ));
        // Unquoted (spaces break parsing), stale location, or stray args.
        assert!(!entry_matches(
            "C:\\Users\\John Smith\\display-switcher.exe",
            exe
        ));
        assert!(!entry_matches("\"C:\\old\\display-switcher.exe\"", exe));
        assert!(!entry_matches(
            "\"C:\\Users\\John Smith\\display-switcher.exe\" --minimized",
            exe
        ));
    }

    #[test]
    fn exe_path_is_absolute() {
        let exe = get_exe_path().expect("test runner has an exe path");
        assert!(exe.is_absolute());
    }
}

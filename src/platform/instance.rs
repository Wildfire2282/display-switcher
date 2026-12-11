//! Single-instance guard: at most one resident tray process.
//!
//! [`SingleInstanceGuard::acquire`] separates "already running" (`Ok(None)`,
//! the caller exits silently with 0) from OS primitive failures (`Err`, the
//! caller dialogs and exits with 1). Implemented directly on the Win32
//! named mutex — the only OS primitive needed.

use thiserror::Error;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::PCWSTR;

/// Single-instance acquisition failure (ACL/namespace creation errors).
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum InstanceError {
    /// The OS mutex primitive could not be created.
    #[error("failed to create single-instance mutex: {0}")]
    CreationFailed(#[source] std::io::Error),
}

/// RAII guard holding the single-instance mutex; released on drop.
pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl std::fmt::Debug for SingleInstanceGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SingleInstanceGuard")
            .field("handle", &self.handle.0)
            .finish_non_exhaustive()
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        // SAFETY: handle came from a successful `CreateMutexW` in `acquire`.
        let _ = unsafe { CloseHandle(self.handle) };
    }
}

impl SingleInstanceGuard {
    /// Acquire the canonical instance lock for this tool.
    ///
    /// # Errors
    ///
    /// Returns [`InstanceError::CreationFailed`] when the OS primitive cannot
    /// be created. `Ok(None)` means another instance already runs.
    pub fn acquire() -> Result<Option<Self>, InstanceError> {
        let name: Vec<u16> = crate::SINGLE_INSTANCE_ID
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: `name` is NUL-terminated and outlives the call. No Win32
        // call intervenes before `GetLastError`, which must still report the
        // create call's result.
        let handle =
            unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }.map_err(|err| {
                // `err.code()` is an HRESULT; the Win32 code is its low word.
                let win32 = (err.code().0 as u32 & 0xFFFF) as i32;
                InstanceError::CreationFailed(std::io::Error::from_raw_os_error(win32))
            })?;
        // SAFETY: `GetLastError` reads the calling thread's last-error code
        // set by the `CreateMutexW` call above; it takes no arguments.
        let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if already_exists {
            // SAFETY: `handle` is a valid mutex handle owned by this call.
            let _ = unsafe { CloseHandle(handle) };
            return Ok(None);
        }
        Ok(Some(Self { handle }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_acquire_reports_already_running() {
        // `first` may be `None` when a real tray process already holds the
        // lock on this machine; either way the second attempt in this
        // process must report already running, never a second holder.
        let _first = SingleInstanceGuard::acquire().expect("acquire must not fail");
        let second = SingleInstanceGuard::acquire().expect("acquire must not fail");
        assert!(second.is_none(), "second holder must see already running");
    }
}

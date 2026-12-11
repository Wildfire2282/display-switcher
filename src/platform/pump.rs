//! Thread message-pump primitives behind a typed surface.
//!
//! [`wait`] blocks for input or a timeout; [`drain`] empties the queue,
//! classifying the messages this application inscribes meaning to into
//! [`PumpEvent`]s and translate/dispatching everything else. All raw
//! Win32 message handling lives here; callers see only safe events.

use thiserror::Error;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
    PeekMessageW, QS_ALLINPUT, TranslateMessage, WM_DEVICECHANGE, WM_DISPLAYCHANGE, WM_HOTKEY,
    WM_QUIT, WM_SETTINGCHANGE,
};

use crate::platform::locale::is_intl_change;

/// A classified thread-queue message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub(crate) enum PumpEvent {
    /// `WM_HOTKEY` with its registration id.
    Hotkey(i32),
    /// `WM_DISPLAYCHANGE` or `WM_DEVICECHANGE`: re-read the topology.
    DisplayChanged,
    /// `WM_SETTINGCHANGE` for the `intl` section: locale may have changed.
    LocaleChanged,
    /// `WM_QUIT`: stop draining and exit the pump.
    Quit,
}

/// `MsgWaitForMultipleObjectsEx` timeout that blocks until input arrives.
pub(crate) const WAIT_INFINITE_MS: u32 = u32::MAX;

/// [`wait`] failure (`WAIT_FAILED`); callers must not spin-retry on it.
#[derive(Debug, Error)]
#[error("message pump wait failed")]
pub struct PumpError;

/// Block until thread-queue input arrives or `timeout_ms` elapses.
///
/// # Errors
///
/// Returns [`PumpError`] when `MsgWaitForMultipleObjectsEx` fails.
pub(crate) fn wait(timeout_ms: u32) -> Result<(), PumpError> {
    // SAFETY: no handles + QS_ALLINPUT waits only for thread-queue input
    // or the timeout.
    let waited =
        unsafe { MsgWaitForMultipleObjectsEx(None, timeout_ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
    if waited.0 == u32::MAX {
        Err(PumpError)
    } else {
        Ok(())
    }
}

/// Drain every queued message, reporting classified events to `on_event`
/// in queue order. Unclassified messages get the standard
/// translate/dispatch pair here. Returns after `WM_QUIT` (reported once)
/// or when the queue is empty.
pub(crate) fn drain(mut on_event: impl FnMut(PumpEvent)) {
    loop {
        let mut msg = MSG::default();
        // SAFETY: `PeekMessageW` drains with `PM_REMOVE` into a stack-owned
        // `MSG`; no pointers escape.
        if !unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            return;
        }
        match msg.message {
            WM_QUIT => {
                on_event(PumpEvent::Quit);
                return;
            }
            // Hotkey ids are small module constants; truncation cannot
            // occur in practice (`as` is exact here).
            WM_HOTKEY => on_event(PumpEvent::Hotkey(msg.wParam.0 as i32)),
            WM_DISPLAYCHANGE | WM_DEVICECHANGE => on_event(PumpEvent::DisplayChanged),
            WM_SETTINGCHANGE if is_intl_change(msg.lParam) => on_event(PumpEvent::LocaleChanged),
            _ => {
                // SAFETY: `msg` was just drained above; standard pair.
                let _ = unsafe { TranslateMessage(&msg) };
                // SAFETY: same freshly-drained `msg`.
                let _ = unsafe { DispatchMessageW(&msg) };
            }
        }
    }
}

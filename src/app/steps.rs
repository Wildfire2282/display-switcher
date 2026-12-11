//! Step math for the pump and tray click: pure, `#[must_use]`, and
//! unit-tested from the sibling `tests.rs`.

use std::time::{Duration, Instant};

use crate::platform::pump;

/// Display-change bursts coalesce into one update per quiet window.
const DEBOUNCE: Duration = Duration::from_millis(100);

/// Whether a tray `Click` should refresh the status view: left-button release
/// only. Presses, other buttons, and hovers never refresh (left never changes
/// system state — it only re-reads it).
pub(super) fn is_left_click_refresh(
    button: &tray_icon::MouseButton,
    state: &tray_icon::MouseButtonState,
) -> bool {
    matches!(button, tray_icon::MouseButton::Left)
        && matches!(state, tray_icon::MouseButtonState::Up)
}
/// Whether a display-change burst is due for its single debounced update.
pub(super) fn burst_is_due(burst_at: Option<Instant>, now: Instant) -> bool {
    burst_at.is_some_and(|at| now.duration_since(at) >= DEBOUNCE)
}

/// How long the pump may block: indefinitely when no burst is pending
/// (input messages wake `QS_ALLINPUT` promptly), else the time left in
/// the debounce quiet window; zero once the burst is due.
pub(super) fn pump_timeout_ms(burst_at: Option<Instant>, now: Instant) -> u32 {
    let Some(at) = burst_at else {
        return pump::WAIT_INFINITE_MS;
    };
    let remaining = DEBOUNCE
        .checked_sub(now.duration_since(at))
        .unwrap_or(Duration::ZERO);
    if remaining.is_zero() {
        0
    } else {
        // `remaining <= DEBOUNCE` (100ms), so the cast cannot truncate;
        // `max(1)` keeps a sub-millisecond remainder from busy-spinning.
        u32::try_from(remaining.as_millis())
            .unwrap_or(u32::MAX)
            .max(1)
    }
}

#[cfg(test)]
mod tests;

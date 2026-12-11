use super::*;
use crate::platform::pump;

#[test]
fn only_left_release_refreshes() {
    use tray_icon::{MouseButton, MouseButtonState};
    // Left release refreshes the status view without touching state.
    assert!(is_left_click_refresh(
        &MouseButton::Left,
        &MouseButtonState::Up
    ));
    // Presses, other buttons, and hovers never refresh.
    assert!(!is_left_click_refresh(
        &MouseButton::Left,
        &MouseButtonState::Down
    ));
    assert!(!is_left_click_refresh(
        &MouseButton::Right,
        &MouseButtonState::Up
    ));
    assert!(!is_left_click_refresh(
        &MouseButton::Middle,
        &MouseButtonState::Up
    ));
}

#[test]
fn burst_debounce_coalesces() {
    let now = Instant::now();
    assert!(!burst_is_due(None, now));
    assert!(!burst_is_due(Some(now), now));
    let old = now
        .checked_sub(DEBOUNCE + Duration::from_millis(1))
        .unwrap_or(now);
    assert!(burst_is_due(Some(old), now));
}

#[test]
fn pump_blocks_indefinitely_without_burst() {
    let now = Instant::now();
    assert_eq!(pump_timeout_ms(None, now), pump::WAIT_INFINITE_MS);
    // Fresh burst: within the debounce window, never zero (no spin).
    let fresh = pump_timeout_ms(Some(now), now);
    assert!((1..=100).contains(&fresh), "{fresh}");
    // Due burst: poll once, then refresh below.
    let old = now
        .checked_sub(DEBOUNCE + Duration::from_millis(1))
        .unwrap_or(now);
    assert_eq!(pump_timeout_ms(Some(old), now), 0);
}

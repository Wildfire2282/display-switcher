//! Opt-in live registry test: `RUN_REAL_REGISTRY_TESTS=1 cargo test -- --ignored`.
//!
//! Default `cargo test` never touches the registry. The round-trip writes
//! the `DisplaySwitcher` Run value for the *test* exe, so it only runs when
//! autostart is currently disabled (the end state equals the start state);
//! with an entry enabled it returns immediately rather than overwriting
//! the real entry's path.

use display_switcher::platform::{AutostartState, autostart_state, set_autostart};

fn enabled() -> bool {
    std::env::var("RUN_REAL_REGISTRY_TESTS").as_deref() == Ok("1")
}

#[test]
#[ignore = "writes the real Run key; run with RUN_REAL_REGISTRY_TESTS=1"]
fn live_autostart_roundtrip_restores_state() {
    if !enabled() {
        return;
    }
    if autostart_state() != AutostartState::Disabled {
        return;
    }

    set_autostart(true).expect("enabling autostart must succeed");
    assert_eq!(
        autostart_state(),
        AutostartState::Enabled,
        "must read back enabled"
    );
    set_autostart(false).expect("disabling autostart must succeed");
    assert_eq!(
        autostart_state(),
        AutostartState::Disabled,
        "must read back disabled (Unknown would fail this)"
    );
}

//! Opt-in live registry tests: `RUN_REAL_REGISTRY_TESTS=1 cargo test -- --ignored`.
//!
//! Default `cargo test` never touches the registry. These tests round-trip
//! the real Run entry with RAII state restore, and probe the raw
//! `WindowsRunKey` paths inside the `__tests__` scratch scope.

use display_switcher::platform::{
    AutostartState, RUN_SUBKEY, RUN_VALUE_NAME, TEST_SUBKEY, WindowsRunKey, autostart_state,
    ensure_migrated, set_autostart,
};

fn enabled() -> bool {
    std::env::var("RUN_REAL_REGISTRY_TESTS").as_deref() == Ok("1")
}

/// Restores the original autostart state on drop (even on panic).
struct RestoreAutostart(bool);

impl Drop for RestoreAutostart {
    fn drop(&mut self) {
        let _ = set_autostart(self.0);
    }
}

fn is_enabled(state: &AutostartState) -> bool {
    matches!(state, AutostartState::Enabled)
}

#[test]
#[ignore = "writes the real Run key; run with RUN_REAL_REGISTRY_TESTS=1"]
fn live_autostart_roundtrip_restores_state() {
    if !enabled() {
        return;
    }
    let original = is_enabled(&autostart_state());
    let _restore = RestoreAutostart(original);

    set_autostart(true).expect("enabling autostart must succeed");
    assert!(is_enabled(&autostart_state()), "must read back enabled");
    set_autostart(false).expect("disabling autostart must succeed");
    assert!(
        !is_enabled(&autostart_state()),
        "must read back disabled (Unknown would fail this)"
    );
}

#[test]
#[ignore = "reads the live registry; run with RUN_REAL_REGISTRY_TESTS=1"]
fn live_scratch_scope_and_migration_paths() {
    if !enabled() {
        return;
    }
    // Scratch scope never collides with production state.
    assert_ne!(TEST_SUBKEY, RUN_SUBKEY);
    assert!(TEST_SUBKEY.contains("__tests__"));
    assert_eq!(RUN_VALUE_NAME, "DisplaySwitcher");

    // Raw paths against the live hive: missing scratch reads as None and
    // missing deletes succeed, without touching the production Run key.
    use display_switcher::platform::RunKeyStore as _;
    let store = WindowsRunKey;
    assert_eq!(store.read_value(TEST_SUBKEY, "no-such-value"), None);
    store
        .delete_value(TEST_SUBKEY, "no-such-value")
        .expect("deleting a missing scratch value must succeed");

    // Live migration probe: returns a bool, deletes only stale entries.
    let _ = ensure_migrated(&store).expect("live migration probe must not fail");
}

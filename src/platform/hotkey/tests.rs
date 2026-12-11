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

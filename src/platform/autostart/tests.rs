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

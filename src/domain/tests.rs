use super::*;

fn path(
    adapter_low: u32,
    target_id: u32,
    available: bool,
    active: bool,
    source_low: u32,
    source_id: u32,
) -> PathRecord {
    PathRecord {
        key: MonitorKey::new(adapter_low, target_id),
        source: (source_low, 0, source_id),
        target_available: available,
        active,
        friendly_name: None,
    }
}

#[test]
fn display_error_carries_id_and_code() {
    let err = DisplayError::TargetNotFound {
        adapter_low: 1,
        target_id: 1001,
    };
    assert!(err.to_string().contains("1001"), "{err}");
    assert!(err.to_string().contains("adapter=1"), "{err}");
    let err = DisplayError::ApplyFailed { code: 87 };
    assert!(err.to_string().contains("87"), "{err}");
    assert!(err.to_string().contains("invalid parameter"), "{err}");
    let err = DisplayError::QueryFailed { code: 122 };
    assert!(err.to_string().contains("buffer too small"), "{err}");
    assert_eq!(describe_code(0), "success");
}

#[test]
fn derive_dedups_sorts_and_marks_active() {
    let paths = [
        path(2, 5, true, false, 2, 1),
        path(1, 9, true, true, 1, 1),
        // Same key again, also active: a duplicate path, not a monitor.
        path(1, 9, true, true, 1, 1),
    ];
    let (monitors, _) = derive(&paths);
    let keys: Vec<MonitorKey> = monitors.iter().map(|m| m.key).collect();
    assert_eq!(keys, [MonitorKey::new(1, 9), MonitorKey::new(2, 5)]);
    assert!(monitors[0].is_active, "{monitors:?}");
    assert!(!monitors[1].is_active, "{monitors:?}");
    assert!(monitors.iter().all(|m| !m.name.is_empty()), "{monitors:?}");
}

#[test]
fn derive_prefers_friendly_name_and_falls_back_positionally() {
    let mut named = path(1, 9, true, true, 1, 1);
    named.friendly_name = Some("Dell U2720".to_string());
    let blank = PathRecord {
        friendly_name: Some(String::new()),
        ..path(1, 10, true, false, 1, 1)
    };
    let (monitors, _) = derive(&[named, blank, path(1, 11, true, false, 1, 1)]);
    assert_eq!(monitors[0].name, "Dell U2720");
    assert_eq!(monitors[1].name, "Monitor 2");
    assert_eq!(monitors[2].name, "Monitor 3");
}

#[test]
fn derive_skips_unavailable_targets() {
    let paths = [
        path(1, 9, false, false, 1, 1),
        path(1, 10, true, false, 1, 1),
    ];
    let (monitors, _) = derive(&paths);
    assert_eq!(monitors.len(), 1);
    assert_eq!(monitors[0].key, MonitorKey::new(1, 10));
}

#[test]
fn derive_classifies_topology() {
    let (_, topo) = derive(&[]);
    assert_eq!(topo, Topology::Single);
    let one = [path(1, 1, true, true, 1, 1)];
    assert_eq!(derive(&one).1, Topology::Single);
    // Two lit targets sharing one source: clone.
    let clone = [path(1, 1, true, true, 1, 7), path(1, 2, true, true, 1, 7)];
    assert_eq!(derive(&clone).1, Topology::Duplicate);
    // Two lit targets on distinct sources: span.
    let span = [path(1, 1, true, true, 1, 7), path(1, 2, true, true, 1, 8)];
    assert_eq!(derive(&span).1, Topology::Extend);
    // Duplicate path records for the same target are still one lit monitor.
    let dup_path = [path(1, 1, true, true, 1, 7), path(1, 1, true, true, 1, 7)];
    assert_eq!(derive(&dup_path).1, Topology::Single);
}

#[test]
fn extend_live_check_dedups_and_requires_all_lit() {
    // Two connected, both lit (one duplicated path): already live.
    let both_lit = [
        path(1, 1, true, true, 1, 7),
        path(1, 2, true, true, 1, 8),
        path(1, 2, true, true, 1, 8),
    ];
    assert!(extend_already_live(&both_lit));
    // Duplicate output lights both monitors but shares one source: not extend.
    let cloned = [path(1, 1, true, true, 1, 7), path(1, 2, true, true, 1, 7)];
    assert!(!extend_already_live(&cloned));
    // One dark, a lone monitor, and no paths: not a live extend.
    let one_dark = [path(1, 1, true, true, 1, 7), path(1, 2, true, false, 1, 8)];
    assert!(!extend_already_live(&one_dark));
    assert!(!extend_already_live(&both_lit[..1]));
    assert!(!extend_already_live(&[]));
}

#[test]
fn monitor_at_resolves_slots_past_the_end() {
    let monitors = vec![
        ConnectedMonitor {
            key: MonitorKey::new(1, 1001),
            name: "A".into(),
            is_active: true,
        },
        ConnectedMonitor {
            key: MonitorKey::new(1, 1002),
            name: "B".into(),
            is_active: false,
        },
    ];
    assert_eq!(monitor_at(&monitors, 0), Ok(MonitorKey::new(1, 1001)));
    assert_eq!(monitor_at(&monitors, 1), Ok(MonitorKey::new(1, 1002)));
    assert_eq!(
        monitor_at(&monitors, 5),
        Err(DisplayError::IndexNotFound(6))
    );
}

#[test]
fn mock_backend_records_calls_and_fails_with_codes() {
    use crate::domain::mock::{DisplayCall, MockDisplayBackend};

    let monitors = vec![ConnectedMonitor {
        key: MonitorKey::new(1, 1001),
        name: "A".into(),
        is_active: true,
    }];
    let mut mock = MockDisplayBackend::with_snapshot(monitors, Topology::Extend);
    assert_eq!(mock.snapshot().map(|(_, t)| t), Ok(Topology::Extend));
    assert_eq!(mock.switch_to_single(MonitorKey::new(1, 1001)), Ok(()));
    mock.extend_error_code = Some(87);
    assert_eq!(
        mock.switch_to_extend(),
        Err(DisplayError::ApplyFailed { code: 87 })
    );
    mock.snapshot_error_code = Some(122);
    assert_eq!(
        mock.snapshot(),
        Err(DisplayError::QueryFailed { code: 122 })
    );
    assert_eq!(
        mock.calls,
        [
            DisplayCall::Snapshot,
            DisplayCall::Single(MonitorKey::new(1, 1001)),
            DisplayCall::Extend,
            DisplayCall::Snapshot,
        ]
    );
}

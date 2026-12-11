use super::*;

#[test]
#[ignore = "needs an attached display and a working CCD driver"]
fn snapshot_smoke_on_system() {
    let mut backend = CcdBackend;
    let (monitors, _) = backend.snapshot().expect("CCD query must succeed");
    assert!(!monitors.is_empty(), "machine must have a monitor");
    let mut keys: Vec<MonitorKey> = monitors.iter().map(|m| m.key).collect();
    let sorted = {
        let mut s = keys.clone();
        s.sort_unstable();
        s
    };
    assert_eq!(keys, sorted, "snapshot keys must be sorted");
    keys.dedup();
    assert_eq!(keys.len(), monitors.len(), "stable keys must be unique");
    assert!(monitors.iter().all(|m| !m.name.is_empty()));
}

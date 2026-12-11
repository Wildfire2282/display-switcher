use super::*;
use std::sync::{Arc, LazyLock, Mutex};

/// Shared in-memory sink behind the one global test subscriber.
struct SharedSink(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for SharedSink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("sink mutex").extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn install_once() -> Arc<Mutex<Vec<u8>>> {
    static SINK: LazyLock<Arc<Mutex<Vec<u8>>>> = LazyLock::new(|| {
        let sink = Arc::new(Mutex::new(Vec::new()));
        let _ = tracing::subscriber::set_global_default(LogSubscriber {
            writer: Mutex::new(Box::new(SharedSink(Arc::clone(&sink)))),
            level: tracing::level_filters::LevelFilter::WARN,
        });
        sink
    });
    Arc::clone(&SINK)
}

// One test owns the global subscriber: level gate and line format are
// asserted sequentially against the same sink (no parallel races).
#[test]
fn subscriber_gates_below_warn_and_formats_lines() {
    let sink = install_once();
    sink.lock().expect("sink mutex").clear();
    tracing::info!("quiet");
    assert!(
        sink.lock().expect("sink mutex").is_empty(),
        "info below WARN must be gated out"
    );
    tracing::warn!(error = %"boom", hotkey_id = 3, "switch failed for {}", "monitor 2");
    let text = String::from_utf8(sink.lock().expect("sink mutex").clone()).expect("utf8");
    assert!(text.contains("Z WARN"), "{text}");
    assert!(text.contains("switch failed for monitor 2"), "{text}");
    assert!(text.contains("error=boom"), "{text}");
    assert!(text.contains("hotkey_id=3"), "{text}");
}

#[test]
fn utc_breakdown_matches_known_instants() {
    assert_eq!(utc_from_unix(0), (1970, 1, 1, 0, 0, 0));
    assert_eq!(utc_from_unix(1_700_000_000), (2023, 11, 14, 22, 13, 20));
    assert_eq!(utc_from_unix(-1), (1969, 12, 31, 23, 59, 59));
}

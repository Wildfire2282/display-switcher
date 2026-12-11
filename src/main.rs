//! Binary entry: install logging and guards, then hand off to [`App::run`].
#![windows_subsystem = "windows"]
// Same baseline-inherent duplicates as the lib (see `lib.rs`); the binary is
// a separate crate root so the allow must repeat here.
#![allow(clippy::multiple_crate_versions)]

use display_switcher::{
    App, SingleInstanceGuard, TOOL_ID_PASCAL, platform::show_critical, platform::show_error,
};
use std::process::exit;

fn main() {
    init_logging();
    // Dialog only, no `exit`: returning lets unwinding run destructors
    // (hotkey unregister, tray removal) before the process exits 101.
    std::panic::set_hook(Box::new(|info| {
        show_error(&info.to_string());
    }));
    let Some(_guard) = SingleInstanceGuard::acquire().unwrap_or_else(|err| {
        show_error(&err.to_string());
        exit(1);
    }) else {
        exit(0);
    };
    let mut app = App::new();
    let result = app.run();
    drop(app);
    if let Err(err) = result {
        show_critical(&err.to_string());
        exit(1);
    }
}

/// Install the `tracing` file sink under `%LOCALAPPDATA%\<Tool>\logs\`.
///
/// Subscriber installation is a binary-entry concern: the library crate
/// only emits events and never installs a global subscriber.
fn init_logging() {
    use tracing::level_filters::LevelFilter;

    let file = std::env::var("LOCALAPPDATA").ok().and_then(|base| {
        let dir = std::path::PathBuf::from(base)
            .join(TOOL_ID_PASCAL)
            .join("logs");
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join("display-switcher.log");
        // Bound growth: a resident process appending at debug level for
        // months would otherwise grow the log without limit. Oversized
        // files start over at launch (the previous run's tail is the
        // least valuable part to keep).
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > 1_048_576) {
            let _ = std::fs::remove_file(&path);
        }
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()
    });
    // Windowless release builds have no console: prefer the log file at
    // debug, fall back to stderr at warnings (visible under a debugger or
    // a dev console). The level gate is static, fixed at startup.
    let (writer, level): (Box<dyn std::io::Write + Send>, LevelFilter) = match file {
        Some(file) => (Box::new(file), LevelFilter::DEBUG),
        None => (Box::new(std::io::stderr()), LevelFilter::WARN),
    };
    let subscriber = LogSubscriber {
        writer: std::sync::Mutex::new(writer),
        level,
    };
    let _ = tracing::subscriber::set_global_default(subscriber);
}

/// Minimal line-oriented `tracing` subscriber: one line per event to a
/// mutex-guarded sink, all levels at or above `level` recorded.
///
/// Spans are unrecorded (this crate emits none), so the span lifecycle is
/// a no-op around one dummy id. This replaces the `tracing-subscriber`
/// fmt layer, whose registry and formatting machinery cost ~80KB of the
/// resident binary for a log that only writes warnings (plus one startup
/// info line); the static `max_level_hint` keeps disabled callsites
/// cached off by the interest registry.
struct LogSubscriber {
    writer: std::sync::Mutex<Box<dyn std::io::Write + Send>>,
    level: tracing::level_filters::LevelFilter,
}

impl tracing::Subscriber for LogSubscriber {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        self.level
            .into_level()
            .is_some_and(|max| metadata.level() <= &max)
    }

    fn max_level_hint(&self) -> Option<tracing::level_filters::LevelFilter> {
        Some(self.level)
    }

    fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        // `Id::from_u64(0)` is invalid; the id is never dereferenced.
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

    fn enter(&self, _span: &tracing::span::Id) {}

    fn exit(&self, _span: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let metadata = event.metadata();
        let mut collector = FieldCollector::default();
        event.record(&mut collector);
        if let Ok(mut writer) = self.writer.lock() {
            use std::io::Write as _;
            let _ = writeln!(
                writer,
                "{} {} {}: {}{}",
                timestamp_now(),
                metadata.level(),
                metadata.target(),
                collector.message,
                collector.fields
            );
        }
    }
}

/// Collects one event's fields: the `message` field becomes the line
/// body, everything else appends as ` name=value` in recording order.
/// Typed visitors (numbers, bools, errors) forward here by default, so
/// only strings and the debug fallback need explicit handling.
#[derive(Default)]
struct FieldCollector {
    message: String,
    fields: String,
}

impl FieldCollector {
    fn push(&mut self, field: &tracing::field::Field, rendered: &str) {
        use std::fmt::Write as _;
        if field.name() == "message" {
            self.message = rendered.to_string();
        } else {
            let _ = write!(self.fields, " {}={rendered}", field.name());
        }
    }
}

impl tracing::field::Visit for FieldCollector {
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        self.push(field, value);
    }

    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.push(field, &format!("{value:?}"));
    }
}

/// Current UTC time as `YYYY-MM-DDTHH:MM:SS.mmmZ`. A clock set before the
/// epoch reads as the epoch itself.
fn timestamp_now() -> String {
    let now = std::time::SystemTime::now();
    let (secs, millis) = match now.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => (
            i64::try_from(d.as_secs()).unwrap_or(i64::MAX),
            d.subsec_millis(),
        ),
        Err(_) => (0, 0),
    };
    let (year, month, day, hour, minute, second) = utc_from_unix(secs);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

/// Civil UTC breakdown of unix seconds (Howard Hinnant's algorithm).
fn utc_from_unix(secs: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let (hour, minute, second) = (
        (sod / 3_600) as u32,
        ((sod % 3_600) / 60) as u32,
        (sod % 60) as u32,
    );
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = if month <= 2 { y + 1 } else { y };
    (year, month, day, hour, minute, second)
}

#[cfg(test)]
mod tests {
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
        assert!(sink.lock().expect("sink mutex").is_empty());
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
}

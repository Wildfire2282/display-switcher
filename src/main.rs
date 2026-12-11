//! Binary entry: install logging and guards, then hand off to [`App::run`].
#![windows_subsystem = "windows"]
// Same baseline-inherent duplicates as the lib (see `lib.rs`); the binary is
// a separate crate root so the allow must repeat here.
#![allow(clippy::multiple_crate_versions)]

use display_switcher::{
    App, SingleInstanceGuard, init_logging, platform::show_critical, platform::show_error,
};
use std::process::exit;

fn main() {
    init_logging();
    // Dialog only, then the process ends: the release profile aborts on
    // panic (no unwinding), so tray/hotkey cleanup is best-effort OS-side.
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

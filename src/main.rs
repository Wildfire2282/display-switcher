//! Binary entry: install guards, then hand off to [`App::run`].
#![windows_subsystem = "windows"]
// Same baseline-inherent duplicates as the lib (see `lib.rs`); the binary is
// a separate crate root so the allow must repeat here.
#![allow(clippy::multiple_crate_versions)]

use display_switcher::{App, SingleInstanceGuard, platform::show_critical, platform::show_msgbox};
use std::process::exit;

fn main() {
    display_switcher::init_logging();
    // Dialog only, no `exit`: returning lets unwinding run destructors
    // (hotkey unregister, tray removal) before the process exits 101.
    std::panic::set_hook(Box::new(|info| {
        show_msgbox(&info.to_string());
    }));
    let Some(_guard) = SingleInstanceGuard::acquire().unwrap_or_else(|err| {
        show_msgbox(&err.to_string());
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

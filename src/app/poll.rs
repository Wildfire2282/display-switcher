//! Per-frame tray drains.

use super::{App, steps};
use crate::domain::DisplayBackend;

impl<B: DisplayBackend> App<B> {
    /// Drain tray click events: a left-click re-reads monitors/topology and
    /// refreshes the tooltip, so the click visibly does something instead of
    /// landing in a dead zone. It never changes system state (no modeset).
    /// A double-click produces two left releases first, so it refreshes too.
    pub(super) fn poll_tray(&mut self) {
        use tray_icon::TrayIconEvent;
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            match event {
                TrayIconEvent::Click {
                    button,
                    button_state,
                    ..
                } if steps::is_left_click_refresh(&button, &button_state) => self.refresh_ui(),
                // Required: `TrayIconEvent` is `#[non_exhaustive]`, so future
                // shell variants must ignore-and-continue rather than break
                // the build. Hover/move/right/middle clicks stay inert.
                _ => {}
            }
        }
    }
}

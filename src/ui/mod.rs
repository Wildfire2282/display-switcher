//! UI layer: tray icon, menu, tooltip, shared label helpers.
//!
//! `ui` never calls Win32 directly; window handles and shell calls live in
//! `platform`.
//!
//! Every render entry point takes a [`UiState`] snapshot — one borrowed
//! bundle of exactly what is on screen — instead of threading five loose
//! parameters through build/sync/tooltip calls.

use crate::domain::{ConnectedMonitor, Topology};
use crate::platform::AutostartState;
use crate::platform::locale::{Lang, LangMode};

pub mod i18n;
pub mod menu;
pub(crate) mod text;
pub mod tooltip;
pub mod tray;

pub use menu::{MenuHandles, MenuId, build_menu, from_id};
pub use tooltip::{TOOLTIP_BUDGET, format_tooltip};
pub use tray::TrayWrapper;

/// Immutable snapshot of everything the UI renders: monitors, autostart
/// state, session language mode, effective language, and live topology.
#[derive(Clone, Copy, Debug)]
pub struct UiState<'a> {
    /// Connected monitors in stable-key order.
    pub monitors: &'a [ConnectedMonitor],
    /// Run-at-login state as last probed.
    pub autostart: &'a AutostartState,
    /// Session language mode (checks follow this, labels follow `lang`).
    pub lang_mode: LangMode,
    /// Effective UI language (`lang_mode` resolved).
    pub lang: Lang,
    /// Live desktop topology.
    pub topology: Topology,
}

impl<'a> UiState<'a> {
    /// Bundle a snapshot from its parts.
    #[must_use]
    pub fn new(
        monitors: &'a [ConnectedMonitor],
        autostart: &'a AutostartState,
        lang_mode: LangMode,
        lang: Lang,
        topology: Topology,
    ) -> Self {
        Self {
            monitors,
            autostart,
            lang_mode,
            lang,
            topology,
        }
    }
}

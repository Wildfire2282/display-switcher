//! UI layer: tray icon, menu, tooltip, shared label helpers.
//!
//! `ui` never calls Win32 directly; window handles and shell calls live in
//! `platform`.

pub mod i18n;
pub mod menu;
pub(crate) mod text;
pub mod tooltip;
pub mod tray;

pub use menu::{MenuHandles, MenuId, build_menu, from_id};
pub use tooltip::{TOOLTIP_BUDGET, format_tooltip};
pub use tray::TrayWrapper;

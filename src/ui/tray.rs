//! Tray icon wrapper with the single `TrayWrapper` naming set.
//!
//! The tray reuses the exe-embedded icon (`Icon::from_resource(1)`, set by
//! `build.rs` via `embed-resource`). There is deliberately no software-rendered
//! fallback: the resource is embedded in every build this crate produces,
//! and a missing icon is a build defect that must surface as an error,
//! not as an untested degraded glyph.

use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::ui::UiState;
use crate::ui::menu::{MenuHandles, build_menu};
use crate::ui::tooltip::format_tooltip;

/// Wrapper around `tray-icon`'s `TrayIcon` plus the live menu handles.
pub(crate) struct TrayWrapper {
    tray: TrayIcon,
    handles: MenuHandles,
    /// Last tooltip text the shell was given; unchanged text is not re-sent.
    tooltip: String,
}

impl std::fmt::Debug for TrayWrapper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrayWrapper")
            .field("handles", &self.handles)
            .field("tooltip", &self.tooltip)
            .finish_non_exhaustive()
    }
}

/// Tray build failure (icon creation only; menus are infallible).
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum TrayError {
    /// The tray icon resource could not be loaded.
    #[error("failed to load tray icon")]
    Icon(#[source] tray_icon::BadIcon),
    /// The tray icon could not be created.
    #[error("failed to create tray icon")]
    Build(#[source] tray_icon::Error),
}

impl TrayWrapper {
    /// Build the tray icon, tooltip, and menu for `state`.
    ///
    /// # Errors
    ///
    /// Returns [`TrayError`] when the icon cannot be loaded or created.
    pub(crate) fn new(state: UiState<'_>) -> Result<Self, TrayError> {
        let handles = build_menu(state);
        let tooltip = format_tooltip(state);
        let tray = TrayIconBuilder::new()
            .with_icon(Icon::from_resource(1, None).map_err(TrayError::Icon)?)
            .with_tooltip(tooltip.clone())
            .with_menu(Box::new(handles.menu.clone()))
            .with_menu_on_left_click(false)
            .build()
            .map_err(TrayError::Build)?;
        Ok(Self {
            tray,
            handles,
            tooltip,
        })
    }

    /// Sync checks in place, rebuilding only when the shape changed
    /// (device add/remove/reorder/rename, language, or mode). The
    /// rebuild decision lives here, next to the handles that bake labels.
    pub(crate) fn sync(&mut self, state: UiState<'_>) {
        if !self.handles.sync_state(state) {
            self.rebuild(state);
        } else {
            self.update_tooltip(state);
        }
    }

    fn rebuild(&mut self, state: UiState<'_>) {
        let handles = build_menu(state);
        self.tray.set_menu(Some(Box::new(handles.menu.clone())));
        self.handles = handles;
        self.update_tooltip(state);
    }

    fn update_tooltip(&mut self, state: UiState<'_>) {
        let text = format_tooltip(state);
        if text == self.tooltip {
            return;
        }
        if let Err(err) = self.tray.set_tooltip(Some(text.clone())) {
            // Cache stays stale so the next sync retries the send.
            tracing::warn!(error = %err, "tray set_tooltip failed");
            return;
        }
        self.tooltip = text;
    }
}

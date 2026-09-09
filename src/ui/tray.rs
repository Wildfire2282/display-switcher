//! Tray icon wrapper with the single `TrayWrapper` naming set.
//!
//! The tray reuses the exe-embedded icon (`Icon::from_resource(1)`); the
//! software-rendered monitor glyph below is only a fallback for when the
//! resource lookup fails (see SPEC for the bitmap-size exemption).

use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::domain::{ConnectedMonitor, Topology};
use crate::platform::{
    AutostartState,
    locale::{Lang, LangMode},
};
use crate::ui::menu::{MenuHandles, build_menu};
use crate::ui::tooltip::format_tooltip;

/// Wrapper around `tray-icon`'s `TrayIcon` plus the live menu handles.
pub struct TrayWrapper {
    tray: TrayIcon,
    handles: MenuHandles,
}

/// Tray build failure (icon creation only; menus are infallible).
#[derive(Debug, thiserror::Error)]
pub enum TrayError {
    /// The tray icon pixels or resource could not be loaded.
    #[error("failed to load tray icon")]
    Icon(#[source] tray_icon::BadIcon),
    /// The tray icon could not be created.
    #[error("failed to create tray icon")]
    Build(#[source] tray_icon::Error),
}

fn load_icon() -> Result<Icon, tray_icon::BadIcon> {
    Icon::from_resource(1, None).or_else(|_| {
        const SIZE: u32 = 64;
        Icon::from_rgba(fallback_monitor_rgba(SIZE), SIZE, SIZE)
    })
}

impl TrayWrapper {
    /// Build the tray icon, tooltip, and menu for the current state.
    ///
    /// # Errors
    ///
    /// Returns [`TrayError`] when the icon cannot be loaded or created.
    pub fn new(
        monitors: &[ConnectedMonitor],
        autostart: &AutostartState,
        mode: LangMode,
        lang: Lang,
        topology: Topology,
    ) -> Result<Self, TrayError> {
        let handles = build_menu(monitors, autostart, mode, lang, topology);
        let tray = TrayIconBuilder::new()
            .with_icon(load_icon().map_err(TrayError::Icon)?)
            .with_tooltip(format_tooltip(monitors, lang))
            .with_menu(Box::new(handles.menu.clone()))
            .with_menu_on_left_click(false)
            .build()
            .map_err(TrayError::Build)?;
        Ok(Self { tray, handles })
    }

    /// Rebuild the whole menu (device add/remove/reorder/rename/language/mode only).
    pub fn rebuild_menu(
        &mut self,
        monitors: &[ConnectedMonitor],
        autostart: &AutostartState,
        mode: LangMode,
        lang: Lang,
        topology: Topology,
    ) {
        let handles = build_menu(monitors, autostart, mode, lang, topology);
        self.tray.set_menu(Some(Box::new(handles.menu.clone())));
        self.handles = handles;
        self.update_tooltip(monitors, lang);
    }

    /// Sync checks in place, rebuilding only when the shape changed.
    pub fn sync_menu(
        &mut self,
        monitors: &[ConnectedMonitor],
        autostart: &AutostartState,
        mode: LangMode,
        lang: Lang,
        topology: Topology,
    ) {
        if !self
            .handles
            .sync_state(monitors, autostart, mode, lang, topology)
        {
            self.rebuild_menu(monitors, autostart, mode, lang, topology);
        } else {
            self.update_tooltip(monitors, lang);
        }
    }

    /// Refresh the one-line status tooltip.
    pub fn update_tooltip(&self, monitors: &[ConnectedMonitor], lang: Lang) {
        if let Err(err) = self.tray.set_tooltip(Some(format_tooltip(monitors, lang))) {
            tracing::warn!(error = %err, "tray set_tooltip failed");
        }
    }

    /// Reload the tray icon (resource first, software fallback second).
    pub fn update_icon(&self) {
        match load_icon() {
            Ok(icon) => {
                if let Err(err) = self.tray.set_icon(Some(icon)) {
                    tracing::warn!(error = %err, "tray set_icon failed");
                }
            }
            Err(err) => tracing::warn!(error = %err, "tray icon reload failed"),
        }
    }
}

/// Fallback tray bitmap: black monitor glyph on transparency, RGBA order.
///
/// Matches the exe icon artwork (Lucide monitor, 24x24 viewBox, stroke 2);
/// supersampled 8x8 per pixel for edge coverage.
fn fallback_monitor_rgba(size: u32) -> Vec<u8> {
    const VIEW: f32 = 24.0;
    const HALF: f32 = 1.0;
    fn sd_round_rect(px: f32, py: f32) -> f32 {
        let qx = (px - 12.0).abs() - 8.0;
        let qy = (py - 10.0).abs() - 5.0;
        let ax = qx.max(0.0);
        let ay = qy.max(0.0);
        (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - 2.0
    }
    fn dist_seg(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
        let vx = bx - ax;
        let vy = by - ay;
        let t = (((px - ax) * vx + (py - ay) * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
        let dx = px - ax - vx * t;
        let dy = py - ay - vy * t;
        (dx * dx + dy * dy).sqrt()
    }
    let ss: usize = 8;
    let s = size as usize;
    let grid = (s * ss) as f32;
    let mut rgba = vec![0u8; s * s * 4];
    for y in 0..s {
        for x in 0..s {
            let mut hit = 0usize;
            for sy in 0..ss {
                for sx in 0..ss {
                    let vx = ((x * ss + sx) as f32 + 0.5) / grid * VIEW;
                    let vy = ((y * ss + sy) as f32 + 0.5) / grid * VIEW;
                    let black = sd_round_rect(vx, vy).abs() <= HALF
                        || dist_seg(vx, vy, 8.0, 21.0, 16.0, 21.0) <= HALF
                        || dist_seg(vx, vy, 12.0, 17.0, 12.0, 21.0) <= HALF;
                    if black {
                        hit += 1;
                    }
                }
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let a = (255.0 * hit as f32 / (ss * ss) as f32 + 0.5) as u8;
            let i = (y * s + x) * 4;
            rgba[i] = 0;
            rgba[i + 1] = 0;
            rgba[i + 2] = 0;
            rgba[i + 3] = a;
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_rgba_has_expected_layout() {
        let rgba = fallback_monitor_rgba(16);
        assert_eq!(rgba.len(), 16 * 16 * 4);
        // Transparent corners, opaque glyph pixels somewhere in the middle.
        assert_eq!(rgba[3], 0);
        assert!(rgba.iter().skip(3).step_by(4).any(|&a| a > 0));
    }
}

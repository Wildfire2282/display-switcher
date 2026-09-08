use crate::display::ConnectedMonitor;
use tray_icon::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

pub const MENU_ID_EXTEND: &str = "extend";
pub const MENU_ID_AUTOSTART: &str = "autostart";
pub const MENU_ID_QUIT: &str = "quit";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Single(u32),
    Extend,
    AutostartToggle,
    Quit,
}

pub fn action_for_menu_id(id: &str) -> Option<TrayAction> {
    if let Some(target_id_str) = id.strip_prefix("single:")
        && let Ok(target_id) = target_id_str.parse::<u32>()
    {
        return Some(TrayAction::Single(target_id));
    }
    match id {
        MENU_ID_EXTEND => Some(TrayAction::Extend),
        MENU_ID_AUTOSTART => Some(TrayAction::AutostartToggle),
        MENU_ID_QUIT => Some(TrayAction::Quit),
        _ => None,
    }
}

pub struct Tray {
    icon: TrayIcon,
}

impl Tray {
    pub fn new(monitors: &[ConnectedMonitor], autostart_checked: bool) -> anyhow::Result<Self> {
        let menu = build_menu(monitors, autostart_checked)?;
        let icon = Icon::from_resource(1, None).or_else(|_| {
            let rgba = vec![30u8; 32 * 32 * 4];
            Icon::from_rgba(rgba, 32, 32)
        })?;
        let tip = compute_tooltip(monitors);
        let tray_icon = TrayIconBuilder::new()
            .with_icon(icon)
            .with_tooltip(tip)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;
        Ok(Self { icon: tray_icon })
    }

    pub fn update_menu(&self, monitors: &[ConnectedMonitor], autostart_checked: bool) {
        if let Ok(menu) = build_menu(monitors, autostart_checked) {
            self.icon.set_menu(Some(Box::new(menu)));
        }
        let tip = compute_tooltip(monitors);
        let _ = self.icon.set_tooltip(Some(tip));
    }
}

/// 根据当前显示器激活状态生成悬停提示文本。
pub fn compute_tooltip(monitors: &[ConnectedMonitor]) -> String {
    let active_monitors: Vec<_> = monitors.iter().filter(|m| m.is_active).collect();
    if active_monitors.len() > 1 {
        format!(
            "display-switcher\n当前状态: 扩展多屏 ({} 台)",
            active_monitors.len()
        )
    } else if let Some(m) = active_monitors.first() {
        format!("display-switcher\n当前状态: 仅 {}", m.name)
    } else {
        "display-switcher".to_string()
    }
}

pub fn build_menu(monitors: &[ConnectedMonitor], autostart_checked: bool) -> anyhow::Result<Menu> {
    let menu = Menu::new();
    let is_extended = monitors.iter().filter(|m| m.is_active).count() > 1;

    for (i, m) in monitors.iter().enumerate() {
        let hotkey_hint = match i {
            0 => " (Ctrl+Shift+Z)",
            1 => " (Ctrl+Shift+X)",
            _ => "",
        };
        let label = format!(
            "仅 {}: {} ({}×{} @ {}Hz){}",
            i + 1,
            m.name,
            m.width,
            m.height,
            m.refresh_hz,
            hotkey_hint
        );
        let id = format!("single:{}", m.target_id);
        // 状态互斥：仅在非扩展模式且当前屏幕激活时显示勾选，保证全局视觉上单一状态指示
        let is_checked = !is_extended && m.is_active;
        let item = CheckMenuItem::with_id(id, label, true, is_checked, None);
        menu.append(&item)?;
    }
    menu.append(&PredefinedMenuItem::separator())?;

    let extend_label = if monitors.len() <= 2 {
        "扩展双屏 (Ctrl+Shift+C)"
    } else {
        "扩展多屏 (Ctrl+Shift+C)"
    };
    let extend_enabled = monitors.len() >= 2;
    let extend_item = CheckMenuItem::with_id(
        MENU_ID_EXTEND,
        extend_label,
        extend_enabled,
        is_extended,
        None,
    );
    menu.append(&extend_item)?;

    menu.append(&PredefinedMenuItem::separator())?;
    let autostart_item =
        CheckMenuItem::with_id(MENU_ID_AUTOSTART, "开机自启", true, autostart_checked, None);
    menu.append(&autostart_item)?;

    let quit_item = MenuItem::with_id(MENU_ID_QUIT, "退出", true, None);
    menu.append(&quit_item)?;
    Ok(menu)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_id_maps_to_action() {
        assert_eq!(
            action_for_menu_id("single:1001"),
            Some(TrayAction::Single(1001))
        );
        assert_eq!(action_for_menu_id("extend"), Some(TrayAction::Extend));
        assert_eq!(
            action_for_menu_id("autostart"),
            Some(TrayAction::AutostartToggle)
        );
        assert_eq!(action_for_menu_id("quit"), Some(TrayAction::Quit));
        assert_eq!(action_for_menu_id("unknown"), None);
    }

    #[test]
    fn build_menu_populates_monitors() {
        let monitors = vec![
            ConnectedMonitor {
                adapter_low: 1,
                target_id: 1001,
                name: "Display 1".to_string(),
                width: 3840,
                height: 2160,
                refresh_hz: 60,
                is_active: true,
            },
            ConnectedMonitor {
                adapter_low: 1,
                target_id: 1002,
                name: "Display 2".to_string(),
                width: 2560,
                height: 1440,
                refresh_hz: 60,
                is_active: false,
            },
        ];
        let menu = build_menu(&monitors, true).expect("构建动态菜单必须成功");
        assert_eq!(menu.items().len(), 7); // 2 monitors + sep + extend + sep + autostart + quit
    }

    #[test]
    fn compute_tooltip_reflects_single_and_extended_states() {
        let single = vec![ConnectedMonitor {
            adapter_low: 1,
            target_id: 1001,
            name: "Display 1".to_string(),
            width: 3840,
            height: 2160,
            refresh_hz: 60,
            is_active: true,
        }];
        assert!(compute_tooltip(&single).contains("仅 Display 1"));

        let extended = vec![
            ConnectedMonitor {
                adapter_low: 1,
                target_id: 1001,
                name: "Display 1".to_string(),
                width: 3840,
                height: 2160,
                refresh_hz: 60,
                is_active: true,
            },
            ConnectedMonitor {
                adapter_low: 1,
                target_id: 1002,
                name: "Display 2".to_string(),
                width: 2560,
                height: 1440,
                refresh_hz: 60,
                is_active: true,
            },
        ];
        assert!(compute_tooltip(&extended).contains("扩展多屏 (2 台)"));
    }
}

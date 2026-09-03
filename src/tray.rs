use crate::display::DisplayMode;
use tray_icon::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

pub const MENU_ID_4K: &str = "switch-4k";
pub const MENU_ID_2K: &str = "switch-2k";
pub const MENU_ID_EXTEND: &str = "switch-extend";
pub const MENU_ID_AUTOSTART: &str = "autostart";
pub const MENU_ID_QUIT: &str = "quit";

pub const MENU_LABEL_4K: &str = "切换到 4K 显示器 (Ctrl+Shift+Z)";
pub const MENU_LABEL_2K: &str = "切换到 2K 显示器 (Ctrl+Shift+X)";
pub const MENU_LABEL_EXTEND: &str = "扩展双屏 (Ctrl+Shift+C)";
pub const MENU_LABEL_AUTOSTART: &str = "开机自启";
pub const MENU_LABEL_QUIT: &str = "退出";

pub fn mode_for_menu_id(id: &str) -> Option<DisplayMode> {
    match id {
        MENU_ID_4K => Some(DisplayMode::Only4K),
        MENU_ID_2K => Some(DisplayMode::Only2K),
        MENU_ID_EXTEND => Some(DisplayMode::Extend),
        _ => None,
    }
}

pub struct Tray {
    _icon: TrayIcon,
    _item_4k: MenuItem,
    _item_2k: MenuItem,
    _item_extend: MenuItem,
    item_autostart: CheckMenuItem,
    _item_quit: MenuItem,
}

impl Tray {
    pub fn new(autostart_checked: bool) -> anyhow::Result<Self> {
        let menu = Menu::new();
        let item_4k = MenuItem::with_id(MENU_ID_4K, MENU_LABEL_4K, true, None);
        let item_2k = MenuItem::with_id(MENU_ID_2K, MENU_LABEL_2K, true, None);
        let item_extend = MenuItem::with_id(MENU_ID_EXTEND, MENU_LABEL_EXTEND, true, None);
        let item_autostart = CheckMenuItem::with_id(
            MENU_ID_AUTOSTART,
            MENU_LABEL_AUTOSTART,
            true,
            autostart_checked,
            None,
        );
        let item_quit = MenuItem::with_id(MENU_ID_QUIT, MENU_LABEL_QUIT, true, None);
        menu.append_items(&[
            &item_4k,
            &item_2k,
            &item_extend,
            &PredefinedMenuItem::separator(),
            &item_autostart,
            &item_quit,
        ])?;

        // 托盘图标复用 exe 内嵌资源（build.rs 打入的 ID 1 图标）。
        let icon = Icon::from_resource(1, None).or_else(|_| {
            let rgba = vec![30u8; 32 * 32 * 4];
            Icon::from_rgba(rgba, 32, 32)
        })?;
        let tray_icon = TrayIconBuilder::new()
            .with_icon(icon)
            .with_tooltip("display-switcher")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;
        Ok(Self {
            _icon: tray_icon,
            _item_4k: item_4k,
            _item_2k: item_2k,
            _item_extend: item_extend,
            item_autostart,
            _item_quit: item_quit,
        })
    }

    /// 自启切换后回显勾选状态。
    pub fn set_autostart_checked(&self, checked: bool) {
        self.item_autostart.set_checked(checked);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_id_maps_to_display_mode() {
        assert_eq!(mode_for_menu_id(MENU_ID_4K), Some(DisplayMode::Only4K));
        assert_eq!(mode_for_menu_id(MENU_ID_2K), Some(DisplayMode::Only2K));
        assert_eq!(mode_for_menu_id(MENU_ID_EXTEND), Some(DisplayMode::Extend));
        assert_eq!(mode_for_menu_id("unknown"), None);
    }

    #[test]
    fn menu_labels_mention_hotkeys() {
        assert!(MENU_LABEL_4K.contains("Ctrl+Shift+Z"));
        assert!(MENU_LABEL_2K.contains("Ctrl+Shift+X"));
        assert!(MENU_LABEL_EXTEND.contains("Ctrl+Shift+C"));
    }
}

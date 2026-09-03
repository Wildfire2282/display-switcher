#![windows_subsystem = "windows"]

mod display;
mod hotkey;

use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

fn main() {
    if let Err(err) = hotkey::register_all() {
        hotkey::report_hotkey_error(&err);
    }

    let mut msg = MSG::default();
    unsafe {
        // 后台常驻：同一消息泵分发 WM_HOTKEY；Task 5 在此 poll 托盘菜单 channel。
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_HOTKEY {
                let id = msg.wParam.0 as i32;
                if let Some(mode) = hotkey::mode_for_hotkey(id)
                    && let Err(err) = display::switch_to(mode)
                {
                    hotkey::report_display_error(mode, &err);
                }
            }
        }
    }

    hotkey::unregister_all();
}

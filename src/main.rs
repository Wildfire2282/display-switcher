#![windows_subsystem = "windows"]

mod autostart;
mod display;
mod hotkey;
mod tray;

use tray_icon::menu::MenuEvent;
use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, PostQuitMessage, WM_HOTKEY};

fn main() {
    if let Err(err) = hotkey::register_all() {
        hotkey::report_hotkey_error(&err);
    }

    // 托盘失败即退：无托盘的后台进程用户无法操作。
    let tray = match tray::Tray::new(autostart::is_enabled().unwrap_or(false)) {
        Ok(t) => t,
        Err(err) => {
            hotkey::unregister_all();
            hotkey::report_startup_error(&format!("托盘初始化失败：{err}"));
            return;
        }
    };

    let mut msg = MSG::default();
    // SAFETY: GetMessageW 是线程消息队列的标准阻塞读取；msg 为栈上 MSG，
    // 循环内仅读其 message/wParam，无指针逃逸与跨线程共享。
    unsafe {
        // 单消息泵：WM_HOTKEY 分发 + 托盘菜单 channel 非阻塞 poll。
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_HOTKEY {
                let id = msg.wParam.0 as i32;
                if let Some(mode) = hotkey::mode_for_hotkey(id)
                    && let Err(err) = display::switch_to(mode)
                {
                    hotkey::report_display_error(mode, &err);
                }
            }
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                let id = event.id().0.as_str();
                if let Some(mode) = tray::mode_for_menu_id(id) {
                    if let Err(err) = display::switch_to(mode) {
                        hotkey::report_display_error(mode, &err);
                    }
                } else if id == tray::MENU_ID_AUTOSTART {
                    match autostart::toggle() {
                        Ok(enabled) => tray.set_autostart_checked(enabled),
                        Err(err) => hotkey::report_startup_error(&err.to_string()),
                    }
                } else if id == tray::MENU_ID_QUIT {
                    PostQuitMessage(0);
                }
            }
        }
    }

    hotkey::unregister_all();
}

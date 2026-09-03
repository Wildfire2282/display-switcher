#![windows_subsystem = "windows"]

mod display;

use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG};

fn main() {
    let mut msg = MSG::default();
    unsafe {
        // 后台常驻：阻塞在消息队列上，无窗口、无控制台。
        // Task 3/5 在此分发 WM_HOTKEY 并 poll 托盘菜单 channel。
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            // 暂无分发逻辑：Task 2 先验证 CCD，Task 3 接热键。
        }
    }
}

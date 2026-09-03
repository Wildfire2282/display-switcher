use crate::display::{DisplayError, DisplayMode};
use thiserror::Error;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_CONTROL, MOD_SHIFT, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
use windows::core::{PCWSTR, w};

pub const HOTKEY_ID_4K: i32 = 1;
pub const HOTKEY_ID_2K: i32 = 2;
pub const HOTKEY_ID_EXTEND: i32 = 3;

const VK_Z: u32 = 0x5A;
const VK_X: u32 = 0x58;
const VK_C: u32 = 0x43;

#[derive(Debug, Error)]
pub enum HotkeyError {
    #[error("全局快捷键 {combination} 注册失败，可能被其他软件占用")]
    AlreadyInUse { combination: String },
}

pub fn mode_for_hotkey(id: i32) -> Option<DisplayMode> {
    match id {
        HOTKEY_ID_4K => Some(DisplayMode::Only4K),
        HOTKEY_ID_2K => Some(DisplayMode::Only2K),
        HOTKEY_ID_EXTEND => Some(DisplayMode::Extend),
        _ => None,
    }
}

pub fn describe_hotkey(id: i32) -> &'static str {
    match id {
        HOTKEY_ID_4K => "Ctrl+Shift+Z",
        HOTKEY_ID_2K => "Ctrl+Shift+X",
        HOTKEY_ID_EXTEND => "Ctrl+Shift+C",
        _ => "未知快捷键",
    }
}

fn modifiers() -> HOT_KEY_MODIFIERS {
    MOD_CONTROL | MOD_SHIFT
}

/// 注册三组全局快捷键；任一组被占用即返回该组合，调用方弹框明示。
pub fn register_all() -> Result<(), HotkeyError> {
    for (id, vk) in [
        (HOTKEY_ID_4K, VK_Z),
        (HOTKEY_ID_2K, VK_X),
        (HOTKEY_ID_EXTEND, VK_C),
    ] {
        // SAFETY: hwnd=None 将热键绑定到调用线程消息队列，与主循环 GetMessage
        // 同线程；id/vk 均为模块内常量，无指针与资源转移。
        if unsafe { RegisterHotKey(None, id, modifiers(), vk) }.is_err() {
            // 回滚已注册项，避免半吊子状态。
            unregister_all();
            return Err(HotkeyError::AlreadyInUse {
                combination: describe_hotkey(id).to_string(),
            });
        }
    }
    Ok(())
}

pub fn unregister_all() {
    for id in [HOTKEY_ID_4K, HOTKEY_ID_2K, HOTKEY_ID_EXTEND] {
        // SAFETY: 与 register_all 配对注销同一线程热键；重复注销返回错误被忽略。
        let _ = unsafe { UnregisterHotKey(None, id) };
    }
}

fn show_error(title: PCWSTR, text: &str) {
    let text_w: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: text_w 以 NUL 结尾且在调用期间出借有效；MessageBoxW 同步返回。
    unsafe {
        MessageBoxW(None, PCWSTR(text_w.as_ptr()), title, MB_OK | MB_ICONERROR);
    }
}

pub fn report_hotkey_error(err: &HotkeyError) {
    show_error(w!("display-switcher"), &err.to_string());
}

pub fn report_startup_error(text: &str) {
    show_error(w!("display-switcher"), text);
}

pub fn report_display_error(mode: DisplayMode, err: &DisplayError) {
    let what = match mode {
        DisplayMode::Only4K => "切换到 4K 显示器失败",
        DisplayMode::Only2K => "切换到 2K 显示器失败",
        DisplayMode::Extend => "切换到扩展双屏失败",
    };
    show_error(w!("display-switcher"), &format!("{what}：{err}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_id_maps_to_display_mode() {
        assert_eq!(mode_for_hotkey(HOTKEY_ID_4K), Some(DisplayMode::Only4K));
        assert_eq!(mode_for_hotkey(HOTKEY_ID_2K), Some(DisplayMode::Only2K));
        assert_eq!(mode_for_hotkey(HOTKEY_ID_EXTEND), Some(DisplayMode::Extend));
        assert_eq!(mode_for_hotkey(9999), None);
    }

    #[test]
    fn hotkey_describes_its_combination() {
        assert!(describe_hotkey(HOTKEY_ID_4K).contains("Z"));
        assert!(describe_hotkey(HOTKEY_ID_2K).contains("X"));
        assert!(describe_hotkey(HOTKEY_ID_EXTEND).contains("C"));
    }
}

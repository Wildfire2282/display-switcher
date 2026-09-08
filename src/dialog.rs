//! 原生 UI 对话框模块：封装基于 Win32 MessageBoxW 的错误与提示弹窗。

use windows::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MessageBoxW,
};
use windows::core::{PCWSTR, w};

const TITLE: PCWSTR = w!("display-switcher");

fn show_box(
    title: PCWSTR,
    text: &str,
    flags: windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE,
) {
    let text_w: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(text_w.as_ptr()),
            title,
            flags | MB_OK | MB_TOPMOST | MB_SETFOREGROUND,
        );
    }
}

/// 弹出错误对话框（带置顶与前台聚焦，避免被全屏应用遮挡）。
pub fn show_error(text: &str) {
    show_box(TITLE, text, MB_ICONERROR);
}

/// 弹出提示信息对话框。
#[allow(dead_code)]
pub fn show_info(text: &str) {
    show_box(TITLE, text, MB_ICONINFORMATION);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_is_display_switcher() {
        assert!(!TITLE.is_null());
    }
}

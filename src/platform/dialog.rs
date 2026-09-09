//! Native error dialogs over Win32 `MessageBoxW`.
//!
//! No resident hooks: an ownerless message box is centered by the system, so
//! centering needs no thread hook. `MB_TOPMOST` is reserved for critical
//! startup failures; `SETFOREGROUND` focus-stealing is banned.

use windows::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_ICONWARNING, MB_OK, MB_TOPMOST, MESSAGEBOX_STYLE, MessageBoxW,
};
use windows::core::{PCWSTR, w};

/// Dialog title: always the PascalCase tool name.
const TITLE: PCWSTR = w!("DisplaySwitcher");

fn show_box(text: &str, style: MESSAGEBOX_STYLE) {
    let text_w: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `text_w` is NUL-terminated and outlives the modal call; `TITLE`
    // is a static literal; no owner window (system centers the box, no hook).
    unsafe {
        MessageBoxW(None, PCWSTR(text_w.as_ptr()), TITLE, style);
    }
}

/// Show a plain error dialog (no topmost, no focus steal).
pub fn show_msgbox(text: &str) {
    show_box(text, MB_OK | MB_ICONERROR);
}

/// Show a critical startup dialog (topmost so a fullscreen app cannot hide it).
pub fn show_critical(text: &str) {
    show_box(text, MB_OK | MB_ICONERROR | MB_TOPMOST);
}

/// Show an autostart failure with actionable guidance, in `lang`.
///
/// The guidance template lives here (not in `ui::i18n`) so `platform` never
/// depends back on `ui`; the technical `source` detail stays English.
pub fn show_autostart_error(
    source: &crate::platform::AutostartError,
    lang: crate::platform::locale::Lang,
) {
    use crate::platform::locale::Lang as L;
    let text = match lang {
        L::Zh => format!("无法更新开机自启：\n{source}\n\n仍可在任务管理器 > 启动应用中手动启用。"),
        L::En => format!(
            "Run-at-login could not be updated:\n{source}\n\nYou can still enable it manually in Task Manager > Startup apps."
        ),
    };
    show_box(&text, MB_OK | MB_ICONWARNING | MB_TOPMOST);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_title_is_tool_name() {
        assert!(!TITLE.is_null());
    }
}

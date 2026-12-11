//! Native message dialogs over Win32 `MessageBoxW`: one function per
//! severity, text supplied fully formatted by the caller.
//!
//! No resident hooks: an ownerless message box is centered by the system,
//! so centering needs no thread hook. `MB_TOPMOST` is reserved for
//! critical/warning dialogs; `SETFOREGROUND` focus-stealing is banned.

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

/// Plain error dialog (error icon, no topmost, no focus steal).
pub fn show_error(text: &str) {
    show_box(text, MB_OK | MB_ICONERROR);
}

/// Warning dialog (warning icon, topmost so a fullscreen app cannot hide it).
pub(crate) fn show_warning(text: &str) {
    show_box(text, MB_OK | MB_ICONWARNING | MB_TOPMOST);
}

/// Critical startup dialog (error icon, topmost).
pub fn show_critical(text: &str) {
    show_box(text, MB_OK | MB_ICONERROR | MB_TOPMOST);
}

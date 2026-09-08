use thiserror::Error;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_CONTROL, MOD_SHIFT, RegisterHotKey, UnregisterHotKey,
};

pub const HOTKEY_ID_MONITOR_1: i32 = 1;
pub const HOTKEY_ID_MONITOR_2: i32 = 2;
pub const HOTKEY_ID_EXTEND: i32 = 3;

const VK_Z: u32 = 0x5A;
const VK_X: u32 = 0x58;
const VK_C: u32 = 0x43;

#[derive(Debug, Error)]
pub enum HotkeyError {
    #[error("全局快捷键 {combination} 注册失败，可能被其他软件占用")]
    AlreadyInUse { combination: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyAction {
    MonitorIndex(usize),
    Extend,
}

pub fn action_for_hotkey(id: i32) -> Option<HotkeyAction> {
    match id {
        HOTKEY_ID_MONITOR_1 => Some(HotkeyAction::MonitorIndex(0)),
        HOTKEY_ID_MONITOR_2 => Some(HotkeyAction::MonitorIndex(1)),
        HOTKEY_ID_EXTEND => Some(HotkeyAction::Extend),
        _ => None,
    }
}

pub fn describe_hotkey(id: i32) -> &'static str {
    match id {
        HOTKEY_ID_MONITOR_1 => "Ctrl+Shift+Z",
        HOTKEY_ID_MONITOR_2 => "Ctrl+Shift+X",
        HOTKEY_ID_EXTEND => "Ctrl+Shift+C",
        _ => "未知快捷键",
    }
}

fn modifiers() -> HOT_KEY_MODIFIERS {
    MOD_CONTROL | MOD_SHIFT
}

/// 注册三组全局快捷键；任一组被占用即返回该组合，调用方弹框明示。
pub fn register_all() -> Result<(), HotkeyError> {
    let mut failed = Vec::new();
    for (id, vk) in [
        (HOTKEY_ID_MONITOR_1, VK_Z),
        (HOTKEY_ID_MONITOR_2, VK_X),
        (HOTKEY_ID_EXTEND, VK_C),
    ] {
        // SAFETY: hwnd=None 将热键绑定到调用线程消息队列，与主循环 GetMessage
        // 同线程；id/vk 均为模块内常量，无指针与资源转移。
        if unsafe { RegisterHotKey(None, id, modifiers(), vk) }.is_err() {
            failed.push(describe_hotkey(id));
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(HotkeyError::AlreadyInUse {
            combination: failed.join("、"),
        })
    }
}

pub fn unregister_all() {
    for id in [HOTKEY_ID_MONITOR_1, HOTKEY_ID_MONITOR_2, HOTKEY_ID_EXTEND] {
        // SAFETY: 与 register_all 配对注销同一线程热键；重复注销返回错误被忽略。
        let _ = unsafe { UnregisterHotKey(None, id) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hotkey_id_maps_to_action() {
        assert_eq!(
            action_for_hotkey(HOTKEY_ID_MONITOR_1),
            Some(HotkeyAction::MonitorIndex(0))
        );
        assert_eq!(
            action_for_hotkey(HOTKEY_ID_MONITOR_2),
            Some(HotkeyAction::MonitorIndex(1))
        );
        assert_eq!(
            action_for_hotkey(HOTKEY_ID_EXTEND),
            Some(HotkeyAction::Extend)
        );
        assert_eq!(action_for_hotkey(9999), None);
    }

    #[test]
    fn hotkey_describes_its_combination() {
        assert!(describe_hotkey(HOTKEY_ID_MONITOR_1).contains("Z"));
        assert!(describe_hotkey(HOTKEY_ID_MONITOR_2).contains("X"));
        assert!(describe_hotkey(HOTKEY_ID_EXTEND).contains("C"));
    }

    #[test]
    fn live_hotkey_registration_and_unregistration_lifecycle() {
        // 注册热键（在不同机器上可能成功或报告特定被占组合）
        let res = register_all();
        if let Err(HotkeyError::AlreadyInUse { combination }) = &res {
            assert!(!combination.is_empty(), "冲突时必须指出具体组合");
        }
        // 必须能安全注销且幂等无 panic
        unregister_all();
        unregister_all();
    }
}

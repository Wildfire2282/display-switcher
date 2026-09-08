//! 开机自启：HKCU Run 注册表读写。

use thiserror::Error;
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};

const RUN_SUBKEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "DisplaySwitcher";

#[derive(Debug, Error)]
pub enum AutostartError {
    #[error("读写开机自启注册表失败：{0}")]
    Registry(String),
}

pub type Result<T> = std::result::Result<T, AutostartError>;

fn run_key() -> Result<RegKey> {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_SUBKEY)
        .map_err(|e| AutostartError::Registry(e.to_string()))
}

/// 当前 exe 的自启命令（带引号防空格路径）。
fn autostart_command() -> Result<String> {
    let exe = std::env::current_exe().map_err(|e| AutostartError::Registry(e.to_string()))?;
    Ok(format!("\"{}\"", exe.display()))
}

pub fn is_enabled() -> Result<bool> {
    let key = run_key()?;
    match key.get_value::<String, _>(VALUE_NAME) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(AutostartError::Registry(e.to_string())),
    }
}

pub fn set_enabled(enabled: bool) -> Result<()> {
    if enabled {
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(RUN_SUBKEY)
            .map_err(|e| AutostartError::Registry(e.to_string()))?;
        key.set_value(VALUE_NAME, &autostart_command()?)
            .map_err(|e| AutostartError::Registry(e.to_string()))
    } else {
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(RUN_SUBKEY, KEY_SET_VALUE)
            .map_err(|e| AutostartError::Registry(e.to_string()))?;
        match key.delete_value(VALUE_NAME) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(AutostartError::Registry(e.to_string())),
        }
    }
}

/// 切换自启状态，返回切换后的状态（供菜单勾选回显）。
pub fn toggle() -> Result<bool> {
    let next = !is_enabled()?;
    set_enabled(next)?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_key_constants_are_stable() {
        assert!(RUN_SUBKEY.contains("CurrentVersion\\Run"));
        assert_eq!(VALUE_NAME, "DisplaySwitcher");
    }

    #[test]
    fn autostart_command_quotes_exe_path() {
        let cmd = autostart_command().expect("当前 exe 路径必须可读");
        assert!(cmd.starts_with('"') && cmd.ends_with('"'));
        assert!(cmd.contains("display-switcher"));
    }

    #[test]
    fn live_registry_autostart_lifecycle_roundtrip() {
        let original = is_enabled().expect("读取初始自启状态失败");
        // 测试启用自启
        set_enabled(true).expect("启用自启写入注册表必须成功");
        assert!(is_enabled().expect("查询自启状态失败"), "启用后必须为 true");
        // 测试关闭自启（验证 KEY_SET_VALUE 权限及值删除）
        set_enabled(false).expect("关闭自启删除注册表项必须成功");
        assert!(
            !is_enabled().expect("查询自启状态失败"),
            "关闭后必须为 false"
        );
        // 恢复初始状态
        set_enabled(original).expect("恢复原始自启状态失败");
    }
}

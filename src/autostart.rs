//! 开机自启（Task 6 实现读写；Task 5 先给占位让主循环编译通过）。

use thiserror::Error;

#[derive(Debug, Error)]
pub enum AutostartError {
    #[error("读写开机自启注册表失败：{0}")]
    Registry(String),
}

pub type Result<T> = std::result::Result<T, AutostartError>;

pub fn is_enabled() -> Result<bool> {
    Ok(false)
}

pub fn toggle() -> Result<bool> {
    Err(AutostartError::Registry("Task 6 未实现".to_string()))
}

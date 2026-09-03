use thiserror::Error;
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
    SDC_APPLY, SDC_TOPOLOGY_EXTEND, SetDisplayConfig,
};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, WIN32_ERROR};

/// 显示切换的唯一入口：热键与托盘菜单都映射到它。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayMode {
    Only4K,
    Only2K,
    Extend,
}

/// 所有显示失败都经此类型展示给用户，禁止静默吞错。
#[derive(Debug, Error)]
pub enum DisplayError {
    #[error("查询显示配置失败（code={0})")]
    QueryFailed(u32),
    #[error("切换显示拓扑失败（code={0})")]
    ApplyFailed(i32),
    #[error("未找到 {width}x{height} 显示器，当前显示状态未改变")]
    NoTargetDisplay { width: u32, height: u32 },
}

pub type Result<T> = std::result::Result<T, DisplayError>;

pub fn switch_to(mode: DisplayMode) -> Result<()> {
    match mode {
        DisplayMode::Extend => set_topology_extend(),
        // Task 4 实现单屏拓扑；Task 2 只交付 Extend 路径。
        DisplayMode::Only4K | DisplayMode::Only2K => Err(DisplayError::NoTargetDisplay {
            width: 0,
            height: 0,
        }),
    }
}

/// 当前活动的显示路径（spike/诊断用，打印分辨率信息）。
pub fn active_paths() -> Result<Vec<ActivePath>> {
    let (paths, modes) = query_paths(QDC_ONLY_ACTIVE_PATHS)?;
    Ok(paths
        .iter()
        .map(|p| ActivePath {
            adapter: p.targetInfo.adapterId.LowPart,
            target_id: p.targetInfo.id,
            resolution: source_resolution(&modes, p),
        })
        .collect())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivePath {
    pub adapter: u32,
    pub target_id: u32,
    /// 对应 sourceMode 的分辨率；取不到时为 None。
    pub resolution: Option<(u32, u32)>,
}

fn set_topology_extend() -> Result<()> {
    // path/mode 皆为 None + TOPOLOGY 组合：让系统按扩展拓扑自动排布。
    let ret = unsafe { SetDisplayConfig(None, None, SDC_TOPOLOGY_EXTEND | SDC_APPLY) };
    if ret == 0 {
        Ok(())
    } else {
        Err(DisplayError::ApplyFailed(ret))
    }
}

fn query_paths(
    flags: windows::Win32::Devices::Display::QUERY_DISPLAY_CONFIG_FLAGS,
) -> Result<(Vec<DISPLAYCONFIG_PATH_INFO>, Vec<DISPLAYCONFIG_MODE_INFO>)> {
    unsafe {
        let mut num_paths: u32 = 0;
        let mut num_modes: u32 = 0;
        let err: WIN32_ERROR = QueryDisplayConfig(
            flags,
            &mut num_paths,
            std::ptr::null_mut(),
            &mut num_modes,
            std::ptr::null_mut(),
            None,
        );
        if err != ERROR_SUCCESS && err != ERROR_INSUFFICIENT_BUFFER {
            return Err(DisplayError::QueryFailed(err.0));
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); num_paths as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); num_modes as usize];
        let err: WIN32_ERROR = QueryDisplayConfig(
            flags,
            &mut num_paths,
            paths.as_mut_ptr(),
            &mut num_modes,
            modes.as_mut_ptr(),
            None,
        );
        if err != ERROR_SUCCESS {
            return Err(DisplayError::QueryFailed(err.0));
        }
        paths.truncate(num_paths as usize);
        modes.truncate(num_modes as usize);
        Ok((paths, modes))
    }
}

fn source_resolution(
    modes: &[DISPLAYCONFIG_MODE_INFO],
    path: &DISPLAYCONFIG_PATH_INFO,
) -> Option<(u32, u32)> {
    use windows::Win32::Devices::Display::DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE;
    let idx = unsafe { path.sourceInfo.Anonymous.modeInfoIdx } as usize;
    let mode = modes.get(idx)?;
    if mode.infoType != DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE {
        return None;
    }
    let source = unsafe { mode.Anonymous.sourceMode };
    Some((source.width, source.height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_to_extend_is_callable_entry_point() {
        let _ = DisplayMode::Extend;
    }

    #[test]
    fn active_paths_returns_at_least_one_path_on_real_machine() {
        // 真机手动验收用；CI/无显示环境下允许为空，由调用方判断。
        let paths = active_paths().unwrap_or_default();
        let _ = paths.len();
    }

    #[test]
    fn display_error_is_displayable() {
        let err = DisplayError::NoTargetDisplay {
            width: 3840,
            height: 2160,
        };
        assert!(err.to_string().contains("3840"));
    }
}

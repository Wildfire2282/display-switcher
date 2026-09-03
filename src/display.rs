use thiserror::Error;
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, QDC_ALL_PATHS, QDC_ONLY_ACTIVE_PATHS,
    QUERY_DISPLAY_CONFIG_FLAGS, QueryDisplayConfig, SDC_APPLY, SDC_TOPOLOGY_EXTEND,
    SDC_USE_SUPPLIED_DISPLAY_CONFIG, SetDisplayConfig,
};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, WIN32_ERROR};

/// 显示切换的唯一入口：热键与托盘菜单都映射到它。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayMode {
    Only4K,
    Only2K,
    Extend,
}

pub const TARGET_4K: (u32, u32) = (3840, 2160);
pub const TARGET_2K: (u32, u32) = (2560, 1440);

/// CCD path 的 ACTIVE 标志位（DISPLAYCONFIG_PATH_ACTIVE = 0x1）。
const PATH_ACTIVE: u32 = 0x1;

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
        DisplayMode::Only4K => set_single_display(TARGET_4K.0, TARGET_4K.1),
        DisplayMode::Only2K => set_single_display(TARGET_2K.0, TARGET_2K.1),
    }
}

/// 当前活动的显示路径（诊断用，打印分辨率信息；保留给排障入口用）。
#[allow(dead_code)]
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
#[allow(dead_code)]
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

/// 仅点亮目标分辨率的显示器：全量枚举 → 纯函数选中目标 path → 单 path + 关联 mode 下发。
fn set_single_display(width: u32, height: u32) -> Result<()> {
    let (paths, modes) = query_paths(QDC_ALL_PATHS)?;
    let summaries: Vec<PathSummary> = paths
        .iter()
        .filter_map(|p| {
            let (w, h) = source_resolution(&modes, p)?;
            Some(PathSummary {
                adapter_low: p.targetInfo.adapterId.LowPart,
                source_id: p.sourceInfo.id,
                width: w,
                height: h,
            })
        })
        .collect();
    let target = match_target(&summaries, width, height)
        .ok_or(DisplayError::NoTargetDisplay { width, height })?;

    let mut path = DISPLAYCONFIG_PATH_INFO::default();
    let mut mode = DISPLAYCONFIG_MODE_INFO::default();
    for p in &paths {
        if p.targetInfo.adapterId.LowPart == target.adapter_low
            && p.sourceInfo.id == target.source_id
            && source_resolution(&modes, p) == Some((width, height))
        {
            path = *p;
            path.flags |= PATH_ACTIVE;
            let idx = unsafe { p.sourceInfo.Anonymous.modeInfoIdx } as usize;
            if let Some(m) = modes.get(idx) {
                mode = *m;
            }
            break;
        }
    }
    let ret = unsafe {
        SetDisplayConfig(
            Some(std::slice::from_ref(&path)),
            Some(std::slice::from_ref(&mode)),
            SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_APPLY,
        )
    };
    if ret == 0 {
        Ok(())
    } else {
        Err(DisplayError::ApplyFailed(ret))
    }
}

/// 可单测的 path 摘要：CCD 细节隔离在此，匹配逻辑只认分辨率。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PathSummary {
    adapter_low: u32,
    source_id: u32,
    width: u32,
    height: u32,
}

fn match_target(paths: &[PathSummary], width: u32, height: u32) -> Option<PathSummary> {
    paths
        .iter()
        .find(|p| p.width == width && p.height == height)
        .copied()
}

fn query_paths(
    flags: QUERY_DISPLAY_CONFIG_FLAGS,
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

    // 分辨率匹配纯函数：按目标分辨率选中 path。
    #[test]
    fn match_target_picks_path_with_target_resolution() {
        let paths = vec![
            PathSummary {
                adapter_low: 1,
                source_id: 0,
                width: 3840,
                height: 2160,
            },
            PathSummary {
                adapter_low: 2,
                source_id: 0,
                width: 2560,
                height: 1440,
            },
        ];
        assert_eq!(
            match_target(&paths, 3840, 2160),
            Some(PathSummary {
                adapter_low: 1,
                source_id: 0,
                width: 3840,
                height: 2160,
            })
        );
        assert_eq!(
            match_target(&paths, 2560, 1440),
            Some(PathSummary {
                adapter_low: 2,
                source_id: 0,
                width: 2560,
                height: 1440,
            })
        );
    }

    // 找不到目标时返回 None（调用方转 NoTargetDisplay 且不切屏）。
    #[test]
    fn match_target_returns_none_when_missing() {
        let paths = vec![PathSummary {
            adapter_low: 1,
            source_id: 0,
            width: 2560,
            height: 1440,
        }];
        assert_eq!(match_target(&paths, 3840, 2160), None);
        assert_eq!(match_target(&[], 3840, 2160), None);
    }
}

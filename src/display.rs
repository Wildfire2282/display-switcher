use thiserror::Error;
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, QDC_ALL_PATHS, QUERY_DISPLAY_CONFIG_FLAGS,
    QueryDisplayConfig, SDC_ALLOW_CHANGES, SDC_APPLY, SDC_SAVE_TO_DATABASE, SDC_TOPOLOGY_EXTEND,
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
    #[error("查询显示配置失败（code={0}，{1}）")]
    QueryFailed(u32, &'static str),
    #[error("切换显示拓扑失败（code={0}，{1}）")]
    ApplyFailed(i32, &'static str),
    #[error("未找到 {width}x{height} 显示器，当前显示状态未改变")]
    NoTargetDisplay { width: u32, height: u32 },
}

/// Win32 CCD 常见返回码的人话解释（SetDisplayConfig 返回码 / Query 的 WIN32_ERROR）。
fn describe_code(code: i64) -> &'static str {
    match code as u32 {
        0 => "成功",
        // ERROR_SUCCESS / ERROR_ACCESS_DENIED / ERROR_GEN_FAILURE / ERROR_BAD_CONFIGURATION
        5 => "拒绝访问（可能需要管理员权限或被显示驱动拦截）",
        31 => "设备故障（显示驱动报告通用失败）",
        122 => "缓冲区不足（内部重试应已覆盖，出现此码请反馈）",
        164 => "无可用显示路径（目标显示器不可达）",
        // ERROR_INVALID_PARAMETER / ERROR_NOT_SUPPORTED
        87 => "参数无效（拓扑不被当前驱动接受）",
        50 => "不支持的请求（驱动拒绝该拓扑组合）",
        _ => "未知错误",
    }
}

pub type Result<T> = std::result::Result<T, DisplayError>;

pub fn switch_to(mode: DisplayMode) -> Result<()> {
    match mode {
        DisplayMode::Extend => set_topology_extend(),
        DisplayMode::Only4K => set_single_display(TARGET_4K.0, TARGET_4K.1),
        DisplayMode::Only2K => set_single_display(TARGET_2K.0, TARGET_2K.1),
    }
}

fn set_topology_extend() -> Result<()> {
    // path/mode 皆为 None + TOPOLOGY 组合：让系统按扩展拓扑自动排布。
    let ret = unsafe { SetDisplayConfig(None, None, SDC_TOPOLOGY_EXTEND | SDC_APPLY) };
    if ret == 0 {
        Ok(())
    } else {
        Err(DisplayError::ApplyFailed(ret, describe_code(ret as i64)))
    }
}

/// 仅点亮目标分辨率的显示器。
///
/// 全量回写：取 QDC_ALL_PATHS 全量 path+mode，仅改各 path 的 ACTIVE 位后
/// 原样下发完整数组。必须全量——path 内的 modeInfoIdx 是全量 mode 数组
/// 下标，截断数组会导致下标悬空（此前的单 path 下发即因此失效）。
fn set_single_display(width: u32, height: u32) -> Result<()> {
    match apply_single_display(width, height) {
        Ok(()) => Ok(()),
        // 驱动拒绝直接单屏互切时 fallback：先回扩展拓扑，再切目标单屏。
        // 失败原因保留首次错误码，避免 fallback 覆盖真正的诊断信息。
        Err(DisplayError::ApplyFailed(ret, _)) if matches!(ret, 87 | 50) => {
            set_topology_extend()?;
            apply_single_display(width, height).map_err(|err| match err {
                DisplayError::ApplyFailed(_, _) => {
                    DisplayError::ApplyFailed(ret, describe_code(ret as i64))
                }
                other => other,
            })
        }
        Err(other) => Err(other),
    }
}

/// 枚举 → 选中目标 → 全量回写，一次单屏下发。
fn apply_single_display(width: u32, height: u32) -> Result<()> {
    let (mut paths, modes) = query_paths(QDC_ALL_PATHS)?;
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

    let mut found = false;
    for p in &mut paths {
        let is_target = p.targetInfo.adapterId.LowPart == target.adapter_low
            && p.sourceInfo.id == target.source_id
            && source_resolution(&modes, p) == Some((width, height));
        if is_target {
            p.flags |= PATH_ACTIVE;
            found = true;
        } else {
            p.flags &= !PATH_ACTIVE;
        }
    }
    if !found {
        return Err(DisplayError::NoTargetDisplay { width, height });
    }
    // 全量 mode 原样回写：source/target 时序完整，驱动才接受应用。
    // SAVE_TO_DATABASE 让单屏选择在注销/重启后保持，否则看起来“一切就丢”。
    // SAFETY: SetDisplayConfig 在 SUPPLIED 模式下同步读取切片，调用期间
    // paths/modes 由调用方拥有且不出借，返回后不再触碰。
    let ret = unsafe {
        SetDisplayConfig(
            Some(&paths),
            Some(&modes),
            SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | SDC_SAVE_TO_DATABASE | SDC_APPLY,
        )
    };
    if ret == 0 {
        Ok(())
    } else {
        Err(DisplayError::ApplyFailed(ret, describe_code(ret as i64)))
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
    // SAFETY: 两次调用模式是 QueryDisplayConfig 的文档化用法——首次传空指针取
    // 所需尺寸（期望返回 ERROR_INSUFFICIENT_BUFFER），按返回尺寸分配后再取数据。
    // 缓冲由 Vec 拥有，as_mut_ptr 在 truncate 前始终有效且长度匹配。
    let mut num_paths: u32 = 0;
    let mut num_modes: u32 = 0;
    let err: WIN32_ERROR = unsafe {
        QueryDisplayConfig(
            flags,
            &mut num_paths,
            std::ptr::null_mut(),
            &mut num_modes,
            std::ptr::null_mut(),
            None,
        )
    };
    if err != ERROR_SUCCESS && err != ERROR_INSUFFICIENT_BUFFER {
        return Err(DisplayError::QueryFailed(
            err.0,
            describe_code(err.0 as i64),
        ));
    }
    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); num_paths as usize];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); num_modes as usize];
    let err: WIN32_ERROR = unsafe {
        QueryDisplayConfig(
            flags,
            &mut num_paths,
            paths.as_mut_ptr(),
            &mut num_modes,
            modes.as_mut_ptr(),
            None,
        )
    };
    if err != ERROR_SUCCESS {
        return Err(DisplayError::QueryFailed(
            err.0,
            describe_code(err.0 as i64),
        ));
    }
    paths.truncate(num_paths as usize);
    modes.truncate(num_modes as usize);
    Ok((paths, modes))
}

fn source_resolution(
    modes: &[DISPLAYCONFIG_MODE_INFO],
    path: &DISPLAYCONFIG_PATH_INFO,
) -> Option<(u32, u32)> {
    use windows::Win32::Devices::Display::DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE;
    // SAFETY: modeInfoIdx 是 CCD 枚举写回的联合体字段；读取哪一侧由 infoType
    // 守卫——此处读 source 侧前已确认该 path 引用的 mode 存在，union 读取本身
    // 不触碰无效内存（最坏情况是读到非 source 布局，随后由 infoType 校验拦截）。
    let idx = unsafe { path.sourceInfo.Anonymous.modeInfoIdx } as usize;
    let mode = modes.get(idx)?;
    if mode.infoType != DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE {
        return None;
    }
    // SAFETY: 已确认 infoType == SOURCE，union 的 sourceMode 分支有效。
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
    fn display_error_describes_code() {
        let err = DisplayError::NoTargetDisplay {
            width: 3840,
            height: 2160,
        };
        assert!(err.to_string().contains("3840"));
        let err = DisplayError::ApplyFailed(87, describe_code(87));
        assert!(err.to_string().contains("87"));
        assert!(err.to_string().contains("参数无效"));
        assert!(describe_code(0) == "成功");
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

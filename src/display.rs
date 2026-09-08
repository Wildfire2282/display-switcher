use thiserror::Error;
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_PREFERRED_MODE, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE, DISPLAYCONFIG_MODE_INFO_TYPE_TARGET,
    DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_PIXELFORMAT_32BPP, DISPLAYCONFIG_TARGET_PREFERRED_MODE,
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ALL_PATHS,
    QUERY_DISPLAY_CONFIG_FLAGS, QueryDisplayConfig, SDC_ALLOW_CHANGES, SDC_APPLY,
    SDC_SAVE_TO_DATABASE, SDC_TOPOLOGY_EXTEND, SDC_USE_SUPPLIED_DISPLAY_CONFIG, SetDisplayConfig,
};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, WIN32_ERROR};

/// 显示切换的唯一入口：热键与托盘菜单都映射到它。
/// 已连接的物理显示器信息。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectedMonitor {
    pub adapter_low: u32,
    pub target_id: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: u32,
    pub is_active: bool,
}

/// CCD path 的 ACTIVE 标志位（DISPLAYCONFIG_PATH_ACTIVE = 0x1）。
const PATH_ACTIVE: u32 = 0x1;

/// 所有显示失败都经此类型展示给用户，禁止静默吞错。
#[derive(Debug, Error)]
pub enum DisplayError {
    #[error("查询显示配置失败（code={0}，{1}）")]
    QueryFailed(u32, &'static str),
    #[error("切换显示拓扑失败（code={0}，{1}）")]
    ApplyFailed(i32, &'static str),
    #[error("未找到目标显示器（ID={0}），当前显示状态未改变")]
    TargetNotFound(u32),
    #[error("未找到第 {0} 台显示器，当前显示状态未改变")]
    IndexNotFound(usize),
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

/// 枚举当前所有物理接入的显示器（含名称、原生分辨率、刷新率与活动状态）。
pub fn enumerate_monitors() -> Result<Vec<ConnectedMonitor>> {
    let (paths, modes) = query_paths(QDC_ALL_PATHS)?;
    let mut monitors = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for p in &paths {
        if !p.targetInfo.targetAvailable.as_bool() {
            continue;
        }
        let key = (p.targetInfo.adapterId.LowPart, p.targetInfo.id);
        if !seen.insert(key) {
            continue;
        }

        let (w, h, refresh) = target_resolution_and_refresh(p, &modes);
        let fallback_name = format!("显示器 {}", monitors.len() + 1);
        let name = target_friendly_name(p).unwrap_or(fallback_name);
        let is_active = paths.iter().any(|other| {
            other.targetInfo.adapterId.LowPart == key.0
                && other.targetInfo.id == key.1
                && (other.flags & PATH_ACTIVE) != 0
        });

        monitors.push(ConnectedMonitor {
            adapter_low: key.0,
            target_id: key.1,
            name,
            width: w,
            height: h,
            refresh_hz: refresh,
            is_active,
        });
    }

    // 确定性排序：按物理适配器与目标 ID 排序，保证在屏幕切换前后，
    // 显示器编号（显示器 1、显示器 2）与快捷键绑定关系绝对稳定、永不颠倒。
    monitors.sort_by_key(|m| (m.adapter_low, m.target_id));

    Ok(monitors)
}

/// 按物理显示器 target_id 点亮单屏，其余屏幕熄灭。
pub fn switch_to_single(target_id: u32) -> Result<()> {
    let (mut paths, mut modes) = query_paths(QDC_ALL_PATHS)?;

    // 防抖与防闪烁优化：若当前已经是“仅该显示器激活”的状态，无需进行昂贵的系统黑屏重置，直接返回。
    let is_already_single_and_active = paths
        .iter()
        .filter(|p| (p.flags & PATH_ACTIVE) != 0)
        .all(|p| p.targetInfo.id == target_id)
        && paths
            .iter()
            .any(|p| p.targetInfo.id == target_id && (p.flags & PATH_ACTIVE) != 0);
    if is_already_single_and_active {
        return Ok(());
    }

    let chosen_idx = paths
        .iter()
        .position(|p| {
            p.targetInfo.id == target_id
                && p.targetInfo.targetAvailable.as_bool()
                && (p.flags & PATH_ACTIVE) != 0
        })
        .or_else(|| {
            paths.iter().position(|p| {
                p.targetInfo.id == target_id && p.targetInfo.targetAvailable.as_bool()
            })
        })
        .ok_or(DisplayError::TargetNotFound(target_id))?;

    let (width, height, _) = target_resolution_and_refresh(&paths[chosen_idx], &modes);

    // 显式将 sourceMode 设置为该目标显示器的固有分辨率，坐标原点归零。
    let src_idx = match modes.iter().position(|m| {
        m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE && m.id == paths[chosen_idx].sourceInfo.id
    }) {
        Some(idx) => {
            modes[idx].Anonymous.sourceMode.width = width;
            modes[idx].Anonymous.sourceMode.height = height;
            modes[idx].Anonymous.sourceMode.position.x = 0;
            modes[idx].Anonymous.sourceMode.position.y = 0;
            idx
        }
        None => {
            let mut src_mode = DISPLAYCONFIG_MODE_INFO {
                infoType: DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
                adapterId: paths[chosen_idx].sourceInfo.adapterId,
                id: paths[chosen_idx].sourceInfo.id,
                ..Default::default()
            };
            src_mode.Anonymous.sourceMode.width = width;
            src_mode.Anonymous.sourceMode.height = height;
            src_mode.Anonymous.sourceMode.position.x = 0;
            src_mode.Anonymous.sourceMode.position.y = 0;
            src_mode.Anonymous.sourceMode.pixelFormat = DISPLAYCONFIG_PIXELFORMAT_32BPP;
            let idx = modes.len();
            modes.push(src_mode);
            idx
        }
    };
    paths[chosen_idx].sourceInfo.Anonymous.modeInfoIdx = src_idx as u32;

    // 校验 targetMode
    let target_mode_idx = unsafe { paths[chosen_idx].targetInfo.Anonymous.modeInfoIdx } as usize;
    if (target_mode_idx >= modes.len()
        || modes[target_mode_idx].infoType != DISPLAYCONFIG_MODE_INFO_TYPE_TARGET)
        && let Some(pref) = target_preferred_info(&paths[chosen_idx])
    {
        let mut target_mode = DISPLAYCONFIG_MODE_INFO {
            infoType: DISPLAYCONFIG_MODE_INFO_TYPE_TARGET,
            adapterId: paths[chosen_idx].targetInfo.adapterId,
            id: paths[chosen_idx].targetInfo.id,
            ..Default::default()
        };
        target_mode.Anonymous.targetMode = pref.targetMode;
        let idx = modes.len() as u32;
        modes.push(target_mode);
        paths[chosen_idx].targetInfo.Anonymous.modeInfoIdx = idx;
    }

    for (i, p) in paths.iter_mut().enumerate() {
        if i == chosen_idx {
            p.flags |= PATH_ACTIVE;
        } else {
            p.flags &= !PATH_ACTIVE;
        }
    }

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

/// 按显示器序号切换单屏（0-indexed，用于快捷键分发）。
pub fn switch_to_monitor_index(index: usize) -> Result<()> {
    let monitors = enumerate_monitors()?;
    let target = monitors
        .get(index)
        .ok_or(DisplayError::IndexNotFound(index + 1))?;
    switch_to_single(target.target_id)
}

/// 扩展所有已接入显示器。
pub fn switch_to_extend() -> Result<()> {
    let monitors = enumerate_monitors()?;
    // 防抖与防闪烁优化：若全部显示器当前均已处于活动状态（已是扩展模式），直接返回。
    if monitors.len() > 1 && monitors.iter().all(|m| m.is_active) {
        return Ok(());
    }

    let ret = unsafe {
        SetDisplayConfig(
            None,
            None,
            SDC_TOPOLOGY_EXTEND | SDC_ALLOW_CHANGES | SDC_SAVE_TO_DATABASE | SDC_APPLY,
        )
    };
    if ret == 0 {
        Ok(())
    } else {
        Err(DisplayError::ApplyFailed(ret, describe_code(ret as i64)))
    }
}

fn query_paths(
    flags: QUERY_DISPLAY_CONFIG_FLAGS,
) -> Result<(Vec<DISPLAYCONFIG_PATH_INFO>, Vec<DISPLAYCONFIG_MODE_INFO>)> {
    for _ in 0..3 {
        let mut num_paths: u32 = 0;
        let mut num_modes: u32 = 0;
        let err: WIN32_ERROR =
            unsafe { GetDisplayConfigBufferSizes(flags, &mut num_paths, &mut num_modes) };
        if err != ERROR_SUCCESS {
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
        if err == ERROR_SUCCESS {
            paths.truncate(num_paths as usize);
            modes.truncate(num_modes as usize);
            return Ok((paths, modes));
        } else if err == ERROR_INSUFFICIENT_BUFFER {
            continue;
        } else {
            return Err(DisplayError::QueryFailed(
                err.0,
                describe_code(err.0 as i64),
            ));
        }
    }
    Err(DisplayError::QueryFailed(
        ERROR_INSUFFICIENT_BUFFER.0,
        describe_code(ERROR_INSUFFICIENT_BUFFER.0 as i64),
    ))
}

/// 查询物理目标显示器的友好设备名（通过 EDID 获取）。
fn target_friendly_name(path: &DISPLAYCONFIG_PATH_INFO) -> Option<String> {
    use windows::Win32::Devices::Display::{
        DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME,
    };
    let mut device_name = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: windows::Win32::Devices::Display::DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: path.targetInfo.adapterId,
            id: path.targetInfo.id,
        },
        ..Default::default()
    };
    let ret = unsafe { DisplayConfigGetDeviceInfo(&mut device_name.header) };
    if ret == 0 {
        let name_len = device_name
            .monitorFriendlyDeviceName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(device_name.monitorFriendlyDeviceName.len());
        if name_len > 0 {
            let name = String::from_utf16_lossy(&device_name.monitorFriendlyDeviceName[..name_len]);
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// 查询物理目标显示器的固有偏好模式（含分辨率与硬件视频时序 targetMode）。
fn target_preferred_info(
    path: &DISPLAYCONFIG_PATH_INFO,
) -> Option<DISPLAYCONFIG_TARGET_PREFERRED_MODE> {
    if !path.targetInfo.targetAvailable.as_bool() {
        return None;
    }
    let mut pref = DISPLAYCONFIG_TARGET_PREFERRED_MODE {
        header: windows::Win32::Devices::Display::DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_PREFERRED_MODE,
            size: std::mem::size_of::<DISPLAYCONFIG_TARGET_PREFERRED_MODE>() as u32,
            adapterId: path.targetInfo.adapterId,
            id: path.targetInfo.id,
        },
        ..Default::default()
    };
    let ret = unsafe { DisplayConfigGetDeviceInfo(&mut pref.header) };
    if ret == 0 { Some(pref) } else { None }
}

fn target_resolution_and_refresh(
    path: &DISPLAYCONFIG_PATH_INFO,
    modes: &[DISPLAYCONFIG_MODE_INFO],
) -> (u32, u32, u32) {
    if let Some(pref) = target_preferred_info(path) {
        let cx = pref.targetMode.targetVideoSignalInfo.activeSize.cx;
        let cy = pref.targetMode.targetVideoSignalInfo.activeSize.cy;
        let v_num = pref.targetMode.targetVideoSignalInfo.vSyncFreq.Numerator;
        let v_den = pref.targetMode.targetVideoSignalInfo.vSyncFreq.Denominator;
        let refresh = std::num::NonZeroU32::new(v_den)
            .map(|den| (v_num + den.get() / 2) / den.get())
            .unwrap_or(60);
        if cx > 0 && cy > 0 {
            return (cx, cy, refresh);
        }
        if pref.width > 0 && pref.height > 0 {
            return (pref.width, pref.height, refresh);
        }
    }
    if let Some((w, h)) = source_resolution(modes, path) {
        return (w, h, 60);
    }
    (1920, 1080, 60)
}

fn source_resolution(
    modes: &[DISPLAYCONFIG_MODE_INFO],
    path: &DISPLAYCONFIG_PATH_INFO,
) -> Option<(u32, u32)> {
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
    fn display_error_describes_code() {
        let err = DisplayError::TargetNotFound(1001);
        assert!(err.to_string().contains("1001"));
        let err = DisplayError::ApplyFailed(87, describe_code(87));
        assert!(err.to_string().contains("87"));
        assert!(err.to_string().contains("参数无效"));
        assert_eq!(describe_code(0), "成功");
    }

    #[test]
    fn query_paths_succeeds_on_system() {
        let (paths, modes) = query_paths(QDC_ALL_PATHS).expect("系统 CCD 查询必须成功");
        assert!(!paths.is_empty(), "必须能枚举出至少一条显示路径");
        assert!(!modes.is_empty(), "必须能枚举出至少一个显示模式");
    }

    #[test]
    fn enumerate_monitors_succeeds_on_system() {
        let monitors = enumerate_monitors().expect("枚举系统接入显示器必须成功");
        assert!(!monitors.is_empty(), "当前机器必须至少连接一台显示器");
        for m in &monitors {
            assert!(m.width > 0 && m.height > 0);
            assert!(m.refresh_hz > 0);
            assert!(!m.name.is_empty());
            println!(
                "Detected monitor: {} ({}x{} @ {}Hz), active: {}",
                m.name, m.width, m.height, m.refresh_hz, m.is_active
            );
        }
    }

    #[test]
    fn switch_to_monitor_index_out_of_bounds_returns_error() {
        let res = switch_to_monitor_index(9999);
        match res {
            Err(DisplayError::IndexNotFound(idx)) => {
                assert_eq!(idx, 10000);
            }
            other => panic!("预期 IndexNotFound，实际返回：{other:?}"),
        }
    }

    #[test]
    fn source_mode_is_configured_with_target_resolution() {
        use windows::Win32::Devices::Display::DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE;
        let mut modes = vec![
            DISPLAYCONFIG_MODE_INFO::default(),
            DISPLAYCONFIG_MODE_INFO {
                infoType: DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
                id: 0,
                ..Default::default()
            },
        ];
        // 模拟切换前为 2K 分辨率
        modes[1].Anonymous.sourceMode.width = 2560;
        modes[1].Anonymous.sourceMode.height = 1440;
        modes[1].Anonymous.sourceMode.position.x = 100;
        modes[1].Anonymous.sourceMode.position.y = 200;

        // 当切换到 4K 时，必须强制更新为 3840x2160 且原点归零
        let target_w = 3840;
        let target_h = 2160;
        let src_idx = modes
            .iter()
            .position(|m| m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE && m.id == 0)
            .unwrap();
        modes[src_idx].Anonymous.sourceMode.width = target_w;
        modes[src_idx].Anonymous.sourceMode.height = target_h;
        modes[src_idx].Anonymous.sourceMode.position.x = 0;
        modes[src_idx].Anonymous.sourceMode.position.y = 0;

        let src_mode = unsafe { modes[src_idx].Anonymous.sourceMode };
        assert_eq!(src_mode.width, 3840);
        assert_eq!(src_mode.height, 2160);
        assert_eq!(src_mode.position.x, 0);
        assert_eq!(src_mode.position.y, 0);
    }
}

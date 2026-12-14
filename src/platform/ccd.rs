//! CCD implementation of [`DisplayBackend`]: every Win32 display call.
//!
//! `QueryDisplayConfig` / `SetDisplayConfig` / `DisplayConfigGetDeviceInfo`
//! live here and nowhere else; `domain` stays pure over [`PathRecord`].
//! `switch_to_single` manipulates the queried path/mode buffers directly
//! (pinning the chosen source to the target's native resolution), while
//! extend/duplicate are topology-only `SetDisplayConfig` calls guarded by
//! the pure no-op checks in `domain`.

use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_PREFERRED_MODE, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE, DISPLAYCONFIG_MODE_INFO_TYPE_TARGET,
    DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_PIXELFORMAT_32BPP, DISPLAYCONFIG_TARGET_PREFERRED_MODE,
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ALL_PATHS,
    QUERY_DISPLAY_CONFIG_FLAGS, QueryDisplayConfig, SDC_ALLOW_CHANGES, SDC_APPLY,
    SDC_SAVE_TO_DATABASE, SDC_TOPOLOGY_CLONE, SDC_TOPOLOGY_EXTEND, SDC_USE_SUPPLIED_DISPLAY_CONFIG,
    SetDisplayConfig,
};
use windows::Win32::Foundation::{
    ERROR_GEN_FAILURE, ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_PARAMETER, ERROR_SUCCESS,
    WIN32_ERROR,
};

use crate::domain::{
    ConnectedMonitor, DisplayBackend, DisplayError, MonitorKey, PathRecord, Topology, derive,
    extend_already_live, topology_of,
};

/// `DISPLAYCONFIG_PATH_ACTIVE` flag on a CCD path.
const PATH_ACTIVE: u32 = 0x1;

/// Production [`DisplayBackend`] over the Win32 CCD APIs. Stateless: every
/// method re-queries the driver, so the backend can never go stale.
#[derive(Clone, Copy, Debug, Default)]
pub struct CcdBackend;

/// The key a CCD path's target info identifies.
fn monitor_key(path: &DISPLAYCONFIG_PATH_INFO) -> MonitorKey {
    MonitorKey::new(path.targetInfo.adapterId.LowPart, path.targetInfo.id)
}

/// Reduce one Win32 path to the neutral record `domain` derives from. The
/// friendly name is resolved by the caller (only `snapshot` pays for EDID
/// lookups; the no-op checks pass `None`).
fn record(path: &DISPLAYCONFIG_PATH_INFO, friendly_name: Option<String>) -> PathRecord {
    PathRecord {
        key: monitor_key(path),
        source: (
            path.sourceInfo.adapterId.LowPart,
            path.sourceInfo.adapterId.HighPart,
            path.sourceInfo.id,
        ),
        target_available: path.targetInfo.targetAvailable.as_bool(),
        active: (path.flags & PATH_ACTIVE) != 0,
        friendly_name,
    }
}

/// [`DisplayError::ApplyFailed`] for a locally-detected bad mode index (no
/// driver round-trip happened, so the code names the violated contract).
fn invalid_index() -> DisplayError {
    DisplayError::ApplyFailed {
        code: ERROR_INVALID_PARAMETER.0 as i32,
    }
}

impl DisplayBackend for CcdBackend {
    fn snapshot(&mut self) -> Result<(Vec<ConnectedMonitor>, Topology), DisplayError> {
        let (paths, _) = query_paths(QDC_ALL_PATHS)?;
        let records: Vec<PathRecord> = paths
            .iter()
            .map(|p| record(p, target_friendly_name(p)))
            .collect();
        Ok(derive(&records))
    }

    fn switch_to_single(&mut self, target: MonitorKey) -> Result<(), DisplayError> {
        let (mut paths, mut modes) = query_paths(QDC_ALL_PATHS)?;

        let key_matches = |p: &DISPLAYCONFIG_PATH_INFO| monitor_key(p) == target;
        let already_single = paths
            .iter()
            .filter(|p| (p.flags & PATH_ACTIVE) != 0)
            .all(key_matches)
            && paths
                .iter()
                .any(|p| key_matches(p) && (p.flags & PATH_ACTIVE) != 0);
        if already_single {
            return Ok(());
        }

        let chosen_idx = paths
            .iter()
            .position(|p| {
                key_matches(p)
                    && p.targetInfo.targetAvailable.as_bool()
                    && (p.flags & PATH_ACTIVE) != 0
            })
            .or_else(|| {
                paths
                    .iter()
                    .position(|p| key_matches(p) && p.targetInfo.targetAvailable.as_bool())
            })
            .ok_or(DisplayError::TargetNotFound {
                adapter_low: target.adapter_low,
                target_id: target.target_id,
            })?;
        // Pin the source mode to the target's native resolution at origin (0,0)
        // when one is known. Unknown resolution keeps the existing source mode
        // instead of inventing a fabricated one.
        let source_adapter = paths[chosen_idx].sourceInfo.adapterId;
        let source_id = paths[chosen_idx].sourceInfo.id;
        if let Some((width, height)) = target_resolution(&paths[chosen_idx], &modes) {
            let src_idx = match modes.iter().position(|m| {
                m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE
                    && m.adapterId == source_adapter
                    && m.id == source_id
            }) {
                Some(idx) => {
                    // `infoType` was just checked to be SOURCE, so the mode slot
                    // holds `sourceMode`; the index is in bounds by construction.
                    modes[idx].Anonymous.sourceMode.width = width;
                    modes[idx].Anonymous.sourceMode.height = height;
                    modes[idx].Anonymous.sourceMode.position.x = 0;
                    modes[idx].Anonymous.sourceMode.position.y = 0;
                    idx
                }
                None => {
                    let mut src_mode = DISPLAYCONFIG_MODE_INFO {
                        infoType: DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
                        adapterId: source_adapter,
                        id: source_id,
                        ..Default::default()
                    };
                    // `infoType` is SOURCE, so the mode slot holds `sourceMode`.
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
            // `modeInfoIdx` is a plain u32 slot with no aliasing. Counts come from
            // the same query, so truncation is impossible in practice; a failure
            // surfaces as `ApplyFailed` instead of a silently wrapped topology.
            paths[chosen_idx].sourceInfo.Anonymous.modeInfoIdx =
                u32::try_from(src_idx).map_err(|_| invalid_index())?;
        }

        // Repair a dangling target-mode index from the preferred EDID mode.
        let target_adapter = paths[chosen_idx].targetInfo.adapterId;
        let target_id = paths[chosen_idx].targetInfo.id;
        // SAFETY: reads the mode-index slot the CCD API maintains.
        let target_mode_idx =
            unsafe { paths[chosen_idx].targetInfo.Anonymous.modeInfoIdx } as usize;
        let target_mode_valid = modes.get(target_mode_idx).is_some_and(|m| {
            m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_TARGET
                && m.adapterId == target_adapter
                && m.id == target_id
        });
        if !target_mode_valid && let Some(pref) = target_preferred_info(&paths[chosen_idx]) {
            let mut target_mode = DISPLAYCONFIG_MODE_INFO {
                infoType: DISPLAYCONFIG_MODE_INFO_TYPE_TARGET,
                adapterId: target_adapter,
                id: target_id,
                ..Default::default()
            };
            // `infoType` is TARGET, so the mode slot holds `targetMode`.
            target_mode.Anonymous.targetMode = pref.targetMode;
            let idx = u32::try_from(modes.len()).map_err(|_| invalid_index())?;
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

        // SAFETY: `paths`/`modes` come straight from `QueryDisplayConfig` with
        // valid indices; flags permit changes and persist them to the database.
        let ret = unsafe {
            SetDisplayConfig(
                Some(&paths),
                Some(&modes),
                SDC_USE_SUPPLIED_DISPLAY_CONFIG
                    | SDC_ALLOW_CHANGES
                    | SDC_SAVE_TO_DATABASE
                    | SDC_APPLY,
            )
        };
        if ret == 0 {
            Ok(())
        } else {
            Err(DisplayError::ApplyFailed { code: ret })
        }
    }

    fn switch_to_extend(&mut self) -> Result<(), DisplayError> {
        let (paths, _) = query_paths(QDC_ALL_PATHS)?;
        let records: Vec<PathRecord> = paths.iter().map(|p| record(p, None)).collect();
        if extend_already_live(&records) {
            return Ok(());
        }

        // SAFETY: topology-only call with no path/mode buffers; flags request a
        // persistent extend across all connected targets.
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
            Err(DisplayError::ApplyFailed { code: ret })
        }
    }

    fn switch_to_duplicate(&mut self) -> Result<(), DisplayError> {
        let (paths, _) = query_paths(QDC_ALL_PATHS)?;
        let records: Vec<PathRecord> = paths.iter().map(|p| record(p, None)).collect();
        match topology_of(&records) {
            Topology::Duplicate | Topology::Single => Ok(()),
            Topology::Extend => {
                // SAFETY: topology-only call with no path/mode buffers; flags
                // request a persistent clone across all connected targets.
                let ret = unsafe {
                    SetDisplayConfig(
                        None,
                        None,
                        SDC_TOPOLOGY_CLONE | SDC_ALLOW_CHANGES | SDC_SAVE_TO_DATABASE | SDC_APPLY,
                    )
                };
                if ret == 0 {
                    Ok(())
                } else {
                    Err(DisplayError::ApplyFailed { code: ret })
                }
            }
        }
    }
}

fn query_paths(
    flags: QUERY_DISPLAY_CONFIG_FLAGS,
) -> Result<(Vec<DISPLAYCONFIG_PATH_INFO>, Vec<DISPLAYCONFIG_MODE_INFO>), DisplayError> {
    for _ in 0..3 {
        let mut num_paths: u32 = 0;
        let mut num_modes: u32 = 0;
        // SAFETY: out-params point at stack locals; no buffers shared yet.
        let err: WIN32_ERROR =
            unsafe { GetDisplayConfigBufferSizes(flags, &mut num_paths, &mut num_modes) };
        if err != ERROR_SUCCESS {
            return Err(DisplayError::QueryFailed { code: err.0 });
        }
        // Driver-reported counts size heap buffers directly: cap absurd values
        // so a lying driver cannot OOM the resident process (real topologies
        // stay two orders of magnitude below this).
        const MAX_CCD_ENTRIES: u32 = 1024;
        if num_paths > MAX_CCD_ENTRIES || num_modes > MAX_CCD_ENTRIES {
            return Err(DisplayError::QueryFailed {
                code: ERROR_GEN_FAILURE.0,
            });
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); num_paths as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); num_modes as usize];
        // SAFETY: length pairs match the sized buffers; `None` requests no
        // extended callback info.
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
            return Err(DisplayError::QueryFailed { code: err.0 });
        }
    }
    Err(DisplayError::QueryFailed {
        code: ERROR_INSUFFICIENT_BUFFER.0,
    })
}

/// Friendly EDID device name for a CCD target, if the driver reports one.
fn target_friendly_name(path: &DISPLAYCONFIG_PATH_INFO) -> Option<String> {
    use windows::Win32::Devices::Display::{
        DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME,
    };

    if !path.targetInfo.targetAvailable.as_bool() {
        return None;
    }
    let mut name = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: windows::Win32::Devices::Display::DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: path.targetInfo.adapterId,
            id: path.targetInfo.id,
        },
        ..Default::default()
    };
    // SAFETY: header carries the struct size and target ids; the buffer is a
    // stack-owned device-info struct with no aliasing.
    let ret = unsafe { DisplayConfigGetDeviceInfo(&mut name.header) };
    if ret != 0 {
        return None;
    }
    // The driver writes a NUL-terminated UTF-16 friendly name into the fixed
    // buffer; bound the scan to the buffer length.
    let wide = name.monitorFriendlyDeviceName;
    let len = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    String::from_utf16(&wide[..len])
        .ok()
        .filter(|s| !s.is_empty())
}

/// Preferred EDID mode (resolution plus hardware video timing), if reported.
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
    // SAFETY: same device-info contract as `target_friendly_name`.
    let ret = unsafe { DisplayConfigGetDeviceInfo(&mut pref.header) };
    if ret == 0 { Some(pref) } else { None }
}

/// Native resolution of a target: preferred EDID mode first, then the
/// active source mode. None when the driver reports neither — callers
/// must not invent a resolution in that case.
fn target_resolution(
    path: &DISPLAYCONFIG_PATH_INFO,
    modes: &[DISPLAYCONFIG_MODE_INFO],
) -> Option<(u32, u32)> {
    if let Some(pref) = target_preferred_info(path) {
        let cx = pref.targetMode.targetVideoSignalInfo.activeSize.cx;
        let cy = pref.targetMode.targetVideoSignalInfo.activeSize.cy;
        if cx > 0 && cy > 0 {
            return Some((cx, cy));
        }
        if pref.width > 0 && pref.height > 0 {
            return Some((pref.width, pref.height));
        }
    }
    source_resolution(modes, path).filter(|&(w, h)| w > 0 && h > 0)
}

fn source_resolution(
    modes: &[DISPLAYCONFIG_MODE_INFO],
    path: &DISPLAYCONFIG_PATH_INFO,
) -> Option<(u32, u32)> {
    // SAFETY: reads the mode-index slot the CCD API maintains; the lookup is
    // bounds-checked via `get`.
    let idx = unsafe { path.sourceInfo.Anonymous.modeInfoIdx } as usize;
    let mode = modes.get(idx)?;
    if mode.infoType != DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE
        || mode.adapterId != path.sourceInfo.adapterId
        || mode.id != path.sourceInfo.id
    {
        return None;
    }
    // SAFETY: `infoType` was just checked to be SOURCE, so the slot holds a
    // valid `sourceMode`.
    let source = unsafe { mode.Anonymous.sourceMode };
    Some((source.width, source.height))
}

#[cfg(test)]
mod tests;

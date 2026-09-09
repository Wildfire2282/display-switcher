//! Monitor topology over Win32 CCD: enumerate, single-out, duplicate, extend.
//!
//! Pure business logic: no dialogs, no tray handles. Callers surface
//! [`DisplayError`] through `platform::dialog`.

use thiserror::Error;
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

/// A physically connected monitor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectedMonitor {
    /// Low 32 bits of the adapter LUID; pairs with `target_id` as the stable key.
    pub adapter_low: u32,
    /// CCD target id; pairs with `adapter_low` as the stable key (see SPEC).
    pub target_id: u32,
    /// Friendly name from EDID, or a positional fallback.
    pub name: String,
    /// Preferred (native) resolution and refresh rate.
    pub width: u32,
    /// Preferred (native) resolution and refresh rate.
    pub height: u32,
    /// Preferred refresh rate in Hz.
    pub refresh_hz: u32,
    /// Whether this target currently receives a signal.
    pub is_active: bool,
}

/// `DISPLAYCONFIG_PATH_ACTIVE` flag on a CCD path.
const PATH_ACTIVE: u32 = 0x1;

/// Every display failure surfaces through this type; nothing is swallowed.
#[derive(Debug, Error)]
pub enum DisplayError {
    /// `QueryDisplayConfig` / buffer sizing failed.
    #[error("failed to query display configuration (code={0}, {1})")]
    QueryFailed(u32, &'static str),
    /// `SetDisplayConfig` rejected the topology.
    #[error("failed to apply display topology (code={0}, {1})")]
    ApplyFailed(i32, &'static str),
    /// No connected target carries this `(adapter, target)` key; current state untouched.
    #[error("target monitor not found (adapter={0}, ID={1}); display state unchanged")]
    TargetNotFound(u32, u32),
    /// No monitor at this hotkey slot; current state is untouched.
    #[error("monitor #{0} not found; display state unchanged")]
    IndexNotFound(usize),
}

/// Live desktop topology: exactly one of these is on screen.
///
/// `Single` lights one target; `Duplicate` clones one source onto every lit
/// target; `Extend` spans distinct sources. The menu checks exactly one mode
/// item from this value (scheme §5.1 exclusive group).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Topology {
    /// One monitor lit, the rest dark.
    Single,
    /// Same image on every lit monitor (`SDC_TOPOLOGY_CLONE`).
    Duplicate,
    /// Desktop spanned across monitors.
    Extend,
}

/// Human-readable meaning of common CCD / Win32 return codes. Takes `i32` so
/// `SetDisplayConfig` results need no cast; `WIN32_ERROR` callers narrow with
/// `as i32` (Win32 codes are < 2^31 by contract).
fn describe_code(code: i32) -> &'static str {
    match code {
        0 => "success",
        // ERROR_SUCCESS / ERROR_ACCESS_DENIED / ERROR_GEN_FAILURE / ERROR_BAD_CONFIGURATION
        5 => "access denied (may need admin rights or the driver blocked it)",
        31 => "device failure (generic driver error)",
        122 => "buffer too small (internal retry should cover this; please report)",
        164 => "no usable display path (target unreachable)",
        // ERROR_INVALID_PARAMETER / ERROR_NOT_SUPPORTED
        87 => "invalid parameter (topology rejected by the driver)",
        50 => "request not supported (driver refused this topology)",
        _ => "unknown error",
    }
}

/// [`DisplayError::ApplyFailed`] for a locally-detected bad mode index (no
/// driver round-trip happened, so the code names the violated contract).
fn invalid_index() -> DisplayError {
    DisplayError::ApplyFailed(
        ERROR_INVALID_PARAMETER.0 as i32,
        describe_code(ERROR_INVALID_PARAMETER.0 as i32),
    )
}

/// Enumerate every physically connected monitor, sorted by stable key.
///
/// Sorting by `(adapter_low, target_id)` keeps monitor slots and hotkey
/// bindings stable across re-enumeration (see SPEC for the hardware-id note).
///
/// # Errors
///
/// Returns [`DisplayError::QueryFailed`] when the CCD query fails.
pub fn enumerate_monitors() -> Result<Vec<ConnectedMonitor>, DisplayError> {
    let (paths, modes) = query_paths(QDC_ALL_PATHS)?;
    // `paths.len()` is known: pre-size instead of regrowing per refresh.
    let mut monitors = Vec::with_capacity(paths.len());
    let mut seen = std::collections::HashSet::with_capacity(paths.len());

    for p in &paths {
        if !p.targetInfo.targetAvailable.as_bool() {
            continue;
        }
        let key = (p.targetInfo.adapterId.LowPart, p.targetInfo.id);
        if !seen.insert(key) {
            continue;
        }

        let (w, h, refresh) = target_resolution_and_refresh(p, &modes);
        // Lazily allocated: EDID usually names the monitor, so most refreshes
        // must not pay for a fallback string per path.
        let name =
            target_friendly_name(p).unwrap_or_else(|| format!("Monitor {}", monitors.len() + 1));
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

    monitors.sort_by_key(|m| (m.adapter_low, m.target_id));

    Ok(monitors)
}

/// Light up only the `(adapter, target)` key; every other target goes dark.
///
/// No-op when that target is already the sole active one (avoids a
/// full modeset flash). Both parts match: two adapters may report the same
/// target id.
///
/// # Errors
///
/// Returns [`DisplayError::TargetNotFound`] for unknown keys and
/// [`DisplayError::ApplyFailed`] when the driver rejects the topology.
pub fn switch_to_single(adapter_low: u32, target_id: u32) -> Result<(), DisplayError> {
    let (mut paths, mut modes) = query_paths(QDC_ALL_PATHS)?;

    let key_matches = |p: &DISPLAYCONFIG_PATH_INFO| {
        p.targetInfo.adapterId.LowPart == adapter_low && p.targetInfo.id == target_id
    };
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
            key_matches(p) && p.targetInfo.targetAvailable.as_bool() && (p.flags & PATH_ACTIVE) != 0
        })
        .or_else(|| {
            paths
                .iter()
                .position(|p| key_matches(p) && p.targetInfo.targetAvailable.as_bool())
        })
        .ok_or(DisplayError::TargetNotFound(adapter_low, target_id))?;
    let (width, height, _) = target_resolution_and_refresh(&paths[chosen_idx], &modes);

    // Pin the source mode to the target's native resolution at origin (0,0).
    let src_idx = match modes.iter().position(|m| {
        m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE && m.id == paths[chosen_idx].sourceInfo.id
    }) {
        Some(idx) => {
            // `infoType` was just checked to be SOURCE, so the mode slot holds
            // `sourceMode`; the index is in bounds by construction.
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
    // `modeInfoIdx` is a plain u32 slot with no aliasing. Counts come from the
    // same query, so truncation is impossible in practice; a failure surfaces
    // as `ApplyFailed` (the driver rejects the out-of-range index) instead of
    // a silently wrapped topology.
    paths[chosen_idx].sourceInfo.Anonymous.modeInfoIdx =
        u32::try_from(src_idx).map_err(|_| invalid_index())?;

    // Repair a dangling target-mode index from the preferred EDID mode.
    // SAFETY: reads the mode-index slot the CCD API maintains.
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
            SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | SDC_SAVE_TO_DATABASE | SDC_APPLY,
        )
    };
    if ret == 0 {
        Ok(())
    } else {
        Err(DisplayError::ApplyFailed(ret, describe_code(ret)))
    }
}

/// Switch to the monitor at hotkey slot `index` (0-based).
///
/// # Errors
///
/// Returns [`DisplayError::IndexNotFound`] past the end of the list.
pub fn switch_to_monitor_index(index: usize) -> Result<(), DisplayError> {
    let monitors = enumerate_monitors()?;
    let target = monitors
        .get(index)
        .ok_or(DisplayError::IndexNotFound(index.saturating_add(1)))?;
    switch_to_single(target.adapter_low, target.target_id)
}

/// Extend the desktop across every connected monitor.
///
/// No-op when everything is already active (avoids a modeset flash).
///
/// # Errors
///
/// Returns [`DisplayError::ApplyFailed`] when the driver rejects the topology.
pub fn switch_to_extend() -> Result<(), DisplayError> {
    let monitors = enumerate_monitors()?;
    if monitors.len() > 1 && monitors.iter().all(|m| m.is_active) {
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
        Err(DisplayError::ApplyFailed(ret, describe_code(ret)))
    }
}

/// Read the live topology: one lit target is `Single`; several lit targets
/// sharing one source are `Duplicate` (clone); distinct sources are `Extend`.
///
/// # Errors
///
/// Returns [`DisplayError::QueryFailed`] when the CCD query fails.
pub fn current_topology() -> Result<Topology, DisplayError> {
    let (paths, _) = query_paths(QDC_ALL_PATHS)?;
    let mut active = 0u32;
    let mut sources = std::collections::BTreeSet::new();
    for path in &paths {
        if (path.flags & PATH_ACTIVE) == 0 {
            continue;
        }
        active += 1;
        sources.insert((
            path.sourceInfo.adapterId.LowPart,
            path.sourceInfo.adapterId.HighPart,
            path.sourceInfo.id,
        ));
    }
    Ok(match active {
        0 | 1 => Topology::Single,
        _ if sources.len() <= 1 => Topology::Duplicate,
        _ => Topology::Extend,
    })
}

/// Clone one image onto every connected monitor.
///
/// No-op when already cloning, or on a single lit target (nothing to clone
/// onto, so no modeset flash). Callers re-read [`current_topology`] after.
///
/// # Errors
///
/// Returns [`DisplayError::ApplyFailed`] when the driver rejects the topology.
pub fn switch_to_duplicate() -> Result<(), DisplayError> {
    match current_topology()? {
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
                Err(DisplayError::ApplyFailed(ret, describe_code(ret)))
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
            return Err(DisplayError::QueryFailed(
                err.0,
                describe_code(err.0 as i32),
            ));
        }
        // Driver-reported counts size heap buffers directly: cap absurd values
        // so a lying driver cannot OOM the resident process (real topologies
        // stay two orders of magnitude below this).
        const MAX_CCD_ENTRIES: u32 = 1024;
        if num_paths > MAX_CCD_ENTRIES || num_modes > MAX_CCD_ENTRIES {
            return Err(DisplayError::QueryFailed(
                ERROR_GEN_FAILURE.0,
                describe_code(ERROR_GEN_FAILURE.0 as i32),
            ));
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
            return Err(DisplayError::QueryFailed(
                err.0,
                describe_code(err.0 as i32),
            ));
        }
    }
    Err(DisplayError::QueryFailed(
        ERROR_INSUFFICIENT_BUFFER.0,
        describe_code(ERROR_INSUFFICIENT_BUFFER.0 as i32),
    ))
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
            .map(|den| {
                // `u64` math cannot overflow on `u32` driver inputs; the clamp
                // keeps the `refresh_hz > 0` invariant (a zero numerator means
                // "unknown", reported as 1 Hz, never 0).
                let q = (u64::from(v_num) + u64::from(den.get()) / 2) / u64::from(den.get());
                u32::try_from(q.clamp(1, u64::from(u32::MAX))).unwrap_or(u32::MAX)
            })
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
    // SAFETY: reads the mode-index slot the CCD API maintains; the lookup is
    // bounds-checked via `get`.
    let idx = unsafe { path.sourceInfo.Anonymous.modeInfoIdx } as usize;
    let mode = modes.get(idx)?;
    if mode.infoType != DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE {
        return None;
    }
    // SAFETY: `infoType` was just checked to be SOURCE, so the slot holds a
    // valid `sourceMode`.
    let source = unsafe { mode.Anonymous.sourceMode };
    Some((source.width, source.height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_error_carries_id_and_code() {
        let err = DisplayError::TargetNotFound(1, 1001);
        assert!(err.to_string().contains("1001"));
        assert!(err.to_string().contains("adapter=1"));
        let err = DisplayError::ApplyFailed(87, describe_code(87));
        assert!(err.to_string().contains("87"));
        assert!(err.to_string().contains("invalid parameter"));
        assert_eq!(describe_code(0), "success");
    }

    #[test]
    fn query_paths_succeeds_on_system() {
        let (paths, modes) = query_paths(QDC_ALL_PATHS).expect("CCD query must succeed");
        assert!(!paths.is_empty(), "must enumerate at least one path");
        assert!(!modes.is_empty(), "must enumerate at least one mode");
    }

    #[test]
    fn enumerate_monitors_reports_usable_entries() {
        let monitors = enumerate_monitors().expect("monitor enumeration must succeed");
        assert!(!monitors.is_empty(), "machine must have a monitor");
        for m in &monitors {
            assert!(m.width > 0 && m.height > 0);
            assert!(m.refresh_hz > 0);
            assert!(!m.name.is_empty());
        }
        let mut keys: Vec<_> = monitors
            .iter()
            .map(|m| (m.adapter_low, m.target_id))
            .collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), monitors.len(), "stable keys must be unique");
    }

    #[test]
    fn switch_to_monitor_index_out_of_bounds_returns_error() {
        match switch_to_monitor_index(9999) {
            Err(DisplayError::IndexNotFound(idx)) => assert_eq!(idx, 10000),
            other => panic!("expected IndexNotFound, got: {other:?}"),
        }
    }

    #[test]
    fn current_topology_agrees_with_enumeration() {
        let monitors = enumerate_monitors().expect("monitor enumeration must succeed");
        let topology = current_topology().expect("topology query must succeed");
        let active = monitors.iter().filter(|m| m.is_active).count();
        if active <= 1 {
            assert_eq!(topology, Topology::Single);
        } else {
            assert!(
                matches!(topology, Topology::Duplicate | Topology::Extend),
                "multi-active must be clone or span, got {topology:?}"
            );
        }
    }
}

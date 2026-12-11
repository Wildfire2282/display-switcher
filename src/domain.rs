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

/// Stable hardware identity of a monitor: adapter LUID low word plus CCD
/// target id. One type for the pair, so the halves cannot be swapped at a
/// call site (both are plain `u32`s).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MonitorKey {
    /// Low 32 bits of the adapter LUID.
    pub adapter_low: u32,
    /// CCD target id (unique only within its adapter).
    pub target_id: u32,
}

impl MonitorKey {
    /// Build a key from its two halves.
    #[must_use]
    pub fn new(adapter_low: u32, target_id: u32) -> Self {
        Self {
            adapter_low,
            target_id,
        }
    }
}

/// The key a CCD path's target info identifies.
fn monitor_key(path: &DISPLAYCONFIG_PATH_INFO) -> MonitorKey {
    MonitorKey::new(path.targetInfo.adapterId.LowPart, path.targetInfo.id)
}

/// A physically connected monitor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectedMonitor {
    /// Stable hardware identity (see [`MonitorKey`]).
    pub key: MonitorKey,
    /// Friendly name from EDID, or a positional fallback.
    pub name: String,
    /// Whether this target currently receives a signal.
    pub is_active: bool,
}

/// `DISPLAYCONFIG_PATH_ACTIVE` flag on a CCD path.
const PATH_ACTIVE: u32 = 0x1;

/// Every display failure surfaces through this type; nothing is swallowed.
#[derive(Debug, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum DisplayError {
    /// `QueryDisplayConfig` / buffer sizing failed.
    #[error("failed to query display configuration (code={code}, {})", describe_code(*code as i32))]
    QueryFailed {
        /// Raw Win32 error code.
        code: u32,
    },
    /// `SetDisplayConfig` rejected the topology.
    #[error("failed to apply display topology (code={code}, {})", describe_code(*code))]
    ApplyFailed {
        /// Raw Win32 error code.
        code: i32,
    },
    /// No connected target carries this `(adapter, target)` key; current state untouched.
    #[error(
        "target monitor not found (adapter={adapter_low}, ID={target_id}); display state unchanged"
    )]
    TargetNotFound {
        /// Adapter LUID low word of the missing target.
        adapter_low: u32,
        /// CCD target id of the missing target.
        target_id: u32,
    },
    /// No monitor at this hotkey slot; current state is untouched.
    #[error("monitor #{0} not found; display state unchanged")]
    IndexNotFound(usize),
}

/// Live desktop topology: exactly one of these is on screen.
///
/// `Single` lights one target; `Duplicate` clones one source onto every lit
/// target; `Extend` spans distinct sources. The menu checks exactly one mode
/// item from this value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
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
        // ERROR_ACCESS_DENIED
        5 => "access denied (may need admin rights or the driver blocked it)",
        // ERROR_GEN_FAILURE
        31 => "device failure (generic driver error)",
        // ERROR_NOT_SUPPORTED
        50 => "request not supported (driver refused this topology)",
        // ERROR_INVALID_PARAMETER
        87 => "invalid parameter (topology rejected by the driver)",
        // ERROR_INSUFFICIENT_BUFFER
        122 => "buffer too small (internal retry should cover this; please report)",
        // ERROR_BAD_CONFIGURATION
        164 => "no usable display path (target unreachable)",
        _ => "unknown error",
    }
}

/// [`DisplayError::ApplyFailed`] for a locally-detected bad mode index (no
/// driver round-trip happened, so the code names the violated contract).
fn invalid_index() -> DisplayError {
    DisplayError::ApplyFailed {
        code: ERROR_INVALID_PARAMETER.0 as i32,
    }
}

/// One CCD query yielding both the connected monitors (sorted by stable
/// key, so menu order and hotkey slots never flip between refreshes — see
/// SPEC for the hardware-id note) and the live topology derived from the
/// same path set, so the pair can never disagree about an instant.
///
/// # Errors
///
/// Returns [`DisplayError::QueryFailed`] when the CCD query fails.
pub fn snapshot() -> Result<(Vec<ConnectedMonitor>, Topology), DisplayError> {
    let (paths, _) = query_paths(QDC_ALL_PATHS)?;
    Ok(derive(&paths))
}

/// Unique `(source adapter low, high, source id)` triples among active
/// paths, plus the active-path count. Small-vec dedup: real topologies
/// are a handful of paths (capped at 1024 in `query_paths`), so no
/// hash-set allocation per query.
fn active_sources(paths: &[DISPLAYCONFIG_PATH_INFO]) -> (u32, Vec<(u32, i32, u32)>) {
    let mut count = 0u32;
    let mut sources: Vec<(u32, i32, u32)> = Vec::new();
    for p in paths {
        if (p.flags & PATH_ACTIVE) != 0 {
            count += 1;
            let source = (
                p.sourceInfo.adapterId.LowPart,
                p.sourceInfo.adapterId.HighPart,
                p.sourceInfo.id,
            );
            if !sources.contains(&source) {
                sources.push(source);
            }
        }
    }
    (count, sources)
}

/// Live topology from a queried path set alone (no friendly-name
/// lookups), so cheap no-op checks never pay for monitor names.
fn topology_of(paths: &[DISPLAYCONFIG_PATH_INFO]) -> Topology {
    let (active, sources) = active_sources(paths);
    match active {
        0 | 1 => Topology::Single,
        _ if sources.len() <= 1 => Topology::Duplicate,
        _ => Topology::Extend,
    }
}

/// Unique keys of available targets (`connected`) and of active paths
/// (`active`), in path order. One small-vec pass shared by `derive`
/// (needs `active`) and the extend no-op check (needs both).
fn key_sets(paths: &[DISPLAYCONFIG_PATH_INFO]) -> (Vec<MonitorKey>, Vec<MonitorKey>) {
    let mut connected: Vec<MonitorKey> = Vec::new();
    let mut active: Vec<MonitorKey> = Vec::new();
    for p in paths {
        if p.targetInfo.targetAvailable.as_bool() {
            let key = monitor_key(p);
            if !connected.contains(&key) {
                connected.push(key);
            }
        }
        if (p.flags & PATH_ACTIVE) != 0 {
            let key = monitor_key(p);
            if !active.contains(&key) {
                active.push(key);
            }
        }
    }
    (connected, active)
}

/// Whether extend is already live: more than one connected monitor and
/// every one of them lit.
fn extend_already_live(paths: &[DISPLAYCONFIG_PATH_INFO]) -> bool {
    let (connected, active) = key_sets(paths);
    connected.len() > 1 && connected.iter().all(|key| active.contains(key))
}

/// Pure derivation half of [`snapshot`]: monitors plus topology from one
/// queried path set. Split from the query so every dedup/sort/topology
/// branch is unit-testable without a driver.
fn derive(paths: &[DISPLAYCONFIG_PATH_INFO]) -> (Vec<ConnectedMonitor>, Topology) {
    let (_, active_keys) = key_sets(paths);
    // `paths.len()` is known: pre-size instead of regrowing per refresh.
    // Dedup is a linear scan of `monitors` itself, so no hash set.
    let mut monitors: Vec<ConnectedMonitor> = Vec::with_capacity(paths.len());
    for p in paths {
        if !p.targetInfo.targetAvailable.as_bool() {
            continue;
        }
        let key = monitor_key(p);
        if monitors.iter().any(|m| m.key == key) {
            continue;
        }
        // Lazily allocated: EDID usually names the monitor, so most refreshes
        // must not pay for a fallback string per path.
        let name =
            target_friendly_name(p).unwrap_or_else(|| format!("Monitor {}", monitors.len() + 1));
        monitors.push(ConnectedMonitor {
            key,
            name,
            is_active: active_keys.contains(&key),
        });
    }
    monitors.sort_by_key(|m| m.key);
    (monitors, topology_of(paths))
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
pub fn switch_to_single(target: MonitorKey) -> Result<(), DisplayError> {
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
            key_matches(p) && p.targetInfo.targetAvailable.as_bool() && (p.flags & PATH_ACTIVE) != 0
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
    if let Some((width, height)) = target_resolution(&paths[chosen_idx], &modes) {
        let src_idx = match modes.iter().position(|m| {
            m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE
                && m.id == paths[chosen_idx].sourceInfo.id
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
        // `modeInfoIdx` is a plain u32 slot with no aliasing. Counts come from
        // the same query, so truncation is impossible in practice; a failure
        // surfaces as `ApplyFailed` instead of a silently wrapped topology.
        paths[chosen_idx].sourceInfo.Anonymous.modeInfoIdx =
            u32::try_from(src_idx).map_err(|_| invalid_index())?;
    }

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
        Err(DisplayError::ApplyFailed { code: ret })
    }
}

/// Resolve a hotkey slot against a monitor snapshot (0-based). Pure: the
/// caller supplies the snapshot it already holds, so the hotkey path
/// neither re-queries CCD nor races a fresh enumeration;
/// [`switch_to_single`] re-validates the key against the live topology.
///
/// # Errors
///
/// Returns [`DisplayError::IndexNotFound`] past the end of the list.
pub(crate) fn monitor_at(
    monitors: &[ConnectedMonitor],
    index: usize,
) -> Result<MonitorKey, DisplayError> {
    monitors
        .get(index)
        .map(|m| m.key)
        .ok_or_else(|| DisplayError::IndexNotFound(index.saturating_add(1)))
}

/// Extend the desktop across every connected monitor.
///
/// No-op when everything is already active (avoids a modeset flash).
///
/// # Errors
///
/// Returns [`DisplayError::ApplyFailed`] when the driver rejects the topology.
pub fn switch_to_extend() -> Result<(), DisplayError> {
    let (paths, _) = query_paths(QDC_ALL_PATHS)?;
    if extend_already_live(&paths) {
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

/// Clone one image onto every connected monitor.
///
/// No-op when already cloning, or on a single lit target (nothing to clone
/// onto, so no modeset flash). Callers re-read [`snapshot`] after.
///
/// # Errors
///
/// Returns [`DisplayError::ApplyFailed`] when the driver rejects the topology.
pub fn switch_to_duplicate() -> Result<(), DisplayError> {
    let (paths, _) = query_paths(QDC_ALL_PATHS)?;
    match topology_of(&paths) {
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

    fn path(
        adapter_low: u32,
        target_id: u32,
        available: bool,
        active: bool,
        source_low: u32,
        source_id: u32,
    ) -> DISPLAYCONFIG_PATH_INFO {
        let mut p = DISPLAYCONFIG_PATH_INFO::default();
        p.targetInfo.adapterId.LowPart = adapter_low;
        p.targetInfo.id = target_id;
        p.targetInfo.targetAvailable = available.into();
        p.flags = if active { PATH_ACTIVE } else { 0 };
        p.sourceInfo.adapterId.LowPart = source_low;
        p.sourceInfo.id = source_id;
        p
    }

    #[test]
    fn display_error_carries_id_and_code() {
        let err = DisplayError::TargetNotFound {
            adapter_low: 1,
            target_id: 1001,
        };
        assert!(err.to_string().contains("1001"));
        assert!(err.to_string().contains("adapter=1"));
        let err = DisplayError::ApplyFailed { code: 87 };
        assert!(err.to_string().contains("87"));
        assert!(err.to_string().contains("invalid parameter"));
        let err = DisplayError::QueryFailed { code: 122 };
        assert!(err.to_string().contains("buffer too small"));
        assert_eq!(describe_code(0), "success");
    }

    #[test]
    fn derive_dedups_sorts_and_marks_active() {
        let paths = [
            path(2, 5, true, false, 2, 1),
            path(1, 9, true, true, 1, 1),
            // Same key again, also active: a duplicate path, not a monitor.
            path(1, 9, true, true, 1, 1),
        ];
        let (monitors, _) = derive(&paths);
        let keys: Vec<MonitorKey> = monitors.iter().map(|m| m.key).collect();
        assert_eq!(keys, [MonitorKey::new(1, 9), MonitorKey::new(2, 5)]);
        assert!(monitors[0].is_active);
        assert!(!monitors[1].is_active);
        assert!(monitors.iter().all(|m| !m.name.is_empty()));
    }

    #[test]
    fn derive_skips_unavailable_targets() {
        let paths = [
            path(1, 9, false, false, 1, 1),
            path(1, 10, true, false, 1, 1),
        ];
        let (monitors, _) = derive(&paths);
        assert_eq!(monitors.len(), 1);
        assert_eq!(monitors[0].key, MonitorKey::new(1, 10));
    }

    #[test]
    fn derive_classifies_topology() {
        let (_, topo) = derive(&[]);
        assert_eq!(topo, Topology::Single);
        let one = [path(1, 1, true, true, 1, 1)];
        assert_eq!(derive(&one).1, Topology::Single);
        // Two lit targets sharing one source: clone.
        let clone = [path(1, 1, true, true, 1, 7), path(1, 2, true, true, 1, 7)];
        assert_eq!(derive(&clone).1, Topology::Duplicate);
        // Two lit targets on distinct sources: span.
        let span = [path(1, 1, true, true, 1, 7), path(1, 2, true, true, 1, 8)];
        assert_eq!(derive(&span).1, Topology::Extend);
    }

    #[test]
    fn extend_live_check_dedups_and_requires_all_lit() {
        // Two connected, both lit (one duplicated path): already live.
        let both_lit = [
            path(1, 1, true, true, 1, 7),
            path(1, 2, true, true, 1, 8),
            path(1, 2, true, true, 1, 8),
        ];
        assert!(extend_already_live(&both_lit));
        // One dark, a lone monitor, and no paths: not a live extend.
        let one_dark = [path(1, 1, true, true, 1, 7), path(1, 2, true, false, 1, 8)];
        assert!(!extend_already_live(&one_dark));
        assert!(!extend_already_live(&both_lit[..1]));
        assert!(!extend_already_live(&[]));
    }

    #[test]
    fn monitor_at_resolves_slots_past_the_end() {
        let monitors = vec![
            ConnectedMonitor {
                key: MonitorKey::new(1, 1001),
                name: "A".into(),
                is_active: true,
            },
            ConnectedMonitor {
                key: MonitorKey::new(1, 1002),
                name: "B".into(),
                is_active: false,
            },
        ];
        assert_eq!(monitor_at(&monitors, 0), Ok(MonitorKey::new(1, 1001)));
        assert_eq!(monitor_at(&monitors, 1), Ok(MonitorKey::new(1, 1002)));
        assert_eq!(
            monitor_at(&monitors, 5),
            Err(DisplayError::IndexNotFound(6))
        );
    }

    #[test]
    #[ignore = "needs an attached display and a working CCD driver"]
    fn snapshot_smoke_on_system() {
        let (monitors, _) = snapshot().expect("CCD query must succeed");
        assert!(!monitors.is_empty(), "machine must have a monitor");
        let mut keys: Vec<MonitorKey> = monitors.iter().map(|m| m.key).collect();
        let sorted = {
            let mut s = keys.clone();
            s.sort_unstable();
            s
        };
        assert_eq!(keys, sorted, "snapshot keys must be sorted");
        keys.dedup();
        assert_eq!(keys.len(), monitors.len(), "stable keys must be unique");
        assert!(monitors.iter().all(|m| !m.name.is_empty()));
    }
}

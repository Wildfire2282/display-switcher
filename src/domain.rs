//! Monitor topology: stable identities, pure derivation, and the
//! [`DisplayBackend`] port the CCD implementation (`platform::ccd`) fills.
//!
//! No Win32 here: the backend reduces each CCD path to a [`PathRecord`],
//! and every dedup/sort/topology branch runs on those records so it is
//! unit-testable without a driver. Callers surface [`DisplayError`]
//! through `platform::dialog`.

use thiserror::Error;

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

/// Live desktop topology: exactly one of these is on screen.
///
/// `Single` lights one target; `Duplicate` clones one source onto every lit
/// target; `Extend` spans distinct sources. The menu checks exactly one mode
/// item from this value. `Single` is the default: the placeholder before
/// the first query, and what an empty path set derives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Topology {
    /// One monitor lit, the rest dark.
    #[default]
    Single,
    /// Same image on every lit monitor (`SDC_TOPOLOGY_CLONE`).
    Duplicate,
    /// Desktop spanned across monitors.
    Extend,
}

/// One queried CCD path, reduced to the fields topology derivation needs.
///
/// The backend (`platform::ccd`) converts `DISPLAYCONFIG_PATH_INFO` into
/// these records (resolving the EDID friendly name on the way), so every
/// branch below is pure. `source` is the `(adapter low, adapter high,
/// source id)` triple: two lit targets sharing one source are a clone,
/// distinct sources are a span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathRecord {
    /// Stable hardware identity of this path's target.
    pub key: MonitorKey,
    /// `(source adapter low, source adapter high, source id)`.
    pub source: (u32, i32, u32),
    /// Whether the target is physically connected.
    pub target_available: bool,
    /// Whether this path currently receives a signal.
    pub active: bool,
    /// EDID friendly name when the driver reports one.
    pub friendly_name: Option<String>,
}

/// The display-switching port: enumerate monitors and apply topologies.
///
/// Production instantiates [`crate::platform::ccd::CcdBackend`]; tests pin
/// `App` against the mock in `domain::mock` without hardware. Switch
/// methods are no-ops (not errors) when the requested topology is already
/// live, so callers never pay a modeset flash for a redundant click.
pub trait DisplayBackend {
    /// One query yielding both the connected monitors (sorted by stable
    /// key, so menu order and hotkey slots never flip between refreshes)
    /// and the live topology derived from the same path set, so the pair
    /// can never disagree about an instant.
    ///
    /// # Errors
    ///
    /// Returns [`DisplayError::QueryFailed`] when the CCD query fails.
    fn snapshot(&mut self) -> Result<(Vec<ConnectedMonitor>, Topology), DisplayError>;

    /// Light up only the `(adapter, target)` key; every other target goes
    /// dark. No-op when that target is already the sole active one.
    ///
    /// # Errors
    ///
    /// Returns [`DisplayError::TargetNotFound`] for unknown keys and
    /// [`DisplayError::ApplyFailed`] when the driver rejects the topology.
    fn switch_to_single(&mut self, target: MonitorKey) -> Result<(), DisplayError>;

    /// Extend the desktop across every connected monitor. No-op when every
    /// connected monitor is already lit on its own source.
    ///
    /// # Errors
    ///
    /// Returns [`DisplayError::ApplyFailed`] when the driver rejects the
    /// topology.
    fn switch_to_extend(&mut self) -> Result<(), DisplayError>;

    /// Clone one image onto every connected monitor. No-op when already
    /// cloning, or on fewer than two lit targets (nothing to clone onto).
    ///
    /// # Errors
    ///
    /// Returns [`DisplayError::ApplyFailed`] when the driver rejects the
    /// topology.
    fn switch_to_duplicate(&mut self) -> Result<(), DisplayError>;
}

/// Resolve a hotkey slot against a monitor snapshot (0-based). Pure: the
/// caller supplies the snapshot it already holds, so the hotkey path
/// neither re-queries CCD nor races a fresh enumeration; the backend
/// re-validates the key against the live topology.
///
/// # Errors
///
/// Returns [`DisplayError::IndexNotFound`] past the end of the list.
pub fn monitor_at(monitors: &[ConnectedMonitor], index: usize) -> Result<MonitorKey, DisplayError> {
    monitors
        .get(index)
        .map(|m| m.key)
        .ok_or_else(|| DisplayError::IndexNotFound(index.saturating_add(1)))
}

/// Unique active target keys and unique `(source adapter low, high, source id)`
/// triples among active paths. Small-vec dedup: real topologies are a handful
/// of paths (capped at 1024 in the backend query), so no hash-set allocation
/// per query. Duplicate path records for one target are one lit monitor.
fn active_summary(paths: &[PathRecord]) -> (usize, Vec<(u32, i32, u32)>) {
    let mut keys: Vec<MonitorKey> = Vec::new();
    let mut sources: Vec<(u32, i32, u32)> = Vec::new();
    for p in paths {
        if !p.active {
            continue;
        }
        if !keys.contains(&p.key) {
            keys.push(p.key);
        }
        if !sources.contains(&p.source) {
            sources.push(p.source);
        }
    }
    (keys.len(), sources)
}

/// Live topology from a queried path set alone (no friendly-name
/// lookups), so cheap no-op checks never pay for monitor names.
#[must_use]
pub fn topology_of(paths: &[PathRecord]) -> Topology {
    let (active, sources) = active_summary(paths);
    match active {
        0 | 1 => Topology::Single,
        _ if sources.len() <= 1 => Topology::Duplicate,
        _ => Topology::Extend,
    }
}

/// Unique keys of available targets (`connected`) and of active paths
/// (`active`), in path order. One small-vec pass shared by `derive`
/// (needs `active`) and the extend no-op check (needs both).
fn key_sets(paths: &[PathRecord]) -> (Vec<MonitorKey>, Vec<MonitorKey>) {
    let mut connected: Vec<MonitorKey> = Vec::new();
    let mut active: Vec<MonitorKey> = Vec::new();
    for p in paths {
        if p.target_available && !connected.contains(&p.key) {
            connected.push(p.key);
        }
        if p.active && !active.contains(&p.key) {
            active.push(p.key);
        }
    }
    (connected, active)
}

/// Whether extend is already live: more than one connected monitor, every
/// one of them lit, and each lit target on its own source. Duplicate output
/// also lights every monitor, so lit targets alone are not enough.
#[must_use]
pub fn extend_already_live(paths: &[PathRecord]) -> bool {
    let (connected, active) = key_sets(paths);
    let (active_count, sources) = active_summary(paths);
    connected.len() > 1
        && active_count == connected.len()
        && connected.iter().all(|key| active.contains(key))
        && sources.len() == connected.len()
}

/// Monitors plus topology from one queried path set. Split from the query
/// so every dedup/sort/topology branch is unit-testable without a driver.
#[must_use]
pub fn derive(paths: &[PathRecord]) -> (Vec<ConnectedMonitor>, Topology) {
    let (_, active_keys) = key_sets(paths);
    // `paths.len()` is known: pre-size instead of regrowing per refresh.
    // Dedup is a linear scan of `monitors` itself, so no hash set.
    let mut monitors: Vec<ConnectedMonitor> = Vec::with_capacity(paths.len());
    for p in paths {
        if !p.target_available {
            continue;
        }
        if monitors.iter().any(|m| m.key == p.key) {
            continue;
        }
        // Lazily allocated in the backend: EDID usually names the monitor,
        // so most refreshes must not pay for a fallback string per path.
        let name = p
            .friendly_name
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("Monitor {}", monitors.len() + 1));
        monitors.push(ConnectedMonitor {
            key: p.key,
            name,
            is_active: active_keys.contains(&p.key),
        });
    }
    monitors.sort_by_key(|m| m.key);
    (monitors, topology_of(paths))
}

#[cfg(test)]
pub(crate) mod mock;

#[cfg(test)]
mod tests;

//! Test double for [`DisplayBackend`]: canned snapshot, per-method error
//! codes, and a call log, so `App` behaviour is testable without hardware.
//!
//! Errors are stored as raw codes and rebuilt per call: [`DisplayError`]
//! is not `Clone`, and a mock that hands out the same error twice is
//! exactly what the tests need.

use crate::domain::{ConnectedMonitor, DisplayBackend, DisplayError, MonitorKey, Topology};

/// One recorded backend call, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DisplayCall {
    /// `snapshot` was queried.
    Snapshot,
    /// `switch_to_single` with this key.
    Single(MonitorKey),
    /// `switch_to_extend` was applied.
    Extend,
    /// `switch_to_duplicate` was applied.
    Duplicate,
}

/// Canned [`DisplayBackend`]: succeeds unless an error code is set.
#[derive(Clone, Debug, Default)]
pub(crate) struct MockDisplayBackend {
    /// Monitors `snapshot` returns (as last set by the test).
    pub monitors: Vec<ConnectedMonitor>,
    /// Topology `snapshot` returns.
    pub topology: Topology,
    /// When set, `snapshot` fails with `QueryFailed { code }`.
    pub snapshot_error_code: Option<u32>,
    /// When set, `switch_to_single` fails with `ApplyFailed { code }`.
    pub single_error_code: Option<i32>,
    /// When set, `switch_to_extend` fails with `ApplyFailed { code }`.
    pub extend_error_code: Option<i32>,
    /// When set, `switch_to_duplicate` fails with `ApplyFailed { code }`.
    pub duplicate_error_code: Option<i32>,
    /// Every call, in order.
    pub calls: Vec<DisplayCall>,
}

impl MockDisplayBackend {
    /// A mock whose `snapshot` returns `monitors` + `topology`.
    #[must_use]
    pub(crate) fn with_snapshot(monitors: Vec<ConnectedMonitor>, topology: Topology) -> Self {
        Self {
            monitors,
            topology,
            ..Self::default()
        }
    }
}

impl DisplayBackend for MockDisplayBackend {
    fn snapshot(&mut self) -> Result<(Vec<ConnectedMonitor>, Topology), DisplayError> {
        self.calls.push(DisplayCall::Snapshot);
        if let Some(code) = self.snapshot_error_code {
            return Err(DisplayError::QueryFailed { code });
        }
        Ok((self.monitors.clone(), self.topology))
    }

    fn switch_to_single(&mut self, target: MonitorKey) -> Result<(), DisplayError> {
        self.calls.push(DisplayCall::Single(target));
        match self.single_error_code {
            Some(code) => Err(DisplayError::ApplyFailed { code }),
            None => Ok(()),
        }
    }

    fn switch_to_extend(&mut self) -> Result<(), DisplayError> {
        self.calls.push(DisplayCall::Extend);
        match self.extend_error_code {
            Some(code) => Err(DisplayError::ApplyFailed { code }),
            None => Ok(()),
        }
    }

    fn switch_to_duplicate(&mut self) -> Result<(), DisplayError> {
        self.calls.push(DisplayCall::Duplicate);
        match self.duplicate_error_code {
            Some(code) => Err(DisplayError::ApplyFailed { code }),
            None => Ok(()),
        }
    }
}

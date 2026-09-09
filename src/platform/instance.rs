//! Single-instance guard: at most one resident tray process.
//!
//! [`SingleInstanceGuard::acquire`] separates "already running" (`Ok(None)`,
//! the caller exits silently with 0) from OS primitive failures (`Err`, the
//! caller dialogs and exits with 1).

use thiserror::Error;

/// Single-instance acquisition failure (ACL/namespace creation errors).
#[derive(Debug, Error)]
pub enum InstanceError {
    /// The OS mutex primitive could not be created.
    #[error("failed to create single-instance mutex")]
    CreationFailed(#[source] single_instance::error::SingleInstanceError),
}

/// RAII guard holding the single-instance mutex; released on drop.
pub struct SingleInstanceGuard {
    _instance: single_instance::SingleInstance,
}

impl SingleInstanceGuard {
    /// Acquire the canonical instance lock for this tool.
    ///
    /// # Errors
    ///
    /// Returns [`InstanceError::CreationFailed`] when the OS primitive cannot
    /// be created. `Ok(None)` means another instance already runs.
    pub fn acquire() -> Result<Option<Self>, InstanceError> {
        let instance = single_instance::SingleInstance::new(crate::SINGLE_INSTANCE_ID)
            .map_err(InstanceError::CreationFailed)?;
        if !instance.is_single() {
            return Ok(None);
        }
        Ok(Some(Self {
            _instance: instance,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_id_derives_from_tool_id() {
        assert_eq!(
            crate::SINGLE_INSTANCE_ID,
            format!("{}-single-instance-v1", crate::TOOL_ID_KEBAB)
        );
    }

    #[test]
    fn concurrent_acquire_agrees_on_single_holder() {
        let first = SingleInstanceGuard::acquire().expect("acquire must not fail");
        let second = SingleInstanceGuard::acquire().expect("acquire must not fail");
        // Holds whether this process won (`Some`) or another instance runs
        // (`None`): either way the second attempt must report already running.
        assert!(second.is_none(), "second holder must see already running");
        drop(first);
        drop(second);
    }
}

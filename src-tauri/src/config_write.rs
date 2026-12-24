//! One lock for every "load, change, save" of the configuration files.

use std::sync::{Mutex, MutexGuard, PoisonError};

static CONFIG_WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Held from the load to the save of a configuration file, so that two changes made at the same
/// time cannot overwrite each other. Never hold it across an `await`, and never take it twice.
pub(crate) fn config_write_lock() -> MutexGuard<'static, ()> {
    CONFIG_WRITE_LOCK
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

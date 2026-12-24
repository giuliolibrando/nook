//! The process-wide lock around "load a config file, change it, save it".

use std::sync::{Mutex, MutexGuard, PoisonError};

static CONFIG_WRITE: Mutex<()> = Mutex::new(());

/// Taken before loading connections, groups or settings that will be saved again, and
/// held until they are. Without it two overlapping changes each save the list they
/// loaded, and the first one is lost.
///
/// Not reentrant, and never to be held across an `await`: do the slow work first, then
/// take the lock, reload and apply only the intended change.
pub(crate) fn config_write_lock() -> MutexGuard<'static, ()> {
    CONFIG_WRITE.lock().unwrap_or_else(PoisonError::into_inner)
}

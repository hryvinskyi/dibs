//! Locks that outlive a thread that failed while it held one.

use std::sync::{Mutex, MutexGuard, PoisonError};

/// The content of `mutex`, also after a thread failed while it held it. So what is kept behind a lock
/// is changed in steps after each of which it holds together: a fault in one request then costs that
/// request alone, and not the process.
pub(crate) fn locked<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

//! Stopping a running job from another thread (the desktop app's Cancel button).
//!
//! One flag for the whole process: front-ends run one job at a time (they share one
//! GPU), so a global is simpler than threading a token through every helper. The
//! subprocess loops check it, kill their child and return `Error::Cancelled`.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::error::{Error, Result};

static CANCEL: AtomicBool = AtomicBool::new(false);

/// Ask the running job to stop as soon as possible.
pub fn request() {
    CANCEL.store(true, Ordering::SeqCst);
}

/// Call before starting a job.
pub fn clear() {
    CANCEL.store(false, Ordering::SeqCst);
}

pub fn requested() -> bool {
    CANCEL.load(Ordering::SeqCst)
}

/// `Err(Cancelled)` if a stop was requested.
pub fn check() -> Result<()> {
    if requested() { Err(Error::Cancelled) } else { Ok(()) }
}

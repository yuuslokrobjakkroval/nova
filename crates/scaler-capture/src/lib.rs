//! Records cursor movement, clicks and typing *activity* while OBS records, and saves
//! it next to the recording as `<name>.cursor.json` for auto-zoom.
//!
//! Privacy: only the moment of a key press is stored, never which key.

pub mod obs;
pub mod recorder;

#[cfg(windows)]
pub mod input;
#[cfg(windows)]
pub mod replay;
#[cfg(windows)]
pub mod screen;
#[cfg(windows)]
pub mod thumb;
#[cfg(windows)]
pub mod tracker;

pub use recorder::{Recorder, Sample};

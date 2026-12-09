//! scaler-core: the video engine shared by the CLI, the web server and the apps.
//!
//! Heavy lifting is done by FFmpeg (and whisper.cpp for captions), run as
//! subprocesses. This crate decides *what* to ask them for: it probes the input,
//! finds dead air, measures loudness, transcribes speech, plans the auto-zoom
//! camera, and builds the filter graph for each platform preset. Auto-zoom frames
//! are composited in Rust (`render`).

pub mod audio;
pub mod cancel;
pub mod captions;
pub mod clips;
pub mod cursor;
pub mod cuts;
pub mod doctor;
pub mod edit;
pub mod encoder;
pub mod error;
mod ffmpeg;
pub mod filters;
pub mod job;
pub mod parts;
pub mod pipeline;
pub mod pointer;
pub mod preset;
pub mod probe;
pub mod queue;
pub mod render;
pub mod style;
pub mod sync;
pub mod voice;
pub mod zoom;

pub use cursor::CursorLog;
pub use error::{Error, Result};
pub use ffmpeg::WorkDir;
pub use job::{Existing, JobSpec, Outcome, ReframeMode, Report};
pub use pipeline::{Event, Options, Output, OutputFile, Prepared, Stage, Summary, build_args, clip_path, describe, encode, part_path, prepare};
pub use preset::{Platform, Reframe};
pub use probe::{MediaInfo, probe};
pub use zoom::ZoomSettings;

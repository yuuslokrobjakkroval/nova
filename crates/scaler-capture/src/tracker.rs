//! The cursor tracker as a background service: follows OBS, logs the cursor while
//! it records, and saves `<recording>.cursor.json` when the recording stops.
//! Used by `scaler track` and the desktop app.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::TryRecvError;
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use scaler_core::CursorLog;
use serde::Serialize;

use crate::Recorder;
use crate::input::{self, Monitor, Poller};
use crate::obs::{self, ObsEvent};

const TICK: Duration = Duration::from_millis(8);

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TrackerEvent {
    Waiting { url: String },
    Connected { obs_version: String },
    /// `already`: OBS was recording when we connected, so sync is approximate.
    RecordingStarted { already: bool },
    Paused,
    Resumed,
    /// Every 30 s while recording.
    Status { elapsed_s: u64, clicks: usize },
    Saved { path: PathBuf, clicks: usize, duration_s: f64 },
    SaveFailed { path: PathBuf, error: String },
    Disconnected { reason: String },
    Stopped,
}

pub struct TrackerConfig {
    pub monitor: Monitor,
    pub obs_url: String,
    pub obs_password: Option<String>,
    /// Where a log goes when OBS does not report the recording path (or is lost mid-recording).
    pub fallback_dir: PathBuf,
}

/// A running tracker. Stops (saving any recording in progress) on `stop` or drop.
pub struct Tracker {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Tracker {
    pub fn start(cfg: TrackerConfig, on_event: impl FnMut(TrackerEvent) + Send + 'static) -> Tracker {
        input::init();
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let thread = std::thread::Builder::new().name("cursor-tracker".into()).spawn(move || run(cfg, &s, on_event)).ok();
        Tracker { stop, thread }
    }

    pub fn is_running(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }

    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Tracker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run(cfg: TrackerConfig, stop: &Arc<AtomicBool>, mut on_event: impl FnMut(TrackerEvent)) {
    let events = obs::spawn(cfg.obs_url.clone(), cfg.obs_password.clone(), stop.clone());
    on_event(TrackerEvent::Waiting { url: cfg.obs_url.clone() });
    let mut poller = Poller::new();
    let mut rec: Option<Recorder> = None;
    let mut last_status = Instant::now();

    while !stop.load(Ordering::Relaxed) {
        loop {
            match events.try_recv() {
                Ok(ev) => handle(ev, &cfg, &mut rec, &mut on_event),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    stop.store(true, Ordering::Relaxed);
                    break;
                }
            }
        }
        let now = Instant::now();
        if let (Some(r), Some(s)) = (rec.as_mut(), poller.poll()) {
            r.sample(s, now);
            if now.duration_since(last_status) > Duration::from_secs(30) {
                on_event(TrackerEvent::Status { elapsed_s: r.elapsed(now).as_secs(), clicks: r.clicks() });
                last_status = now;
            }
        }
        std::thread::sleep(TICK);
    }
    // Stopped mid-recording: keep what was logged.
    if let Some(r) = rec.take() {
        save(r, None, &cfg, &mut on_event);
    }
    on_event(TrackerEvent::Stopped);
}

fn handle(ev: ObsEvent, cfg: &TrackerConfig, rec: &mut Option<Recorder>, on_event: &mut impl FnMut(TrackerEvent)) {
    let now = Instant::now();
    match ev {
        ObsEvent::Connected { obs_version, recording } => {
            on_event(TrackerEvent::Connected { obs_version });
            if recording && rec.is_none() {
                *rec = Some(Recorder::start(cfg.monitor.rect, now));
                on_event(TrackerEvent::RecordingStarted { already: true });
            }
        }
        ObsEvent::Started => {
            *rec = Some(Recorder::start(cfg.monitor.rect, now));
            on_event(TrackerEvent::RecordingStarted { already: false });
        }
        ObsEvent::Paused => {
            if let Some(r) = rec.as_mut() {
                r.pause(now);
                on_event(TrackerEvent::Paused);
            }
        }
        ObsEvent::Resumed => {
            if let Some(r) = rec.as_mut() {
                r.resume(now);
                on_event(TrackerEvent::Resumed);
            }
        }
        ObsEvent::Stopped { path } => {
            if let Some(r) = rec.take() {
                save(r, path, cfg, on_event);
            }
        }
        ObsEvent::Disconnected(reason) => {
            if let Some(r) = rec.take() {
                save(r, None, cfg, on_event);
            }
            on_event(TrackerEvent::Disconnected { reason });
        }
    }
}

fn save(r: Recorder, recording: Option<String>, cfg: &TrackerConfig, on_event: &mut impl FnMut(TrackerEvent)) {
    let log = r.finish(recording.clone(), false);
    let out = match &recording {
        Some(p) => CursorLog::sidecar_path(Path::new(p)),
        None => {
            let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            cfg.fallback_dir.join(format!("cursor-{secs}.json"))
        }
    };
    if let Some(dir) = out.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match log.save(&out) {
        Ok(()) => on_event(TrackerEvent::Saved { path: out, clicks: log.clicks.len(), duration_s: log.duration_s() }),
        Err(e) => on_event(TrackerEvent::SaveFailed { path: out, error: e.to_string() }),
    }
}

/// The monitor to track: `wanted`, else the primary one.
pub fn pick_monitor(wanted: Option<usize>) -> Option<Monitor> {
    input::init();
    let monitors = input::monitors();
    match wanted {
        Some(i) => monitors.get(i).copied(),
        None => monitors.iter().find(|m| m.primary).copied().or(monitors.first().copied()),
    }
}

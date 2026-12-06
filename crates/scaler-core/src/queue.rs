//! The processing queue shared by the desktop app and the web server: one worker
//! thread runs jobs in order (they share one GPU), and every change is reported to
//! a sink (a window event, a server-sent event stream...).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::cursor::CursorLog;
use crate::error::Error;
use crate::job::{self, Existing, JobSpec, Outcome, Report};
use crate::pipeline::{Event, Summary};
use crate::preset::Platform;
use crate::{cancel, doctor, probe};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Queued,
    Running,
    Done,
    Skipped,
    Failed,
    Cancelled,
}

impl State {
    pub fn is_active(self) -> bool {
        matches!(self, State::Queued | State::Running)
    }
}

/// Quick facts about the recording, known as soon as it is added.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Facts {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration_s: f64,
    pub cursor_log: bool,
    pub tips: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Note {
    pub warning: bool,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobView {
    pub id: u64,
    pub input: PathBuf,
    pub name: String,
    /// Where the job came from: "manual", "watch", "upload"...
    pub source: String,
    pub state: State,
    pub presets: Vec<Platform>,
    /// Unix seconds.
    pub added_at: u64,
    pub finished_at: Option<u64>,
    pub stage: Option<String>,
    pub progress: f64,
    pub facts: Option<Facts>,
    pub summary: Option<Summary>,
    pub report: Option<Report>,
    pub error: Option<String>,
    /// Info and warnings from the pipeline.
    pub notes: Vec<Note>,
}

pub enum Update<'a> {
    /// The job changed (state, stage, notes, report...).
    Job(&'a JobView),
    /// Progress within the current stage, throttled to ~8 a second.
    Progress { id: u64, stage: &'a str, progress: f64 },
}

pub type Sink = Box<dyn Fn(Update<'_>) + Send + Sync>;

struct Entry {
    view: JobView,
    spec: JobSpec,
}

pub struct Queue {
    entries: Mutex<Vec<Entry>>,
    wake: Condvar,
    next_id: AtomicU64,
    sink: Sink,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Queue {
    /// Start the worker thread. `restored` jobs (e.g. from disk) are added first;
    /// any that were running when the process stopped are queued again.
    pub fn start(sink: Sink, restored: Vec<(JobView, JobSpec)>) -> Arc<Queue> {
        let next = restored.iter().map(|(v, _)| v.id).max().unwrap_or(0) + 1;
        let entries = restored
            .into_iter()
            .map(|(mut view, spec)| {
                if view.state == State::Running {
                    view.state = State::Queued;
                    view.stage = None;
                    view.progress = 0.0;
                    view.notes.push(Note { warning: true, text: "interrupted by a restart; started again".into() });
                }
                Entry { view, spec }
            })
            .collect();
        let q = Arc::new(Queue { entries: Mutex::new(entries), wake: Condvar::new(), next_id: AtomicU64::new(next), sink });
        let worker = q.clone();
        std::thread::Builder::new().name("scaler-queue".into()).spawn(move || worker.run()).expect("spawn queue worker");
        q
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Entry>> {
        self.entries.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn emit(&self, view: &JobView) {
        (self.sink)(Update::Job(view));
    }

    /// A job is waiting or running.
    pub fn busy(&self) -> bool {
        self.lock().iter().any(|e| e.view.state.is_active())
    }

    pub fn list(&self) -> Vec<JobView> {
        self.lock().iter().map(|e| e.view.clone()).collect()
    }

    pub fn get(&self, id: u64) -> Option<JobView> {
        self.lock().iter().find(|e| e.view.id == id).map(|e| e.view.clone())
    }

    pub fn spec(&self, id: u64) -> Option<JobSpec> {
        self.lock().iter().find(|e| e.view.id == id).map(|e| e.spec.clone())
    }

    /// An id for a job that will be added with `add_as` (e.g. to name its folder first).
    pub fn reserve_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    /// Add a recording. `None` if the same file is already waiting or running.
    pub fn add(&self, input: &Path, spec: JobSpec, source: &str) -> Option<JobView> {
        let id = self.reserve_id();
        self.add_as(id, input, spec, source)
    }

    pub fn add_as(&self, id: u64, input: &Path, spec: JobSpec, source: &str) -> Option<JobView> {
        let input = std::path::absolute(input).unwrap_or_else(|_| input.to_path_buf());
        if self.lock().iter().any(|e| e.view.input == input && e.view.state.is_active()) {
            return None;
        }
        // Probe outside the lock: it runs ffprobe.
        let facts = probe::probe(&input).ok().map(|i| Facts {
            width: i.width,
            height: i.height,
            fps: i.fps,
            duration_s: i.duration_s,
            cursor_log: spec.cursor.is_some() || CursorLog::find_for(&input).is_some(),
            tips: doctor::tips(&i),
        });
        let view = JobView {
            id,
            name: input.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            input,
            source: source.to_owned(),
            state: State::Queued,
            presets: spec.platforms(),
            added_at: now(),
            finished_at: None,
            stage: None,
            progress: 0.0,
            facts,
            summary: None,
            report: None,
            error: None,
            notes: Vec::new(),
        };
        self.lock().push(Entry { view: view.clone(), spec });
        self.emit(&view);
        self.wake.notify_one();
        Some(view)
    }

    pub fn cancel(&self, id: u64) {
        let mut entries = self.lock();
        let Some(e) = entries.iter_mut().find(|e| e.view.id == id) else { return };
        match e.view.state {
            State::Queued => {
                e.view.state = State::Cancelled;
                e.view.finished_at = Some(now());
                let v = e.view.clone();
                drop(entries);
                self.emit(&v);
            }
            // The worker notices, kills ffmpeg/whisper and marks the job cancelled.
            State::Running => cancel::request(),
            _ => {}
        }
    }

    /// Put a finished, failed or cancelled job back in the queue, optionally with new settings.
    pub fn retry(&self, id: u64, spec: Option<JobSpec>) -> Option<JobView> {
        let mut entries = self.lock();
        let e = entries.iter_mut().find(|e| e.view.id == id)?;
        if e.view.state.is_active() {
            return None;
        }
        if let Some(s) = spec {
            e.view.presets = s.platforms();
            e.spec = s;
        }
        let v = &mut e.view;
        v.state = State::Queued;
        v.finished_at = None;
        v.stage = None;
        v.progress = 0.0;
        v.summary = None;
        v.report = None;
        v.error = None;
        v.notes.clear();
        let v = v.clone();
        drop(entries);
        self.emit(&v);
        self.wake.notify_one();
        Some(v)
    }

    /// Forget jobs that are no longer waiting or running (just `id`, or all of them).
    /// Returns what was removed, so the caller can delete files.
    pub fn remove(&self, id: Option<u64>) -> Vec<JobView> {
        let mut removed = Vec::new();
        self.lock().retain(|e| {
            let gone = !e.view.state.is_active() && id.is_none_or(|i| i == e.view.id);
            if gone {
                removed.push(e.view.clone());
            }
            !gone
        });
        removed
    }

    fn update(&self, id: u64, f: impl FnOnce(&mut JobView)) {
        let v = {
            let mut entries = self.lock();
            let Some(e) = entries.iter_mut().find(|e| e.view.id == id) else { return };
            f(&mut e.view);
            e.view.clone()
        };
        self.emit(&v);
    }

    fn next(&self) -> (u64, PathBuf, JobSpec) {
        let mut entries = self.lock();
        loop {
            if let Some(e) = entries.iter_mut().find(|e| e.view.state == State::Queued) {
                e.view.state = State::Running;
                let v = e.view.clone();
                let job = (v.id, v.input.clone(), e.spec.clone());
                drop(entries);
                self.emit(&v);
                return job;
            }
            entries = self.wake.wait(entries).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn run(&self) {
        loop {
            let (id, input, spec) = self.next();
            cancel::clear();
            let mut stage = String::new();
            let mut last = Instant::now() - Duration::from_secs(1);
            let mut on_event = |e: Event| match e {
                Event::StageStarted(s) => {
                    stage = s.label();
                    last = Instant::now();
                    self.update(id, |v| {
                        v.stage = Some(stage.clone());
                        v.progress = 0.0;
                    });
                }
                Event::Progress(f) => {
                    if last.elapsed() >= Duration::from_millis(120) || f >= 1.0 {
                        last = Instant::now();
                        if let Some(e) = self.lock().iter_mut().find(|e| e.view.id == id) {
                            e.view.progress = f;
                        }
                        (self.sink)(Update::Progress { id, stage: &stage, progress: f });
                    }
                }
                Event::StageFinished(_) => {}
                Event::Info(text) => self.update(id, |v| v.notes.push(Note { warning: false, text })),
                Event::Warning(text) => self.update(id, |v| v.notes.push(Note { warning: true, text })),
                Event::Prepared(s) => self.update(id, |v| v.summary = Some(s)),
            };
            let result = job::run(&input, &spec, None, Existing::Skip, &mut on_event);
            self.update(id, |v| {
                v.stage = None;
                v.finished_at = Some(now());
                match result {
                    Ok(Outcome::Done(r)) => {
                        v.state = if r.outputs.is_empty() { State::Failed } else { State::Done };
                        if !r.failed.is_empty() {
                            v.error = Some(r.failed.iter().map(|f| format!("{}: {}", f.platform, f.error)).collect::<Vec<_>>().join("\n"));
                        }
                        v.progress = 1.0;
                        v.report = Some(r);
                    }
                    Ok(Outcome::Skipped) => v.state = State::Skipped,
                    Err(Error::Cancelled) => v.state = State::Cancelled,
                    Err(e) => {
                        v.state = State::Failed;
                        v.error = Some(e.to_string());
                    }
                }
            });
            cancel::clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_view_round_trips_through_json() {
        let v = JobView {
            id: 7,
            input: "D:/rec/a.mkv".into(),
            name: "a.mkv".into(),
            source: "upload".into(),
            state: State::Running,
            presets: vec![Platform::TikTok, Platform::Discord],
            added_at: 1,
            finished_at: None,
            stage: Some("Encoding tiktok".into()),
            progress: 0.5,
            facts: None,
            summary: None,
            report: None,
            error: None,
            notes: vec![Note { warning: true, text: "x".into() }],
        };
        let json = serde_json::to_string(&v).unwrap();
        assert!(json.contains(r#""presets":["tiktok","discord"]"#) && json.contains(r#""state":"running""#));
        let back: JobView = serde_json::from_str(&json).unwrap();
        assert_eq!(back.id, 7);
        assert_eq!(back.presets, v.presets);
    }

    #[test]
    fn restored_running_jobs_are_queued_again() {
        let mk = |id, state| {
            let v: JobView = serde_json::from_value(serde_json::json!({
                "id": id, "input": format!("missing-{id}.mkv"), "name": "x", "source": "upload", "state": state,
                "presets": ["discord"], "added_at": 0, "finished_at": null, "stage": null, "progress": 0.0,
                "facts": null, "summary": null, "report": null, "error": null, "notes": []
            }))
            .unwrap();
            (v, JobSpec::default())
        };
        // A sink that records nothing; the worker will try (and fail) the missing files.
        let q = Queue::start(Box::new(|_| {}), vec![mk(3, "done"), mk(9, "running")]);
        let jobs = q.list();
        assert_eq!(jobs[0].state, State::Done);
        assert!(jobs[1].notes.iter().any(|n| n.text.contains("restart")));
        assert_eq!(q.reserve_id(), 10);
    }
}

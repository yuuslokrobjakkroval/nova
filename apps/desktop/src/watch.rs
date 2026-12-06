//! Watch a folder (the OBS recording folder) and queue each new recording once OBS
//! has finished writing it. Recordings already there when watching starts are left alone.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use scaler_core::JobSpec;
use scaler_core::job::{Settle, scan};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use scaler_core::queue::Queue;

const INTERVAL: Duration = Duration::from_secs(3);

pub struct Watcher {
    pub folder: PathBuf,
    spec: Arc<Mutex<JobSpec>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Clone, Serialize)]
pub struct WatchStatus {
    pub folder: Option<PathBuf>,
    pub error: Option<String>,
}

impl Watcher {
    pub fn start(folder: PathBuf, spec: JobSpec, queue: Arc<Queue>, app: AppHandle) -> Result<Watcher, String> {
        if !folder.is_dir() {
            return Err(format!("{} is not a folder", folder.display()));
        }
        let mut seen: HashSet<PathBuf> = scan(std::slice::from_ref(&folder)).map_err(|e| e.to_string())?.into_iter().collect();
        let spec = Arc::new(Mutex::new(spec));
        let stop = Arc::new(AtomicBool::new(false));
        let (f, s, st) = (folder.clone(), spec.clone(), stop.clone());
        let thread = std::thread::Builder::new()
            .name("scaler-watch".into())
            .spawn(move || {
                let mut settle = Settle::default();
                let mut failing = false;
                while !st.load(Ordering::Relaxed) {
                    match scan(std::slice::from_ref(&f)) {
                        Ok(files) => {
                            if failing {
                                failing = false;
                                let _ = app.emit("watch", WatchStatus { folder: Some(f.clone()), error: None });
                            }
                            for file in files {
                                if !seen.contains(&file) && settle.is_finished(&file) {
                                    seen.insert(file.clone());
                                    let spec = s.lock().map(|g| g.clone()).unwrap_or_default();
                                    queue.add(&file, spec, "watch");
                                }
                            }
                        }
                        Err(e) => {
                            // Folder gone (e.g. a disconnected drive): say so, keep trying.
                            if !failing {
                                failing = true;
                                let _ = app.emit("watch", WatchStatus { folder: Some(f.clone()), error: Some(e.to_string()) });
                            }
                        }
                    }
                    for _ in 0..(INTERVAL.as_millis() / 100) {
                        if st.load(Ordering::Relaxed) {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Watcher { folder, spec, stop, thread: Some(thread) })
    }

    /// New recordings use these settings from now on.
    pub fn set_spec(&self, spec: JobSpec) {
        if let Ok(mut g) = self.spec.lock() {
            *g = spec;
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

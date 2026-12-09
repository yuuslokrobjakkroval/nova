//! Instant replay in the app: turned on and off from the Library page, paused while a
//! full recording runs (two captures would encode everything twice), and saved with the
//! clip hotkey when nothing is being recorded.

use std::path::PathBuf;
use std::sync::Mutex;

use scaler_capture::replay::{Replay, ReplayOptions};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::sound::{self, Cue};
use crate::{Res, lock};

#[derive(Default)]
pub struct ReplayState {
    /// What the page asked for (kept while paused).
    wanted: Mutex<Option<Wanted>>,
    running: Mutex<Option<Replay>>,
    /// A full recording is running: the buffer waits for it to finish.
    paused: Mutex<bool>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Wanted {
    #[serde(flatten)]
    options: ReplayOptions,
    /// Where clips are saved; None = Videos\Scaler.
    folder: Option<PathBuf>,
}

#[derive(Serialize, Clone)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReplayEvent {
    On { seconds: u32 },
    Off,
    Paused,
    Saving,
    Saved { path: PathBuf },
    /// Saving a clip did not work (the buffer keeps running).
    Failed { error: String },
    /// The clip hotkey was pressed with instant replay off.
    NotOn,
}

#[derive(Serialize)]
pub struct ReplayStatus {
    on: bool,
    paused: bool,
    error: Option<String>,
}

fn emit(handle: &AppHandle, e: ReplayEvent) {
    let _ = handle.emit("replay", e);
}

fn dir(handle: &AppHandle) -> Res<PathBuf> {
    handle.path().app_cache_dir().map(|d| d.join("replay")).map_err(|e| e.to_string())
}

fn start(handle: &AppHandle, st: &ReplayState) -> Res<()> {
    let Some(w) = lock(&st.wanted).clone() else { return Ok(()) };
    if *lock(&st.paused) {
        return Ok(());
    }
    let seconds = w.options.seconds;
    let r = Replay::start(w.options, &dir(handle)?)?;
    *lock(&st.running) = Some(r);
    emit(handle, ReplayEvent::On { seconds });
    Ok(())
}

fn stop(st: &ReplayState) {
    let r = lock(&st.running).take();
    drop(r); // stops ffmpeg and removes the pieces
}

/// Turn instant replay on with these options (restarting it when they changed), or off with None.
#[tauri::command]
pub async fn replay_set(wanted: Option<Wanted>, handle: AppHandle) -> Res<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let st = handle.state::<ReplayState>();
        let same = *lock(&st.wanted) == wanted && lock(&st.running).as_ref().is_some_and(Replay::is_running);
        if same {
            return Ok(());
        }
        stop(&st);
        let on = wanted.is_some();
        *lock(&st.wanted) = wanted;
        if !on {
            emit(&handle, ReplayEvent::Off);
            return Ok(());
        }
        if *lock(&st.paused) {
            emit(&handle, ReplayEvent::Paused);
            return Ok(());
        }
        start(&handle, &st)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn replay_status(st: State<'_, ReplayState>) -> ReplayStatus {
    let running = lock(&st.running);
    ReplayStatus {
        on: running.as_ref().is_some_and(Replay::is_running),
        paused: *lock(&st.paused) && lock(&st.wanted).is_some(),
        error: running.as_ref().and_then(Replay::failure),
    }
}

/// Save the last seconds now (the button on the page; the hotkey calls `save`).
#[tauri::command]
pub fn replay_save(handle: AppHandle) {
    save(&handle);
}

/// Save a clip on another thread; the "replay" event reports how it went.
pub fn save(handle: &AppHandle) {
    let st = handle.state::<ReplayState>();
    let saver = lock(&st.running).as_ref().filter(|r| r.is_running()).map(Replay::saver);
    let folder = lock(&st.wanted).as_ref().and_then(|w| w.folder.clone());
    let Some(saver) = saver else {
        let failed = lock(&st.running).as_ref().and_then(Replay::failure);
        sound::play(Cue::Error);
        match failed {
            Some(error) => emit(handle, ReplayEvent::Failed { error: format!("instant replay stopped: {error}") }),
            None => emit(handle, ReplayEvent::NotOn),
        }
        return;
    };
    let folder = match folder {
        Some(f) => f,
        None => match handle.path().video_dir() {
            Ok(d) => d.join("Scaler"),
            Err(e) => return emit(handle, ReplayEvent::Failed { error: e.to_string() }),
        },
    };
    emit(handle, ReplayEvent::Saving);
    let h = handle.clone();
    std::thread::spawn(move || match saver.save(&folder) {
        Ok(path) => {
            sound::play(Cue::Saved);
            emit(&h, ReplayEvent::Saved { path });
        }
        Err(error) => {
            sound::play(Cue::Error);
            emit(&h, ReplayEvent::Failed { error });
        }
    });
}

/// A full recording starts: stop buffering until it is done.
pub fn pause(handle: &AppHandle) {
    let st = handle.state::<ReplayState>();
    *lock(&st.paused) = true;
    if lock(&st.running).is_some() {
        stop(&st);
        emit(handle, ReplayEvent::Paused);
    }
}

/// The full recording is done: buffer again if instant replay is on.
pub fn resume(handle: &AppHandle) {
    let h = handle.clone();
    std::thread::spawn(move || {
        let st = h.state::<ReplayState>();
        *lock(&st.paused) = false;
        if lock(&st.wanted).is_some()
            && lock(&st.running).is_none()
            && let Err(e) = start(&h, &st)
        {
            emit(&h, ReplayEvent::Failed { error: e });
        }
    });
}

pub fn shutdown(handle: &AppHandle) {
    if let Some(st) = handle.try_state::<ReplayState>() {
        stop(&st);
    }
}

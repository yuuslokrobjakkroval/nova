//! Scaler desktop: drop OBS recordings, pick platforms, get sharp exports.
//! A thin shell over scaler-core (the same engine as the CLI); the UI is plain
//! React app in `frontend/`, talking to the commands below and in `record.rs`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bar;
mod editor;
mod library;
mod record;
mod replay;
mod sound;
mod watch;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use scaler_capture::input::{self, Monitor};
use scaler_capture::tracker::{self, Tracker, TrackerConfig, TrackerEvent};
use scaler_core::JobSpec;
use scaler_core::doctor::{self, Check};
use scaler_core::job::{is_video, scan};
use serde::Serialize;
use tauri::{AppHandle, DragDropEvent, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use scaler_core::queue::{JobView, Queue, Update};
use watch::{WatchStatus, Watcher};

struct App {
    queue: Arc<Queue>,
    tracker: Mutex<Option<Tracker>>,
    /// The tracker's latest event, so a reloaded page can show it.
    tracker_last: Arc<Mutex<Option<TrackerEvent>>>,
    watcher: Mutex<Option<Watcher>>,
}

type Res<T> = Result<T, String>;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ---- machine -----------------------------------------------------------------

#[tauri::command]
async fn doctor() -> Vec<Check> {
    doctor::checks()
}

#[tauri::command]
fn data_dir() -> PathBuf {
    scaler_core::captions::data_dir()
}

/// Whether auto clips can ask Claude: "env" (ANTHROPIC_API_KEY is set), "saved", or "none".
#[tauri::command]
fn clip_key_status() -> &'static str {
    if std::env::var("ANTHROPIC_API_KEY").is_ok_and(|k| !k.trim().is_empty()) {
        "env"
    } else if scaler_core::clips::api_key().is_some() {
        "saved"
    } else {
        "none"
    }
}

/// Save the Claude API key for auto clips (in the data folder), or forget it with `None`.
#[tauri::command]
fn clip_key_set(key: Option<String>) -> Res<()> {
    let path = scaler_core::clips::key_path();
    match key.map(|k| k.trim().to_owned()).filter(|k| !k.is_empty()) {
        Some(k) => {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(&path, k).map_err(|e| e.to_string())
        }
        None => match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        },
    }
}

// ---- files and queue ---------------------------------------------------------

#[derive(Serialize)]
struct Added {
    added: Vec<JobView>,
    /// Files that are not recordings, or already in the queue.
    ignored: Vec<String>,
}

/// Queue recordings (folders are scanned for videos, not recursively).
#[tauri::command]
async fn add_files(paths: Vec<PathBuf>, spec: JobSpec, app: State<'_, App>) -> Res<Added> {
    let mut files = Vec::new();
    let mut ignored = Vec::new();
    for p in paths {
        if p.is_dir() {
            files.extend(scan(std::slice::from_ref(&p)).map_err(|e| e.to_string())?);
        } else if is_video(&p) && !scaler_core::job::is_our_output(&p) {
            files.push(p);
        } else {
            ignored.push(p.display().to_string());
        }
    }
    let mut added = Vec::new();
    for f in files {
        match app.queue.add(&f, spec.clone(), "manual") {
            Some(v) => added.push(v),
            None => ignored.push(f.display().to_string()),
        }
    }
    Ok(Added { added, ignored })
}

#[tauri::command]
fn list_jobs(app: State<'_, App>) -> Vec<JobView> {
    app.queue.list()
}

#[tauri::command]
fn cancel_job(id: u64, app: State<'_, App>) {
    app.queue.cancel(id);
}

#[tauri::command]
fn retry_job(id: u64, spec: Option<JobSpec>, app: State<'_, App>) {
    app.queue.retry(id, spec);
}

/// Forget one finished job, or all of them when `id` is absent.
#[tauri::command]
fn remove_jobs(id: Option<u64>, app: State<'_, App>) {
    app.queue.remove(id); // the recordings and exports stay on disk
}

// ---- dialogs and the file manager --------------------------------------------

#[tauri::command]
async fn pick_files(handle: AppHandle) -> Vec<PathBuf> {
    handle
        .dialog()
        .file()
        .set_title("Add recordings")
        .add_filter("Recordings", &scaler_core::job::VIDEO_EXTS)
        .blocking_pick_files()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|f| f.into_path().ok())
        .collect()
}

#[tauri::command]
async fn pick_folder(title: String, handle: AppHandle) -> Option<PathBuf> {
    handle.dialog().file().set_title(title).blocking_pick_folder().and_then(|f| f.into_path().ok())
}

/// Show a file selected in Explorer.
#[tauri::command]
fn reveal(path: PathBuf, handle: AppHandle) -> Res<()> {
    handle.opener().reveal_item_in_dir(&path).map_err(|e| e.to_string())
}

/// Open a file or folder with its default app.
#[tauri::command]
fn open_path(path: PathBuf, handle: AppHandle) -> Res<()> {
    handle.opener().open_path(path.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

// ---- cursor tracker ----------------------------------------------------------

#[tauri::command]
fn monitors() -> Vec<Monitor> {
    input::init();
    input::monitors()
}

#[tauri::command]
fn tracker_start(url: String, password: Option<String>, monitor: Option<usize>, app: State<'_, App>, handle: AppHandle) -> Res<()> {
    let mut slot = lock(&app.tracker);
    if let Some(t) = slot.take() {
        t.stop();
    }
    let monitor = tracker::pick_monitor(monitor).ok_or("that monitor is not connected")?;
    let fallback_dir = handle.path().app_data_dir().map_err(|e| e.to_string())?.join("cursor-logs");
    let cfg = TrackerConfig { monitor, obs_url: url, obs_password: password.filter(|p| !p.is_empty()), fallback_dir };
    let last = app.tracker_last.clone();
    *slot = Some(Tracker::start(cfg, move |e| {
        let _ = handle.emit("tracker", &e);
        *lock(&last) = Some(e);
    }));
    Ok(())
}

#[tauri::command]
fn tracker_stop(app: State<'_, App>) {
    let t = lock(&app.tracker).take();
    if let Some(t) = t {
        t.stop(); // emits Stopped (saving a recording in progress first)
    }
}

#[derive(Serialize)]
struct TrackerStatus {
    running: bool,
    last: Option<TrackerEvent>,
}

#[tauri::command]
fn tracker_status(app: State<'_, App>) -> TrackerStatus {
    TrackerStatus { running: lock(&app.tracker).as_ref().is_some_and(Tracker::is_running), last: lock(&app.tracker_last).clone() }
}

/// Quit even though jobs are running (after the page asked).
#[tauri::command]
fn quit(handle: AppHandle) {
    shutdown(&handle);
    handle.exit(0);
}

/// Stop a running encode (killing ffmpeg) and save any cursor log in progress.
fn shutdown(handle: &AppHandle) {
    scaler_core::cancel::request();
    if let Some(app) = handle.try_state::<App>() {
        let tracker = lock(&app.tracker).take();
        if let Some(t) = tracker {
            t.stop();
        }
        *lock(&app.watcher) = None;
    }
    record::shutdown(handle);
    replay::shutdown(handle);
}

// ---- watch folder ------------------------------------------------------------

#[tauri::command]
fn watch_start(folder: PathBuf, spec: JobSpec, app: State<'_, App>, handle: AppHandle) -> Res<WatchStatus> {
    let mut slot = lock(&app.watcher);
    *slot = None; // stop the old one first
    let w = Watcher::start(folder.clone(), spec, app.queue.clone(), handle)?;
    *slot = Some(w);
    Ok(WatchStatus { folder: Some(folder), error: None })
}

#[tauri::command]
fn watch_stop(app: State<'_, App>) {
    *lock(&app.watcher) = None;
}

#[tauri::command]
fn watch_set_spec(spec: JobSpec, app: State<'_, App>) {
    if let Some(w) = lock(&app.watcher).as_ref() {
        w.set_spec(spec);
    }
}

#[tauri::command]
fn watch_status(app: State<'_, App>) -> WatchStatus {
    WatchStatus { folder: lock(&app.watcher).as_ref().map(|w| w.folder.clone()), error: None }
}

/// Debug builds: SCALER_DEVTOOLS_PORT opens Chrome DevTools remote debugging for UI tests.
/// Every window must get the same browser arguments, or WebView2 refuses to create it.
pub(crate) fn dev_args<'a, R: tauri::Runtime, M: Manager<R>>(w: WebviewWindowBuilder<'a, R, M>) -> WebviewWindowBuilder<'a, R, M> {
    #[cfg(all(debug_assertions, windows))]
    if let Ok(port) = std::env::var("SCALER_DEVTOOLS_PORT") {
        return w.additional_browser_args(&format!("--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --remote-debugging-port={port}"));
    }
    w
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state != tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        return;
                    }
                    let clip = record::CLIP_HOTKEY.parse::<tauri_plugin_global_shortcut::Shortcut>().is_ok_and(|c| &c == shortcut);
                    if clip {
                        // While recording: mark the moment. Otherwise: save the instant replay.
                        let marked = app.try_state::<record::Rec>().is_some_and(|rec| record::mark(&rec));
                        if !marked {
                            replay::save(app);
                        }
                    } else {
                        let _ = app.emit_to("main", "rec-hotkey", ());
                    }
                })
                .build(),
        )
        .manage(record::Rec::default())
        .manage(editor::EditorState::default())
        .manage(library::LibraryState::default())
        .manage(replay::ReplayState::default())
        .setup(|a| {
            // Another program (or a second Scaler) may own the hotkey: record without it then.
            {
                use tauri_plugin_global_shortcut::GlobalShortcutExt;
                for key in [record::HOTKEY, record::CLIP_HOTKEY] {
                    if let Err(e) = a.global_shortcut().register(key) {
                        eprintln!("hotkey {key}: {e}");
                    }
                }
            }
            let handle = a.handle().clone();
            let queue = Queue::start(
                Box::new(move |u| match u {
                    Update::Job(v) => {
                        let _ = handle.emit("job", v);
                    }
                    Update::Progress { id, stage, progress } => {
                        let _ = handle.emit("job-progress", serde_json::json!({ "id": id, "stage": stage, "progress": progress }));
                    }
                }),
                Vec::new(),
            );
            a.manage(App { queue, tracker: Mutex::new(None), tracker_last: Arc::new(Mutex::new(None)), watcher: Mutex::new(None) });
            // Start as the small bar (the default), with the full window loaded but hidden.
            let as_bar = bar::starts_as_bar(a.handle());
            #[allow(unused_mut)]
            let mut window = WebviewWindowBuilder::new(a, "main", WebviewUrl::default())
                .title("NovaScreen")
                .inner_size(1200.0, 820.0)
                .min_inner_size(960.0, 640.0)
                .visible(!as_bar);
            #[cfg(debug_assertions)]
            if std::env::var_os("SCALER_HIDDEN").is_some() {
                window = window.visible(false); // automated UI tests
            }
            window = dev_args(window);
            window.build()?;
            if as_bar {
                bar::open(a.handle())?;
            }
            Ok(())
        })
        .on_window_event(|window, event| if window.label() == "main" { match event {
            WindowEvent::DragDrop(DragDropEvent::Enter { .. }) => {
                let _ = window.emit("drop-hover", true);
            }
            WindowEvent::DragDrop(DragDropEvent::Leave) => {
                let _ = window.emit("drop-hover", false);
            }
            WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                let _ = window.emit("drop-hover", false);
                let _ = window.emit("files-dropped", paths);
            }
            WindowEvent::CloseRequested { api, .. } => {
                // Closing would stop the running job: let the page ask first.
                if window.try_state::<App>().is_some_and(|app| app.queue.busy()) {
                    api.prevent_close();
                    let _ = window.emit("confirm-close", ());
                }
            }
            WindowEvent::Destroyed => shutdown(window.app_handle()),
            _ => {}
        }})
        .invoke_handler(tauri::generate_handler![
            doctor,
            data_dir,
            clip_key_status,
            clip_key_set,
            add_files,
            list_jobs,
            cancel_job,
            retry_job,
            remove_jobs,
            pick_files,
            pick_folder,
            reveal,
            open_path,
            monitors,
            tracker_start,
            tracker_stop,
            tracker_status,
            watch_start,
            watch_stop,
            watch_set_spec,
            watch_status,
            quit,
            record::rec_sources,
            record::rec_windows,
            record::rec_thumbnail,
            record::rec_status,
            record::rec_start,
            record::rec_stop,
            record::rec_mark,
            record::rec_pick_region,
            record::rec_region_done,
            bar::bar_start_get,
            bar::bar_start_set,
            bar::bar_open_app,
            bar::bar_quit,
            bar::bar_visible,
            bar::bar_fit,
            editor::editor_open,
            editor::editor_auto_zooms,
            editor::editor_camera,
            editor::editor_peaks,
            editor::editor_save,
            editor::editor_proxy,
            library::library_list,
            library::library_thumb,
            library::library_trash,
            replay::replay_set,
            replay::replay_status,
            replay::replay_save,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the NovaScreen app");
}

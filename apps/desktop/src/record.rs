//! The built-in screen recorder's commands, its floating control bar ("hud" window,
//! hidden from the recording) and the area picker ("region" window).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use scaler_capture::input::{self, Monitor};
use scaler_capture::screen::{self, Devices, RecEvent, RecordOptions, ScreenRecorder, WindowInfo};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State, WebviewUrl, WebviewWindowBuilder};

use crate::{Res, lock};

/// The hotkey that starts and stops recording from anywhere.
pub const HOTKEY: &str = "CommandOrControl+Shift+F9";

/// The hotkey that marks the last moments of a recording as worth a clip.
pub const CLIP_HOTKEY: &str = "CommandOrControl+Shift+F10";

#[derive(Default)]
pub struct Rec {
    recorder: Mutex<Option<ScreenRecorder>>,
    last: Arc<Mutex<Option<RecEvent>>>,
    /// Started with the hotkey: no recording bar, and the app stays out of the way (a game
    /// keeps the screen) when it starts and stops.
    quiet: Arc<AtomicBool>,
}

#[derive(Serialize)]
pub struct Sources {
    monitors: Vec<Monitor>,
    windows: Vec<WindowInfo>,
    devices: Devices,
    nvenc: bool,
    folder: Option<PathBuf>,
}

/// Everything the Record page offers: monitors, windows, microphones, cameras.
#[tauri::command]
pub async fn rec_sources(handle: AppHandle) -> Sources {
    input::init();
    let devices = tauri::async_runtime::spawn_blocking(screen::devices).await.unwrap_or_default();
    let nvenc = tauri::async_runtime::spawn_blocking(screen::nvenc_available).await.unwrap_or(false);
    Sources {
        monitors: input::monitors(),
        windows: screen::windows(),
        devices,
        nvenc,
        folder: handle.path().video_dir().ok().map(|d| d.join("Scaler")),
    }
}

#[tauri::command]
pub fn rec_windows() -> Vec<WindowInfo> {
    screen::windows()
}

/// A small picture of a screen (`monitor`) or a window (`window`, its handle) for the
/// source picker: a PNG data URL, or None (minimized window, nothing to copy).
#[tauri::command]
pub async fn rec_thumbnail(monitor: Option<usize>, window: Option<String>, width: Option<u32>) -> Option<String> {
    let w = width.unwrap_or(480).clamp(64, 1280);
    tauri::async_runtime::spawn_blocking(move || match (monitor, window) {
        (Some(i), _) => input::monitors().get(i).and_then(|m| scaler_capture::thumb::monitor(m.rect, w)),
        (None, Some(h)) => h.parse().ok().and_then(|h| scaler_capture::thumb::window(h, w)),
        _ => None,
    })
    .await
    .ok()
    .flatten()
}

#[derive(Serialize)]
pub struct RecStatus {
    running: bool,
    last: Option<RecEvent>,
}

#[tauri::command]
pub fn rec_status(rec: State<'_, Rec>) -> RecStatus {
    RecStatus { running: lock(&rec.recorder).as_ref().is_some_and(ScreenRecorder::is_running), last: lock(&rec.last).clone() }
}

#[tauri::command]
pub async fn rec_start(opts: RecordOptions, minimize: bool, quiet: Option<bool>, rec: State<'_, Rec>, handle: AppHandle) -> Res<PathBuf> {
    let quiet = quiet.unwrap_or(false);
    let mut slot = lock(&rec.recorder);
    if slot.as_ref().is_some_and(ScreenRecorder::is_running) {
        return Err("already recording".into());
    }
    let hud_monitor = match &opts.source {
        screen::Source::Monitor { index } => Some(*index),
        screen::Source::Area { monitor, .. } => Some(*monitor),
        screen::Source::Window { .. } => None,
    };
    // Out of the way before the first frame.
    // (Not when it is hidden behind the launch bar: minimizing would put it on the taskbar.)
    if minimize && !quiet && let Some(w) = handle.get_webview_window("main").filter(|w| w.is_visible().unwrap_or(false)) {
        let _ = w.minimize();
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    // Instant replay waits while a full recording runs.
    crate::replay::pause(&handle);
    rec.quiet.store(quiet, Ordering::Relaxed);
    let last = rec.last.clone();
    let h = handle.clone();
    *lock(&last) = None;
    let started = ScreenRecorder::start(opts, move |e| {
        let done = matches!(e, RecEvent::Saved { .. } | RecEvent::Failed { .. });
        let take = match &e {
            RecEvent::Saved { path, .. } => Some(path.clone()),
            _ => None,
        };
        let _ = h.emit("rec", &e);
        *lock(&last) = Some(e);
        if done {
            let h = h.clone();
            let _ = h.clone().run_on_main_thread(move || finished(&h, take));
        }
    });
    let r = match started {
        Ok(r) => r,
        Err(e) => {
            if quiet {
                crate::sound::play(crate::sound::Cue::Error);
            } else {
                finished_window(&handle);
            }
            crate::replay::resume(&handle);
            return Err(e);
        }
    };
    let path = r.path.clone();
    *slot = Some(r);
    drop(slot);

    if quiet {
        crate::sound::play(crate::sound::Cue::Start);
    } else if let Err(e) = open_hud(&handle, hud_monitor) {
        eprintln!("recording bar: {e}");
    }
    Ok(path)
}

/// Mark the moment just recorded as worth a clip. False when nothing is recording.
#[tauri::command]
pub fn rec_mark(rec: State<'_, Rec>) -> bool {
    mark(&rec)
}

pub fn mark(rec: &Rec) -> bool {
    match lock(&rec.recorder).as_ref() {
        Some(r) if r.is_running() => {
            r.mark(); // the "rec" event (kind "marked") confirms it
            true
        }
        _ => false,
    }
}

/// Finish the recording. Returns at once; the "rec" event reports the saved file.
#[tauri::command]
pub fn rec_stop(rec: State<'_, Rec>) {
    if let Some(r) = lock(&rec.recorder).as_ref().filter(|r| r.is_running()) {
        if rec.quiet.load(Ordering::Relaxed) {
            crate::sound::play(crate::sound::Cue::Stop);
        }
        r.request_stop();
    }
}

/// After saving (or failing): the bar goes away and Scaler comes back.
/// `take`: the saved file, when there is one.
fn finished(handle: &AppHandle, take: Option<PathBuf>) {
    if let Some(w) = handle.get_webview_window("hud") {
        let _ = w.close();
    }
    crate::replay::resume(handle);
    let quiet = handle.try_state::<Rec>().is_some_and(|r| r.quiet.swap(false, Ordering::Relaxed));
    if quiet {
        // Started with the hotkey: stay out of the way (the Library shows the new file).
        if take.is_none() {
            crate::sound::play(crate::sound::Cue::Error);
        }
        if let Some(rec) = handle.try_state::<Rec>() {
            let done = lock(&rec.recorder).take();
            drop(done);
        }
        return;
    }
    // Recorded from the launch bar: the full app takes over, with the take in the editor.
    if handle.get_webview_window(crate::bar::LABEL).is_some() {
        if let Some(p) = take {
            let _ = handle.emit_to("main", "bar-take", p);
        }
        crate::bar::close(handle);
    }
    finished_window(handle);
    if let Some(rec) = handle.try_state::<Rec>() {
        let done = lock(&rec.recorder).take();
        drop(done); // the thread has finished; this only joins it
    }
}

fn finished_window(handle: &AppHandle) {
    if let Some(w) = handle.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Stop on quit, keeping what was recorded.
pub fn shutdown(handle: &AppHandle) {
    if let Some(rec) = handle.try_state::<Rec>() {
        let r = lock(&rec.recorder).take();
        if let Some(r) = r {
            r.stop();
        }
    }
}

/// The small bar with the timer and the stop button, at the top of the recorded monitor.
/// Content protection keeps it out of the recording.
fn open_hud(handle: &AppHandle, monitor: Option<usize>) -> tauri::Result<()> {
    if let Some(w) = handle.get_webview_window("hud") {
        let _ = w.close();
    }
    let monitors = input::monitors();
    let m = monitor
        .and_then(|i| monitors.get(i))
        .or_else(|| monitors.iter().find(|m| m.primary))
        .or(monitors.first())
        .copied();
    let w = crate::dev_args(WebviewWindowBuilder::new(handle, "hud", WebviewUrl::default()))
        .title("NovaScreen recording")
        .initialization_script("window.__SCALER_VIEW__ = 'hud';")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .content_protected(true)
        .focused(false)
        .visible(false)
        .build()?;
    let scale = w.scale_factor().unwrap_or(1.0);
    let (bw, bh) = ((360.0 * scale) as u32, (56.0 * scale) as u32);
    w.set_size(PhysicalSize::new(bw, bh))?;
    if let Some(m) = m {
        let x = m.rect.left + (m.rect.width as i32 - bw as i32) / 2;
        w.set_position(PhysicalPosition::new(x, m.rect.top + (16.0 * scale) as i32))?;
    }
    w.show()?;
    Ok(())
}

// ---- area picker ------------------------------------------------------------------------

/// Cover a monitor with a see-through window where the area to record is dragged out.
/// The page reports back with `rec_region_done`.
#[tauri::command]
pub async fn rec_pick_region(monitor: usize, handle: AppHandle) -> Res<()> {
    input::init();
    let m = *input::monitors().get(monitor).ok_or("that monitor is not connected")?;
    if let Some(w) = handle.get_webview_window("region") {
        let _ = w.close();
    }
    let w = crate::dev_args(WebviewWindowBuilder::new(&handle, "region", WebviewUrl::default()))
        .title("Select an area")
        .initialization_script(format!("window.__SCALER_VIEW__ = 'region'; window.__SCALER_MONITOR__ = {monitor};"))
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .build()
        .map_err(|e| e.to_string())?;
    w.set_position(PhysicalPosition::new(m.rect.left, m.rect.top)).map_err(|e| e.to_string())?;
    w.set_size(PhysicalSize::new(m.rect.width, m.rect.height)).map_err(|e| e.to_string())?;
    w.show().map_err(|e| e.to_string())?;
    let _ = w.set_focus();
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Area {
    monitor: usize,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

/// From the area picker: the chosen area (physical pixels in the monitor), or none if cancelled.
#[tauri::command]
pub async fn rec_region_done(area: Option<Area>, handle: AppHandle) -> Res<()> {
    let _ = handle.emit("region-picked", &area);
    if let Some(w) = handle.get_webview_window("region") {
        let _ = w.close();
    }
    if let Some(w) = handle.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    Ok(())
}

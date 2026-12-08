//! The launch bar (window "bar"): Scaler can start as a small floating bar at the bottom
//! of the screen, with what to record, the devices, REC and a button for the full app.
//! Windows keeps it out of recordings (content protection). It grows upward while one of
//! its menus is open (a transparent window would still catch clicks on what is behind it).

use std::path::PathBuf;

use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

use crate::Res;

pub const LABEL: &str = "bar";
/// The bar's size, in logical pixels, with no menu open.
const W: f64 = 860.0;
const H: f64 = 84.0;
/// Space between the bar and the bottom of the screen's work area (above the taskbar).
const MARGIN: f64 = 28.0;

fn flag_path(h: &AppHandle) -> Option<PathBuf> {
    h.path().app_config_dir().ok().map(|d| d.join("start-as-bar"))
}

/// Whether Scaler starts as the bar (the default) rather than the full window.
pub fn starts_as_bar(h: &AppHandle) -> bool {
    flag_path(h).and_then(|p| std::fs::read_to_string(p).ok()).is_none_or(|s| s.trim() != "0")
}

#[tauri::command]
pub fn bar_start_get(handle: AppHandle) -> bool {
    starts_as_bar(&handle)
}

#[tauri::command]
pub fn bar_start_set(on: bool, handle: AppHandle) -> Res<()> {
    let p = flag_path(&handle).ok_or("no settings folder")?;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(p, if on { "1" } else { "0" }).map_err(|e| e.to_string())
}

/// Opens the bar at the bottom middle of the primary screen.
pub fn open(handle: &AppHandle) -> tauri::Result<()> {
    if let Some(w) = handle.get_webview_window(LABEL) {
        w.show()?;
        return w.set_focus();
    }
    let w = crate::dev_args(WebviewWindowBuilder::new(handle, LABEL, WebviewUrl::default()))
        .title("Castwell")
        .initialization_script("window.__SCALER_VIEW__ = 'bar';")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .content_protected(true)
        .visible(false)
        .build()?;
    let scale = w.scale_factor().unwrap_or(1.0);
    let (bw, bh) = ((W * scale) as u32, (H * scale) as u32);
    w.set_size(PhysicalSize::new(bw, bh))?;
    if let Some(m) = w.primary_monitor()? {
        let a = m.work_area();
        let x = a.position.x + (a.size.width as i32 - bw as i32) / 2;
        let y = a.position.y + a.size.height as i32 - bh as i32 - (MARGIN * scale) as i32;
        w.set_position(PhysicalPosition::new(x, y))?;
    }
    #[cfg(debug_assertions)]
    if std::env::var_os("SCALER_HIDDEN").is_some() {
        return Ok(()); // automated UI tests
    }
    w.show()
}

/// Open the main app in the requested mode and close the launch bar.
#[tauri::command]
pub fn bar_open_app(fullscreen: bool, handle: AppHandle) -> Res<()> {
    let w = handle.get_webview_window("main").ok_or("no main window")?;
    w.unminimize().map_err(|e| e.to_string())?;
    w.set_fullscreen(fullscreen).map_err(|e| e.to_string())?;
    if !fullscreen && w.is_maximized().map_err(|e| e.to_string())? {
        w.unmaximize().map_err(|e| e.to_string())?;
    }
    w.show().map_err(|e| e.to_string())?;
    w.set_focus().map_err(|e| e.to_string())?;
    close(&handle);
    Ok(())
}

pub fn close(handle: &AppHandle) {
    if let Some(w) = handle.get_webview_window(LABEL) {
        let _ = w.close();
    }
}

/// The bar's close button: quit Scaler (the main window is hidden while the bar shows).
#[tauri::command]
pub fn bar_quit(handle: AppHandle) {
    handle.exit(0);
}

/// Hide or show the bar (hidden while recording: the recording bar takes over).
#[tauri::command]
pub fn bar_visible(visible: bool, handle: AppHandle) {
    if let Some(w) = handle.get_webview_window(LABEL) {
        let _ = if visible { w.show() } else { w.hide() };
    }
}

/// Make the window `height` logical pixels tall, keeping its bottom edge where it is
/// (menus open upward).
#[tauri::command]
pub fn bar_fit(height: f64, handle: AppHandle) -> Res<()> {
    let w = handle.get_webview_window(LABEL).ok_or("no bar")?;
    let scale = w.scale_factor().map_err(|e| e.to_string())?;
    let pos = w.outer_position().map_err(|e| e.to_string())?;
    let size = w.outer_size().map_err(|e| e.to_string())?;
    let nh = (height.max(H) * scale) as u32;
    let bottom = pos.y + size.height as i32;
    w.set_size(PhysicalSize::new(size.width, nh)).map_err(|e| e.to_string())?;
    w.set_position(PhysicalPosition::new(pos.x, bottom - nh as i32)).map_err(|e| e.to_string())
}

//! The editor's commands: open a recording (facts, clicks, automatic zooms, saved edits),
//! the camera path for the live preview (the same code the export uses), audio peaks for
//! the waveform, saving edits, and a preview copy for videos the webview cannot play.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

use scaler_core::CursorLog;
use scaler_core::edit::{Edit, ZoomEdit};
use scaler_core::probe;
use scaler_core::zoom::{self, ZoomSettings};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{Res, lock};

#[derive(Default)]
pub struct EditorState {
    /// The open recording's cursor log, so the preview does not re-read it on every change.
    log: Mutex<Option<(PathBuf, Option<CursorLog>)>>,
}

impl EditorState {
    fn log_for(&self, path: &Path) -> Option<CursorLog> {
        let mut slot = lock(&self.log);
        if let Some((p, l)) = slot.as_ref()
            && p == path
        {
            return l.clone();
        }
        let l = CursorLog::find_for(path).and_then(|p| CursorLog::load(&p).ok());
        *slot = Some((path.to_path_buf(), l.clone()));
        l
    }
}

#[derive(Serialize)]
pub struct EditorData {
    path: PathBuf,
    width: u32,
    height: u32,
    fps: f64,
    duration: f64,
    codec: String,
    has_audio: bool,
    /// The webview can play the file itself (H.264 / VP9 / AV1); otherwise use `editor_proxy`.
    playable: bool,
    has_cursor: bool,
    /// (seconds, x, y) with x, y from 0 to 1.
    clicks: Vec<(f64, f64, f64)>,
    /// The recording has no cursor in its picture: the preview draws it from `moves` and `shapes`.
    cursor_drawn: bool,
    /// (seconds, x, y) with x, y from 0 to 1; only when `cursor_drawn`.
    moves: Vec<(f64, f64, f64)>,
    /// (seconds, shape: 0 arrow, 1 text, 2 hand, 3 hidden); only when `cursor_drawn`.
    shapes: Vec<(f64, u8)>,
    auto_zooms: Vec<ZoomEdit>,
    saved: Option<Edit>,
}

fn no_window(mut c: Command) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

#[tauri::command]
pub async fn editor_open(path: PathBuf, zoom: ZoomSettings, state: State<'_, EditorState>) -> Res<EditorData> {
    let p = path.clone();
    let info = tauri::async_runtime::spawn_blocking(move || probe::probe(&p)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
    lock(&state.log).take(); // re-read the log: it may have changed since last time
    let log = state.log_for(&path);
    let clicks = log
        .as_ref()
        .map(|l| {
            l.clicks
                .iter()
                .map(|c| {
                    let (x, y) = l.normalise(c.1, c.2);
                    (c.0 as f64 / 1000.0 - zoom.offset_s, x, y)
                })
                .collect()
        })
        .unwrap_or_default();
    let auto_zooms = log.as_ref().map(|l| zoom::plan(l, &zoom).iter().map(ZoomEdit::from).collect()).unwrap_or_default();
    let drawn = log.as_ref().filter(|l| l.drawn);
    let moves = drawn
        .map(|l| {
            l.moves
                .iter()
                .map(|m| {
                    let (x, y) = l.normalise(m.1, m.2);
                    (m.0 as f64 / 1000.0 - zoom.offset_s, x, y)
                })
                .collect()
        })
        .unwrap_or_default();
    let shapes = drawn.map(|l| l.shapes.iter().map(|s| (s.0 as f64 / 1000.0 - zoom.offset_s, s.1)).collect()).unwrap_or_default();
    let codec = info.video_codec.to_ascii_lowercase();
    Ok(EditorData {
        playable: matches!(codec.as_str(), "h264" | "vp9" | "vp8" | "av1"),
        codec,
        width: info.width,
        height: info.height,
        fps: info.fps,
        duration: info.duration_s,
        has_audio: info.has_audio(),
        has_cursor: log.is_some(),
        clicks,
        cursor_drawn: drawn.is_some(),
        moves,
        shapes,
        auto_zooms,
        saved: Edit::load_for(&path),
        path,
    })
}

/// The zooms the clicks give with these settings.
#[tauri::command]
pub fn editor_auto_zooms(path: PathBuf, zoom: ZoomSettings, state: State<'_, EditorState>) -> Vec<ZoomEdit> {
    state.log_for(&path).map(|l| zoom::plan(&l, &zoom).iter().map(ZoomEdit::from).collect()).unwrap_or_default()
}

/// The camera at `fps` over the whole recording (source time), as fractions of the frame:
/// x, y, width, height. `aspect` is the preview's view shape.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn editor_camera(
    path: PathBuf,
    zoom: ZoomSettings,
    zooms: Vec<ZoomEdit>,
    aspect: f64,
    width: f64,
    height: f64,
    duration: f64,
    fps: f64,
    state: State<'_, EditorState>,
) -> Res<Vec<[f32; 4]>> {
    let log = state.log_for(&path).unwrap_or_else(|| CursorLog::new(scaler_core::cursor::Rect { left: 0, top: 0, width: width as u32, height: height as u32 }));
    let segs: Vec<zoom::Segment> = Edit { zooms: Some(zooms), ..Edit::default() }.segments().unwrap_or_default();
    let fps = fps.clamp(10.0, 60.0);
    let frames = (duration * fps).ceil() as usize + 1;
    let cams = tauri::async_runtime::spawn_blocking(move || zoom::camera_path(&log, width, height, aspect, fps, frames, &|t| t, &segs, &zoom))
        .await
        .map_err(|e| e.to_string())?;
    Ok(cams.iter().map(|c| [(c.x / width) as f32, (c.y / height) as f32, (c.w / width) as f32, (c.h / height) as f32]).collect())
}

/// Loudness of the first audio track, one value (0-255) per 20 ms, for the waveform.
#[tauri::command]
pub async fn editor_peaks(path: PathBuf) -> Res<Vec<u8>> {
    tauri::async_runtime::spawn_blocking(move || -> Res<Vec<u8>> {
        let p = path.to_str().ok_or("path is not valid UTF-8")?.to_owned();
        let mut child = no_window(Command::new("ffmpeg"))
            .args(["-hide_banner", "-v", "error", "-i", &p, "-map", "0:a:0", "-ac", "1", "-ar", "4000", "-f", "s16le", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("could not start ffmpeg: {e}"))?;
        let mut out = child.stdout.take().ok_or("no output")?;
        let mut peaks = Vec::new();
        let mut buf = vec![0u8; 160]; // 80 samples = 20 ms at 4 kHz
        while out.read_exact(&mut buf).is_ok() {
            let m = buf.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b).unsigned_abs()).max().unwrap_or(0);
            // Square root: quiet speech still shows.
            peaks.push(((m as f64 / 32768.0).sqrt() * 255.0).round() as u8);
        }
        let _ = child.wait();
        Ok(peaks)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn editor_save(path: PathBuf, edit: Edit) -> Res<()> {
    edit.save_for(&path).map_err(|e| e.to_string())
}

/// A small H.264 copy of the recording for the preview, for codecs the webview cannot
/// play (HEVC from OBS, for example). Cached; progress comes as "editor-proxy" events (0-1).
#[tauri::command]
pub async fn editor_proxy(path: PathBuf, duration: f64, handle: AppHandle) -> Res<PathBuf> {
    let dir = handle.path().app_cache_dir().map_err(|e| e.to_string())?.join("previews");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    let stamp = meta.modified().ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        path.hash(&mut h);
        stamp.hash(&mut h);
        meta.len().hash(&mut h);
        h.finish()
    };
    let out = dir.join(format!("{key:016x}.mp4"));
    if out.exists() {
        return Ok(out);
    }
    let part = dir.join(format!("{key:016x}.part.mp4"));
    let (src, dst) = (path.to_str().ok_or("path is not valid UTF-8")?.to_owned(), part.to_str().ok_or("bad cache path")?.to_owned());
    let h = handle.clone();
    tauri::async_runtime::spawn_blocking(move || -> Res<()> {
        let nvenc = scaler_capture::screen::nvenc_available();
        let mut a: Vec<String> = ["-hide_banner", "-v", "error", "-nostats", "-y", "-progress", "pipe:1", "-i"].map(String::from).to_vec();
        a.push(src);
        a.extend(["-map", "0:v:0", "-map", "0:a:0?", "-vf", "scale=-2:'min(720,ih)'", "-c:a", "aac", "-b:a", "128k"].map(String::from));
        if nvenc {
            a.extend(["-c:v", "h264_nvenc", "-preset", "p2", "-cq", "28"].map(String::from));
        } else {
            a.extend(["-c:v", "libx264", "-preset", "veryfast", "-crf", "26"].map(String::from));
        }
        a.extend(["-g", "30", "-pix_fmt", "yuv420p", "-movflags", "+faststart"].map(String::from));
        a.push(dst);
        let mut child = no_window(Command::new("ffmpeg")).args(&a).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
        if let Some(o) = child.stdout.take() {
            for line in BufReader::new(o).lines().map_while(Result::ok) {
                if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.trim().parse::<f64>().ok()) {
                    let _ = h.emit("editor-proxy", (us / 1e6 / duration.max(0.1)).clamp(0.0, 1.0));
                }
            }
        }
        let status = child.wait().map_err(|e| e.to_string())?;
        if status.success() { Ok(()) } else { Err("could not make a preview copy".into()) }
    })
    .await
    .map_err(|e| e.to_string())??;
    std::fs::rename(&part, &out).map_err(|e| e.to_string())?;
    Ok(out)
}

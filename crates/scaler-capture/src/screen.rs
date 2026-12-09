//! The built-in screen recorder, so recording does not need OBS.
//!
//! ffmpeg records the picture with Windows Graphics Capture (`gfxcapture`: a whole
//! monitor, an area of one, or a single window) and encodes it with NVENC, together with
//! the microphone and optionally a camera overlay (DirectShow). System audio cannot come
//! through DirectShow, so it is captured beside ffmpeg with WASAPI loopback and mixed in
//! when the recording stops. The cursor is logged at the same time and saved as
//! `<name>.cursor.json`, exactly like the OBS tracker does, for auto-zoom.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use scaler_core::cursor::Rect;
use serde::{Deserialize, Serialize};

use crate::Recorder;
use crate::input::{self, Poller};

const TICK: Duration = Duration::from_millis(8);

// ---- what can be recorded -------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    /// A whole monitor (index as in `input::monitors()`).
    Monitor { index: usize },
    /// An area of a monitor, in physical pixels relative to its top-left corner.
    Area { monitor: usize, x: u32, y: u32, width: u32, height: u32 },
    /// One window. `hwnd` is a string because JavaScript numbers cannot hold every handle.
    Window { hwnd: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct WindowInfo {
    pub hwnd: String,
    pub title: String,
    pub exe: String,
    pub minimized: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Devices {
    pub microphones: Vec<String>,
    pub cameras: Vec<String>,
    /// The default playback device, whose sound "system audio" records.
    pub speaker: Option<String>,
    pub speakers: Vec<String>,
}

/// Playback devices from WASAPI, and microphones and cameras as DirectShow names them.
pub fn devices() -> Devices {
    use cpal::traits::{DeviceTrait, HostTrait};

    let host = cpal::default_host();
    let speaker = host.default_output_device().and_then(|device| device.name().ok());
    let mut speakers: Vec<_> = host.output_devices().into_iter().flatten()
        .filter_map(|device| device.name().ok())
        .collect();
    speakers.sort_unstable();
    speakers.dedup();
    let mut d = Devices { speaker, speakers, ..Default::default() };
    let Ok(out) = no_window(Command::new("ffmpeg"))
        .args(["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"])
        .stdin(Stdio::null())
        .output()
    else {
        return d;
    };
    let text = String::from_utf8_lossy(&out.stderr);
    for line in text.lines() {
        // [in#0 @ 0x...] "Microphone (USB Mic)" (audio)
        let Some(start) = line.find('"') else { continue };
        let rest = &line[start + 1..];
        let Some(end) = rest.find('"') else { continue };
        let (name, kind) = (&rest[..end], &rest[end + 1..]);
        if kind.contains("(audio)") {
            d.microphones.push(name.to_owned());
        } else if kind.contains("(video)") {
            d.cameras.push(name.to_owned());
        }
    }
    d
}

/// Whether ffmpeg can encode with NVENC on this machine (checked once).
pub fn nvenc_available() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        no_window(Command::new("ffmpeg"))
            .args(["-hide_banner", "-v", "error", "-f", "lavfi", "-i", "color=s=256x256:d=0.1", "-frames:v", "1", "-c:v", "h264_nvenc", "-f", "null", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    })
}

// ---- options and events ---------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct RecordOptions {
    pub source: Source,
    /// DirectShow microphone name; `None` records no microphone.
    pub microphone: Option<String>,
    /// DirectShow camera name, shown in the bottom-right corner; `None` for no camera.
    pub camera: Option<String>,
    pub system_audio: bool,
    /// Explicit playback device name; `None` follows the Windows default.
    #[serde(default)]
    pub system_audio_device: Option<String>,
    pub fps: u32,
    pub folder: PathBuf,
    /// Leave the cursor out of the picture: exports draw it from the cursor log, in the
    /// size the look asks for (or not at all).
    #[serde(default)]
    pub draw_cursor: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecEvent {
    /// `marks`: how many moments were marked with the clip hotkey so far.
    Recording { path: PathBuf, elapsed_s: f64, bytes: u64, marks: usize },
    /// The clip hotkey was pressed: the moment before `elapsed_s` becomes a clip in exports.
    Marked { elapsed_s: f64, marks: usize },
    /// Stopping: ffmpeg finishes the file, system audio is mixed in.
    Finishing,
    Saved { path: PathBuf, cursor: Option<PathBuf>, duration_s: f64, warning: Option<String> },
    Failed { error: String },
}

// ---- the recorder -----------------------------------------------------------------------

/// A running recording. `stop` finishes it; dropping it does too.
pub struct ScreenRecorder {
    stop: Arc<AtomicBool>,
    /// Clip hotkey presses asked for; the recording thread logs them.
    marks: Arc<AtomicUsize>,
    thread: Option<JoinHandle<()>>,
    pub path: PathBuf,
}

impl ScreenRecorder {
    pub fn start(opts: RecordOptions, on_event: impl FnMut(RecEvent) + Send + 'static) -> Result<ScreenRecorder, String> {
        input::init();
        std::fs::create_dir_all(&opts.folder).map_err(|e| format!("cannot create {}: {e}", opts.folder.display()))?;
        let plan = Plan::new(&opts)?;
        let path = plan.final_path.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let marks = Arc::new(AtomicUsize::new(0));

        // System audio first, so it is already running when the first frame arrives.
        let system = if opts.system_audio {
            Some(Loopback::start(&plan.sys_path, opts.system_audio_device.clone())?)
        } else {
            None
        };

        let mut child = no_window(Command::new("ffmpeg"))
            .args(&plan.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("could not start ffmpeg: {e}"))?;
        let spawned = Instant::now();
        let stdin = child.stdin.take();
        let progress = read_progress(child.stdout.take());
        let stderr = keep_tail(child.stderr.take());

        let s = stop.clone();
        let m = marks.clone();
        let thread = std::thread::Builder::new()
            .name("screen-recorder".into())
            .spawn(move || {
                let job = Job { plan, child, stdin, progress, stderr, system, spawned };
                job.run(&s, &m, on_event)
            })
            .map_err(|e| e.to_string())?;
        Ok(ScreenRecorder { stop, marks, thread: Some(thread), path })
    }

    pub fn is_running(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }

    /// Finish the recording (returns once the file is saved).
    pub fn stop(mut self) {
        self.shutdown();
    }

    /// Mark the moment just recorded as worth a clip (the clip hotkey).
    pub fn mark(&self) {
        self.marks.fetch_add(1, Ordering::Relaxed);
    }

    /// Ask the recording to finish without waiting for it.
    pub fn request_stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for ScreenRecorder {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// The ffmpeg command and file names for one recording.
struct Plan {
    args: Vec<String>,
    /// The cursor log's area, in screen coordinates.
    area: Rect,
    /// ffmpeg writes here; the final file appears when everything is done.
    part_path: PathBuf,
    final_path: PathBuf,
    sys_path: PathBuf,
    has_mic: bool,
    /// The picture has no cursor (`RecordOptions::draw_cursor`).
    draw_cursor: bool,
}

impl Plan {
    fn new(o: &RecordOptions) -> Result<Plan, String> {
        let fps = o.fps.clamp(10, 60);
        let (capture, area) = capture_filter(&o.source, fps, !o.draw_cursor)?;

        let stamp = timestamp();
        let mut final_path = o.folder.join(format!("NovaScreen {stamp}.mkv"));
        let mut n = 2;
        while final_path.exists() {
            final_path = o.folder.join(format!("NovaScreen {stamp} ({n}).mkv"));
            n += 1;
        }
        let stem = final_path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let part_path = o.folder.join(format!("{stem}.part.mkv"));
        let sys_path = o.folder.join(format!("{stem}.system-audio.raw"));

        let mut a: Vec<String> = ["-hide_banner", "-nostats", "-y", "-progress", "pipe:1", "-stats_period", "0.5"].map(String::from).to_vec();
        let mut inputs = 0;
        let mic = o.microphone.as_ref().filter(|m| !m.is_empty());
        if let Some(m) = mic {
            a.extend(["-f", "dshow", "-audio_buffer_size", "50", "-i"].map(String::from));
            a.push(format!("audio={m}"));
            inputs += 1;
        }
        let cam_input = o.camera.as_ref().filter(|c| !c.is_empty()).map(|c| {
            a.extend(["-f", "dshow", "-rtbufsize", "128M", "-i"].map(String::from));
            a.push(format!("video={c}"));
            inputs += 1;
            inputs - 1
        });

        // Capture on the GPU, convert to BT.709 limited range on the CPU (NVENC's own
        // conversion of BGRA tags the stream as full-range RGB, which players show wrong).
        let mut graph = format!("{capture},hwdownload,format=bgra");
        if let Some(i) = cam_input {
            let cam_h = (area.height / 4).max(120) / 2 * 2;
            let margin = (area.height / 40).max(8);
            graph = format!(
                "{graph}[scr];[{i}:v]setpts=PTS-STARTPTS,scale=-2:{cam_h},format=bgra[cam];\
                 [scr][cam]overlay=x=W-w-{margin}:y=H-h-{margin}:eof_action=repeat:repeatlast=1"
            );
        }
        graph.push_str(",scale=out_color_matrix=bt709:out_range=tv:threads=8,format=nv12[v]");

        a.extend(["-filter_threads", "8", "-filter_complex"].map(String::from));
        a.push(graph);
        a.extend(["-map", "[v]"].map(String::from));
        if mic.is_some() {
            a.extend(["-map", "0:a"].map(String::from));
        }
        a.extend(["-r".into(), fps.to_string(), "-fps_mode".into(), "cfr".into()]);
        if nvenc_available() {
            a.extend(["-c:v", "h264_nvenc", "-preset", "p4", "-tune", "hq", "-rc", "vbr", "-cq", "19", "-b:v", "0"].map(String::from));
        } else {
            a.extend(["-c:v", "libx264", "-preset", "veryfast", "-crf", "18"].map(String::from));
        }
        a.extend(["-g".into(), (fps * 2).to_string()]);
        a.extend(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"].map(String::from));
        if mic.is_some() {
            a.extend(["-c:a", "aac", "-b:a", "160k"].map(String::from));
        }
        a.push(path_str(&part_path)?);

        Ok(Plan { args: a, area, part_path, final_path, sys_path, has_mic: mic.is_some(), draw_cursor: o.draw_cursor })
    }
}

/// The `gfxcapture` source for `source`, and the captured area in screen coordinates.
pub(crate) fn capture_filter(source: &Source, fps: u32, cursor: bool) -> Result<(String, Rect), String> {
    let common = format!("capture_cursor={}:max_framerate={fps}", cursor as u8);
    match source {
        Source::Monitor { index } => {
            let (h, m) = monitor_handle(*index)?;
            Ok((format!("gfxcapture=hmonitor={h}:{common}"), m))
        }
        Source::Area { monitor, x, y, width, height } => {
            let (h, m) = monitor_handle(*monitor)?;
            let x = (*x).min(m.width.saturating_sub(64));
            let y = (*y).min(m.height.saturating_sub(64));
            // Even sizes, at least 64 px, inside the monitor.
            let w = ((*width).clamp(64, m.width - x)) / 2 * 2;
            let hgt = ((*height).clamp(64, m.height - y)) / 2 * 2;
            let (cr, cb) = (m.width - x - w, m.height - y - hgt);
            let rect = Rect { left: m.left + x as i32, top: m.top + y as i32, width: w, height: hgt };
            Ok((format!("gfxcapture=hmonitor={h}:{common}:crop_left={x}:crop_top={y}:crop_right={cr}:crop_bottom={cb}"), rect))
        }
        Source::Window { hwnd } => {
            let h: u64 = hwnd.parse().map_err(|_| "bad window handle".to_string())?;
            let rect = windows::prepare(h)?;
            // A window that is resized keeps its first size (scaled into it); sizes rounded to even.
            Ok((format!("gfxcapture=hwnd={h}:{common}:width=-2:height=-2:resize_mode=scale_aspect"), rect))
        }
    }
}

fn monitor_handle(index: usize) -> Result<(u64, Rect), String> {
    input::monitor_handles()
        .into_iter()
        .nth(index)
        .ok_or_else(|| "that monitor is not connected".to_string())
}

/// The recording thread's state.
struct Job {
    plan: Plan,
    child: Child,
    stdin: Option<ChildStdin>,
    progress: Receiver<Progress>,
    stderr: Arc<Mutex<Vec<String>>>,
    system: Option<Loopback>,
    spawned: Instant,
}

#[derive(Default, Clone, Copy)]
pub(crate) struct Progress {
    pub(crate) out_time_s: f64,
    pub(crate) bytes: u64,
    pub(crate) at: Option<Instant>,
}

impl Job {
    fn run(mut self, stop: &AtomicBool, marks: &AtomicUsize, mut on_event: impl FnMut(RecEvent)) {
        let mut poller = Poller::new();
        let mut cursor = Recorder::start(self.plan.area, self.spawned);
        // Where the video's time 0 lies on our clock: the first progress report says
        // "this much video at this moment".
        let mut video_t0: Option<Instant> = None;
        let mut last = Progress::default();
        let mut last_emit = Instant::now() - Duration::from_secs(5);
        let mut marks_seen = 0;

        let exited_by_itself = loop {
            if stop.load(Ordering::Relaxed) {
                break false;
            }
            if let Ok(Some(_)) = self.child.try_wait() {
                break true;
            }
            loop {
                match self.progress.try_recv() {
                    Ok(p) => {
                        if video_t0.is_none() && p.out_time_s > 0.0 {
                            video_t0 = p.at.map(|at| at - Duration::from_secs_f64(p.out_time_s));
                        }
                        last = p;
                    }
                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
                }
            }
            let now = Instant::now();
            if let Some(s) = poller.poll() {
                cursor.sample(s, now);
            }
            let asked = marks.load(Ordering::Relaxed);
            if asked > marks_seen {
                marks_seen = asked;
                if cursor.mark(now) {
                    on_event(RecEvent::Marked { elapsed_s: last.out_time_s, marks: cursor.marks() });
                }
            }
            if now.duration_since(last_emit) >= Duration::from_millis(500) {
                on_event(RecEvent::Recording { path: self.plan.final_path.clone(), elapsed_s: last.out_time_s, bytes: last.bytes, marks: cursor.marks() });
                last_emit = now;
            }
            std::thread::sleep(TICK);
        };

        if exited_by_itself {
            if let Some(sys) = self.system.take() {
                let _ = sys.stop();
            }
            let _ = std::fs::remove_file(&self.plan.sys_path);
            let tail = self.stderr_tail();
            // A file that ffmpeg did write is still worth keeping.
            if video_t0.is_some() && std::fs::rename(&self.plan.part_path, &self.plan.final_path).is_ok() {
                on_event(RecEvent::Saved {
                    path: self.plan.final_path.clone(),
                    cursor: None,
                    duration_s: last.out_time_s,
                    warning: Some(format!("the recording stopped by itself: {tail}")),
                });
            } else {
                let _ = std::fs::remove_file(&self.plan.part_path);
                on_event(RecEvent::Failed { error: friendly_error(&tail) });
            }
            return;
        }

        on_event(RecEvent::Finishing);
        // "q" makes ffmpeg finish the file cleanly.
        if let Some(mut s) = self.stdin.take() {
            let _ = s.write_all(b"q\n");
            let _ = s.flush();
        }
        let system = self.system.take().map(|s| s.stop());
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        while let Ok(p) = self.progress.try_recv() {
            last = p;
        }

        if !self.plan.part_path.exists() || video_t0.is_none() {
            let _ = std::fs::remove_file(&self.plan.part_path);
            let _ = std::fs::remove_file(&self.plan.sys_path);
            on_event(RecEvent::Failed { error: friendly_error(&self.stderr_tail()) });
            return;
        }
        let t0 = video_t0.unwrap_or(self.spawned);

        // The cursor log as recorded (our clock); placed on the video's clock below.
        let raw = cursor.finish(self.plan.final_path.to_str().map(str::to_owned), self.plan.draw_cursor);
        // ffmpeg reports progress after the encoder's buffering, so `t0` comes out late and
        // everything logged would land early in the video (click rings before the click).
        // Measure the difference from the video itself: where the log moves the cursor, the
        // picture changes; with no cursor in the picture, where the app reacts to clicks.
        let on_video = shifted(&raw, t0, self.spawned);
        let lag = if self.plan.draw_cursor {
            scaler_core::sync::click_lag(&self.plan.part_path, &on_video)
        } else {
            scaler_core::sync::video_lag(&self.plan.part_path, &on_video)
        };
        let t0 = match lag {
            Ok(Some(lag)) => shift_instant(t0, -lag),
            _ => shift_instant(t0, -DEFAULT_LAG_S),
        };

        // Mix system audio in (or just give the file its name).
        let mut warning = None;
        match system {
            Some(Ok(sys)) if sys.frames > 0 => {
                let offset = signed_secs(sys.started, t0);
                if let Err(e) = mix_system_audio(&self.plan, &sys, offset) {
                    warning = Some(format!("system audio could not be added: {e}"));
                    let _ = std::fs::rename(&self.plan.part_path, &self.plan.final_path);
                } else {
                    let _ = std::fs::remove_file(&self.plan.part_path);
                }
            }
            other => {
                if let Some(Err(e)) = other {
                    warning = Some(format!("system audio was not recorded: {e}"));
                }
                if let Err(e) = std::fs::rename(&self.plan.part_path, &self.plan.final_path) {
                    on_event(RecEvent::Failed { error: format!("could not name the recording: {e}") });
                    return;
                }
            }
        }
        let _ = std::fs::remove_file(&self.plan.sys_path);

        // The cursor log, moved onto the video's clock.
        let log = shifted(&raw, t0, self.spawned);
        let cursor_path = scaler_core::CursorLog::sidecar_path(&self.plan.final_path);
        let cursor = log.save(&cursor_path).ok().map(|_| cursor_path);

        on_event(RecEvent::Saved { path: self.plan.final_path.clone(), cursor, duration_s: last.out_time_s, warning });
    }

    fn stderr_tail(&self) -> String {
        let lines = self.stderr.lock().map(|l| l.clone()).unwrap_or_default();
        let useful: Vec<&String> = lines.iter().filter(|l| !l.trim().is_empty()).collect();
        useful.iter().rev().take(3).rev().map(|s| s.trim()).collect::<Vec<_>>().join(" | ")
    }
}

/// When the video cannot tell (the cursor hardly moved): the lag measured with NVENC.
pub(crate) const DEFAULT_LAG_S: f64 = 0.55;

fn shift_instant(t: Instant, by_s: f64) -> Instant {
    let d = Duration::from_secs_f64(by_s.abs());
    if by_s >= 0.0 { t + d } else { t.checked_sub(d).unwrap_or(t) }
}

/// The log moved onto a clock that starts at `t0` (`spawned` is the log's own time 0).
fn shifted(raw: &scaler_core::CursorLog, t0: Instant, spawned: Instant) -> scaler_core::CursorLog {
    let mut log = raw.clone();
    // Times are ms since `spawned`; t0 may also be (a little) before it.
    let shift = signed_secs(t0, spawned) * 1000.0;
    let at = |t: u64| -> Option<u64> {
        let v = t as f64 - shift;
        (v >= 0.0).then_some(v.round() as u64)
    };
    log.moves = raw.moves.iter().filter_map(|&(t, x, y)| at(t).map(|t| (t, x, y))).collect();
    log.clicks = raw.clicks.iter().filter_map(|&(t, x, y)| at(t).map(|t| (t, x, y))).collect();
    log.keys = raw.keys.iter().filter_map(|&t| at(t)).collect();
    log.marks = raw.marks.iter().filter_map(|&t| at(t)).collect();
    // Shapes: the one showing when the video starts, then the changes.
    let before = raw.shapes.iter().rev().find(|&&(t, _)| at(t).is_none()).map(|&(_, s)| (0, s));
    log.shapes = before.into_iter().chain(raw.shapes.iter().filter_map(|&(t, s)| at(t).map(|t| (t, s)))).collect();
    log
}

/// `a - b` in seconds, negative when `a` is earlier.
fn signed_secs(a: Instant, b: Instant) -> f64 {
    if a >= b { a.duration_since(b).as_secs_f64() } else { -b.duration_since(a).as_secs_f64() }
}

pub(crate) fn friendly_error(tail: &str) -> String {
    if tail.is_empty() {
        return "ffmpeg stopped before recording anything".into();
    }
    if tail.contains("Could not find audio only device") || tail.contains("Could not find video device") || tail.contains("I/O error") {
        return format!("a microphone or camera could not be opened (unplugged, or used by another app?): {tail}");
    }
    tail.to_owned()
}

/// Add the system audio to the recording: mixed with the microphone, or as the only sound.
fn mix_system_audio(plan: &Plan, sys: &LoopbackResult, offset_s: f64) -> Result<(), String> {
    let mut a: Vec<String> = ["-hide_banner", "-v", "error", "-y", "-i"].map(String::from).to_vec();
    a.push(path_str(&plan.part_path)?);
    // The system audio started `offset_s` after the video (or before, when negative).
    if offset_s >= 0.0 {
        a.extend(["-itsoffset".into(), format!("{offset_s:.3}")]);
    } else {
        a.extend(["-ss".into(), format!("{:.3}", -offset_s)]);
    }
    a.extend(["-f".into(), "f32le".into(), "-ar".into(), sys.rate.to_string(), "-ac".into(), sys.channels.to_string(), "-i".into()]);
    a.push(path_str(&plan.sys_path)?);
    if plan.has_mic {
        // Track 1: the mix every player plays. Tracks 2 and 3: the microphone and the system
        // sound on their own, so an export can clean the voice without touching app sounds or
        // music, and set how loud they are (scaler-core audio.rs looks for these titles).
        a.extend(
            [
                "-filter_complex",
                "[0:a]asplit=2[m0][m1];[1:a]asplit=2[s0][s1];[m0][s0]amix=inputs=2:duration=first:normalize=0[a];[s1]apad[sys]",
                "-map", "0:v", "-map", "[a]", "-map", "[m1]", "-map", "[sys]", "-shortest",
                "-metadata:s:a:0", "title=Mix",
                "-metadata:s:a:1", "title=Microphone",
                "-metadata:s:a:2", "title=System sound",
                "-disposition:a:0", "default", "-disposition:a:1", "0", "-disposition:a:2", "0",
            ]
            .map(String::from),
        );
    } else {
        a.extend(["-filter_complex", "[1:a]apad[a]", "-map", "0:v", "-map", "[a]", "-shortest"].map(String::from));
    }
    a.extend(["-c:v", "copy", "-c:a", "aac", "-b:a", "192k"].map(String::from));
    a.push(path_str(&plan.final_path)?);
    let out = no_window(Command::new("ffmpeg")).args(&a).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let _ = std::fs::remove_file(&plan.final_path);
        Err(String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("ffmpeg failed").to_owned())
    }
}

// ---- ffmpeg plumbing ------------------------------------------------------------------

pub(crate) fn no_window(mut c: Command) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

pub(crate) fn path_str(p: &Path) -> Result<String, String> {
    p.to_str().map(str::to_owned).ok_or_else(|| format!("path is not valid UTF-8: {}", p.display()))
}

/// `-progress pipe:1` blocks, one value per line, ending with `progress=continue|end`.
pub(crate) fn read_progress(out: Option<impl Read + Send + 'static>) -> Receiver<Progress> {
    let (tx, rx) = mpsc::channel();
    if let Some(out) = out {
        std::thread::spawn(move || {
            let mut p = Progress::default();
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let Some((k, v)) = line.split_once('=') else { continue };
                match k {
                    "out_time_us" => p.out_time_s = v.trim().parse::<f64>().map(|us| us / 1e6).unwrap_or(p.out_time_s),
                    "total_size" => p.bytes = v.trim().parse().unwrap_or(p.bytes),
                    "progress" => {
                        p.at = Some(Instant::now());
                        if tx.send(p).is_err() {
                            break;
                        }
                    }
                    _ => {}
                }
            }
        });
    }
    rx
}

/// Keep ffmpeg's last stderr lines for error messages.
pub(crate) fn keep_tail(err: Option<impl Read + Send + 'static>) -> Arc<Mutex<Vec<String>>> {
    let tail = Arc::new(Mutex::new(Vec::new()));
    if let Some(err) = err {
        let t = tail.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                if let Ok(mut l) = t.lock() {
                    l.push(line);
                    if l.len() > 40 {
                        l.remove(0);
                    }
                }
            }
        });
    }
    tail
}

pub(crate) fn timestamp() -> String {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::GetLocalTime;
        let mut t = unsafe { std::mem::zeroed() };
        unsafe { GetLocalTime(&mut t) };
        let t: windows_sys::Win32::Foundation::SYSTEMTIME = t;
        format!("{:04}-{:02}-{:02} {:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
    }
    #[cfg(not(windows))]
    {
        let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        s.to_string()
    }
}

// ---- system audio (WASAPI loopback) ---------------------------------------------------

/// Records what the selected playback device plays, as raw f32 samples.
/// WASAPI sends nothing while nothing plays, so silence is filled in from the clock.
struct Loopback {
    stop: mpsc::Sender<()>,
    thread: JoinHandle<Result<LoopbackResult, String>>,
}

struct LoopbackResult {
    started: Instant,
    rate: u32,
    channels: u16,
    frames: u64,
}

impl Loopback {
    fn start(path: &Path, speaker: Option<String>) -> Result<Loopback, String> {
        let file = std::fs::File::create(path).map_err(|e| format!("system audio file: {e}"))?;
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
        // cpal's stream must stay on the thread that made it.
        let thread = std::thread::Builder::new()
            .name("system-audio".into())
            .spawn(move || loopback_thread(file, speaker, stop_rx, ready_tx))
            .map_err(|e| e.to_string())?;
        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => Ok(Loopback { stop: stop_tx, thread }),
            Ok(Err(e)) => Err(format!("system audio: {e}")),
            Err(_) => Err("system audio did not start".into()),
        }
    }

    fn stop(self) -> Result<LoopbackResult, String> {
        let _ = self.stop.send(());
        self.thread.join().map_err(|_| "system audio thread crashed".to_string())?
    }
}

/// Start WASAPI loopback on the selected playback device (or the Windows default). The
/// stream must stay on the calling thread; sound arrives on the channel, stamped with
/// when it came. Returns the stream, its rate and its channel count.
pub(crate) fn open_loopback(speaker: Option<String>) -> Result<(cpal::Stream, u32, u16, Receiver<(Instant, Vec<f32>)>), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    let host = cpal::default_host();
    let device = if let Some(name) = speaker {
        let outputs = host.output_devices().map_err(|e| e.to_string())?;
        outputs
            .into_iter()
            .find(|device| device.name().ok().as_deref() == Some(name.as_str()))
            .ok_or_else(|| format!("playback device is unavailable: {name}"))?
    } else {
        host.default_output_device().ok_or("no playback device")?
    };
    let config = device.default_output_config().map_err(|e| e.to_string())?;
    let rate = config.sample_rate().0;
    let channels = config.channels();
    let format = config.sample_format();

    let (tx, rx) = mpsc::channel::<(Instant, Vec<f32>)>();
    let err_fn = |e| eprintln!("system audio: {e}");
    let stream = match format {
        cpal::SampleFormat::F32 => device.build_input_stream(&config.into(), move |d: &[f32], _: &_| drop(tx.send((Instant::now(), d.to_vec()))), err_fn, None),
        cpal::SampleFormat::I16 => device.build_input_stream(
            &config.into(),
            move |d: &[i16], _: &_| drop(tx.send((Instant::now(), d.iter().map(|s| *s as f32 / 32768.0).collect()))),
            err_fn,
            None,
        ),
        other => return Err(format!("unsupported sample format {other:?}")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, rate, channels, rx))
}

fn loopback_thread(
    file: std::fs::File,
    speaker: Option<String>,
    stop: Receiver<()>,
    ready: mpsc::Sender<Result<(), String>>,
) -> Result<LoopbackResult, String> {
    let (stream, rate, channels, rx) = match open_loopback(speaker) {
        Ok(s) => s,
        Err(e) => {
            let _ = ready.send(Err(e.clone()));
            return Err(e);
        }
    };
    let started = Instant::now();
    let _ = ready.send(Ok(()));

    let mut out = std::io::BufWriter::new(file);
    let ch = channels as usize;
    let mut frames: u64 = 0;
    let gap = u64::from(rate) / 10; // fill silences longer than 100 ms
    let write_silence = |out: &mut std::io::BufWriter<std::fs::File>, frames: &mut u64, upto: u64| {
        if upto > *frames {
            let zeros = vec![0u8; ((upto - *frames) as usize) * ch * 4];
            let _ = out.write_all(&zeros);
            *frames = upto;
        }
    };
    loop {
        let stopping = !matches!(stop.try_recv(), Err(TryRecvError::Empty));
        while let Ok((at, data)) = rx.try_recv() {
            let n = (data.len() / ch) as u64;
            let expected_end = (at.duration_since(started).as_secs_f64() * f64::from(rate)) as u64;
            if expected_end > frames + n + gap {
                write_silence(&mut out, &mut frames, expected_end - n);
            }
            for s in &data {
                let _ = out.write_all(&s.to_le_bytes());
            }
            frames += n;
        }
        if stopping {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(stream);
    // Silence up to the moment of stopping, so the track is as long as the recording.
    let end = (started.elapsed().as_secs_f64() * f64::from(rate)) as u64;
    write_silence(&mut out, &mut frames, end);
    out.flush().map_err(|e| e.to_string())?;
    Ok(LoopbackResult { started, rate, channels, frames })
}

// ---- windows --------------------------------------------------------------------------

/// Top-level windows that can be recorded.
pub fn windows() -> Vec<WindowInfo> {
    windows::list()
}

mod windows {
    use std::ffi::c_void;

    use scaler_core::cursor::Rect;
    use windows_sys::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
    use windows_sys::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongW, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
        IsWindow, IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindow, WS_EX_TOOLWINDOW,
    };

    use super::WindowInfo;

    pub fn list() -> Vec<WindowInfo> {
        unsafe extern "system" fn each(h: HWND, data: LPARAM) -> BOOL {
            let list = unsafe { &mut *(data as *mut Vec<WindowInfo>) };
            if let Some(w) = unsafe { describe(h) } {
                list.push(w);
            }
            1
        }
        let mut list: Vec<WindowInfo> = Vec::new();
        unsafe { EnumWindows(Some(each), &mut list as *mut Vec<WindowInfo> as LPARAM) };
        list
    }

    unsafe fn describe(h: HWND) -> Option<WindowInfo> {
        unsafe {
            if IsWindowVisible(h) == 0 || !GetWindow(h, GW_OWNER).is_null() {
                return None;
            }
            if GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 {
                return None;
            }
            let mut cloaked: u32 = 0;
            DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, &mut cloaked as *mut u32 as *mut c_void, 4);
            if cloaked != 0 {
                return None; // on another virtual desktop, or a hidden UWP shell window
            }
            let len = GetWindowTextLengthW(h);
            if len <= 0 {
                return None;
            }
            let mut buf = vec![0u16; len as usize + 1];
            let n = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
            let title = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, &mut pid);
            if pid == GetCurrentProcessId() {
                return None; // Scaler itself
            }
            let exe = exe_name(pid);
            if exe.eq_ignore_ascii_case("TextInputHost.exe") || (exe.eq_ignore_ascii_case("explorer.exe") && title == "Program Manager") {
                return None;
            }
            Some(WindowInfo { hwnd: (h as usize as u64).to_string(), title, exe, minimized: IsIconic(h) != 0 })
        }
    }

    unsafe fn exe_name(pid: u32) -> String {
        unsafe {
            let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if p.is_null() {
                return String::new();
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut len) != 0;
            CloseHandle(p);
            if !ok {
                return String::new();
            }
            let full = String::from_utf16_lossy(&buf[..len as usize]);
            full.rsplit('\\').next().unwrap_or_default().to_owned()
        }
    }

    /// Bring the window up (a minimized window gives no picture) and return its area.
    pub fn prepare(handle: u64) -> Result<Rect, String> {
        let h = handle as usize as HWND;
        unsafe {
            if IsWindow(h) == 0 {
                return Err("that window was closed".into());
            }
            if IsIconic(h) != 0 {
                ShowWindow(h, SW_RESTORE);
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            SetForegroundWindow(h);
            let mut r: RECT = std::mem::zeroed();
            DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut r as *mut RECT as *mut c_void, std::mem::size_of::<RECT>() as u32);
            Ok(Rect { left: r.left, top: r.top, width: (r.right - r.left).max(2) as u32, height: (r.bottom - r.top).max(2) as u32 })
        }
    }
}

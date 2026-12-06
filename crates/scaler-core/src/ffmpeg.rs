//! Helpers for running ffmpeg, ffprobe and whisper-cli as subprocesses.

use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::cancel;
use crate::error::{Error, Result};

/// Paths go to the tools as UTF-8 strings; refuse the rare path that is not.
pub(crate) fn path_arg(p: &Path) -> Result<String> {
    p.to_str()
        .map(str::to_owned)
        .ok_or_else(|| Error::Invalid(format!("path is not valid UTF-8: {}", p.display())))
}

fn tool_name(tool: &OsStr) -> &'static str {
    let s = tool.to_string_lossy().to_lowercase();
    if s.contains("ffprobe") {
        "ffprobe"
    } else if s.contains("whisper") {
        "whisper-cli"
    } else {
        "ffmpeg"
    }
}

pub(crate) fn command(tool: impl AsRef<OsStr>, args: &[String], cwd: Option<&Path>) -> Command {
    let mut c = Command::new(tool);
    c.args(args).stdin(Stdio::null());
    #[cfg(windows)]
    {
        // From a GUI app (the desktop app), each console child would flash its own window.
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    if let Some(d) = cwd {
        c.current_dir(d);
    }
    c
}

pub(crate) fn output(tool: &'static str, args: &[String]) -> Result<Output> {
    command(tool, args, None).output().map_err(|source| Error::Spawn { tool, source })
}

/// Run ffmpeg with `-progress pipe:1` already in `args`, calling `on_progress`
/// with the fraction done (0.0..=1.0). Returns ffmpeg's stderr.
pub(crate) fn run_with_progress(
    args: &[String],
    cwd: Option<&Path>,
    duration_s: f64,
    on_progress: &mut dyn FnMut(f64),
) -> Result<String> {
    let mut child = command("ffmpeg", args, cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|source| Error::Spawn { tool: "ffmpeg", source })?;
    let stderr_thread = drain(child.stderr.take().expect("stderr is piped"));

    let stdout = child.stdout.take().expect("stdout is piped");
    for line in BufReader::new(stdout).lines() {
        let line = line?;
        if cancel::requested() {
            // ffmpeg reports progress twice a second, so a stop takes effect quickly.
            let _ = child.kill();
            let _ = child.wait();
            let _ = stderr_thread.join();
            return Err(Error::Cancelled);
        }
        if let Some(v) = line.strip_prefix("out_time_us=") {
            // "N/A" before the first frame is written: skip it.
            if let Ok(us) = v.trim().parse::<f64>() {
                if duration_s > 0.0 {
                    on_progress((us / 1e6 / duration_s).clamp(0.0, 1.0));
                }
            }
        } else if line == "progress=end" {
            on_progress(1.0);
        }
    }

    let status = child.wait()?;
    let stderr = stderr_thread.join().unwrap_or_default();
    if !status.success() {
        return Err(Error::ToolFailed { tool: "ffmpeg", status, stderr: tail(&stderr, 40) });
    }
    Ok(stderr)
}

/// Run any tool, handing each stderr line to `on_line`. Stdout is discarded.
pub(crate) fn run_lines(tool: &Path, args: &[String], cwd: Option<&Path>, on_line: &mut dyn FnMut(&str)) -> Result<String> {
    let name = tool_name(tool.as_os_str());
    let mut child = command(tool, args, cwd)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|source| Error::Spawn { tool: name, source })?;
    let mut all = String::new();
    for line in BufReader::new(child.stderr.take().expect("stderr is piped")).lines() {
        let line = line?;
        if cancel::requested() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::Cancelled);
        }
        on_line(&line);
        all.push_str(&line);
        all.push('\n');
    }
    let status = child.wait()?;
    if !status.success() {
        return Err(Error::ToolFailed { tool: name, status, stderr: tail(&all, 40) });
    }
    Ok(all)
}

/// Read a pipe to the end on another thread so the child can never block on it.
pub(crate) fn drain(mut r: impl Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut s = String::new();
        let _ = r.read_to_string(&mut s);
        s
    })
}

pub(crate) fn tail(s: &str, lines: usize) -> String {
    let all: Vec<&str> = s.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

/// A scratch folder for filter scripts, subtitles and audio, removed on drop
/// (kept if `SCALER_KEEP_TMP` is set, for debugging).
#[derive(Debug)]
pub struct WorkDir(PathBuf);

impl WorkDir {
    pub fn new() -> Result<Self> {
        static N: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("scaler-{}-{nanos}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir)?;
        Ok(WorkDir(dir))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Write a filter graph to a file for `-/filter_complex`: long graphs would
    /// overflow the Windows command-line limit.
    pub fn script(&self, name: &str, graph: &str) -> Result<PathBuf> {
        let p = self.0.join(name);
        std::fs::write(&p, graph)?;
        Ok(p)
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        if std::env::var_os("SCALER_KEEP_TMP").is_none() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

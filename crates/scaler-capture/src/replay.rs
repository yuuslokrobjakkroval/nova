//! Instant replay: always recording the last few seconds, so the clip hotkey can save
//! what just happened (a play in a game, a bug that showed up once).
//!
//! ffmpeg captures the screen like the recorder does (gfxcapture + NVENC, microphone
//! through DirectShow) but writes one-second MPEG-TS pieces in a ring of files that it
//! overwrites (`-segment_wrap`), listing each finished piece in `pieces.csv`. System
//! sound is kept in memory for the same span. Saving a clip copies the newest pieces,
//! joins them without re-encoding the picture, and mixes the system sound in.

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::input;
use crate::screen::{DEFAULT_LAG_S, Source, capture_filter, friendly_error, keep_tail, no_window, nvenc_available, open_loopback, read_progress, timestamp};

/// Length of one piece: a clip can come out up to this much longer than asked.
const PIECE_S: u32 = 1;

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ReplayOptions {
    /// A monitor or an area of one (a window would have to be brought to the front).
    pub source: Source,
    pub microphone: Option<String>,
    pub system_audio: bool,
    #[serde(default)]
    pub system_audio_device: Option<String>,
    pub fps: u32,
    /// How much a clip keeps.
    pub seconds: u32,
}

/// The running buffer. Dropping it stops ffmpeg.
pub struct Replay {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    shared: Arc<Shared>,
    pub options: ReplayOptions,
}

struct Shared {
    dir: PathBuf,
    seconds: u32,
    /// Where the video's time 0 lies on our clock (once ffmpeg reports progress).
    video_t0: Mutex<Option<Instant>>,
    audio: Option<Arc<Mutex<AudioRing>>>,
    /// Why ffmpeg stopped, when it stopped by itself.
    failed: Mutex<Option<String>>,
    /// One clip at a time.
    saving: Mutex<()>,
}

impl Replay {
    /// Start buffering into `dir` (emptied first; nothing else should live there).
    pub fn start(options: ReplayOptions, dir: &Path) -> Result<Replay, String> {
        if matches!(options.source, Source::Window { .. }) {
            return Err("instant replay records a screen or an area, not a window".into());
        }
        input::init();
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let seconds = options.seconds.clamp(5, 600);
        let fps = options.fps.clamp(10, 60);
        let (capture, _) = capture_filter(&options.source, fps, true)?;
        // Enough pieces that the ones a clip needs are not overwritten while it is saved.
        let wrap = seconds / PIECE_S + 15;

        let mut a: Vec<String> = ["-hide_banner", "-nostats", "-y", "-progress", "pipe:1", "-stats_period", "0.5"].map(String::from).to_vec();
        let mic = options.microphone.as_ref().filter(|m| !m.is_empty());
        if let Some(m) = mic {
            a.extend(["-f", "dshow", "-audio_buffer_size", "50", "-i"].map(String::from));
            a.push(format!("audio={m}"));
        }
        a.extend(["-filter_threads", "4", "-filter_complex"].map(String::from));
        a.push(format!("{capture},hwdownload,format=bgra,scale=out_color_matrix=bt709:out_range=tv:threads=4,format=nv12[v]"));
        a.extend(["-map", "[v]"].map(String::from));
        if mic.is_some() {
            a.extend(["-map", "0:a"].map(String::from));
        }
        a.extend(["-r".into(), fps.to_string(), "-fps_mode".into(), "cfr".into()]);
        if nvenc_available() {
            a.extend(["-c:v", "h264_nvenc", "-preset", "p4", "-tune", "hq", "-rc", "vbr", "-cq", "21", "-b:v", "0"].map(String::from));
        } else {
            a.extend(["-c:v", "libx264", "-preset", "veryfast", "-crf", "21"].map(String::from));
        }
        // A key frame every piece, so every piece can start a clip.
        a.extend(["-g".into(), (fps * PIECE_S).to_string(), "-force_key_frames".into(), format!("expr:gte(t,n_forced*{PIECE_S})")]);
        a.extend(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"].map(String::from));
        if mic.is_some() {
            a.extend(["-c:a", "aac", "-b:a", "160k"].map(String::from));
        }
        a.extend(["-f", "segment", "-segment_format", "mpegts", "-segment_time"].map(String::from));
        a.push(PIECE_S.to_string());
        a.extend(["-segment_wrap".into(), wrap.to_string(), "-segment_list".into(), "pieces.csv".into(), "-segment_list_type".into(), "csv".into()]);
        a.push("piece%04d.ts".into());

        // System sound first, so it is running when the first frame comes.
        let audio = if options.system_audio {
            Some(AudioRing::start(options.system_audio_device.clone(), seconds as f64 + 20.0)?)
        } else {
            None
        };

        let mut child = no_window(Command::new("ffmpeg"))
            .args(&a)
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("could not start ffmpeg: {e}"))?;
        let stdin = child.stdin.take();
        let progress = read_progress(child.stdout.take());
        let stderr = keep_tail(child.stderr.take());

        let shared = Arc::new(Shared {
            dir: dir.to_path_buf(),
            seconds,
            video_t0: Mutex::new(None),
            audio: audio.as_ref().map(|a| a.ring.clone()),
            failed: Mutex::new(None),
            saving: Mutex::new(()),
        });
        let stop = Arc::new(AtomicBool::new(false));
        let (s, sh) = (stop.clone(), shared.clone());
        let thread = std::thread::Builder::new()
            .name("instant-replay".into())
            .spawn(move || run(child, stdin, progress, stderr, audio, &s, &sh))
            .map_err(|e| e.to_string())?;
        Ok(Replay { stop, thread: Some(thread), shared, options })
    }

    /// Still buffering (ffmpeg did not stop by itself).
    pub fn is_running(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }

    /// Why the buffer stopped by itself, if it did.
    pub fn failure(&self) -> Option<String> {
        self.shared.failed.lock().ok().and_then(|f| f.clone())
    }

    /// A handle that saves clips without holding on to the `Replay`.
    pub fn saver(&self) -> Saver {
        Saver(self.shared.clone())
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let _ = std::fs::remove_dir_all(&self.shared.dir);
    }
}

impl Drop for Replay {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run(
    mut child: Child,
    stdin: Option<ChildStdin>,
    progress: Receiver<crate::screen::Progress>,
    stderr: Arc<Mutex<Vec<String>>>,
    audio: Option<AudioThread>,
    stop: &AtomicBool,
    shared: &Shared,
) {
    let by_itself = loop {
        if stop.load(Ordering::Relaxed) {
            break false;
        }
        if let Ok(Some(_)) = child.try_wait() {
            break true;
        }
        loop {
            match progress.try_recv() {
                Ok(p) => {
                    let mut t0 = shared.video_t0.lock().unwrap_or_else(|e| e.into_inner());
                    if t0.is_none() && p.out_time_s > 0.0 {
                        // Progress comes after the encoder's buffering: time 0 was a little earlier.
                        *t0 = p.at.and_then(|at| at.checked_sub(Duration::from_secs_f64(p.out_time_s + DEFAULT_LAG_S)));
                    }
                }
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    if by_itself {
        let lines = stderr.lock().map(|l| l.clone()).unwrap_or_default();
        let tail: Vec<&str> = lines.iter().map(|s| s.trim()).filter(|l| !l.is_empty()).collect();
        let tail = tail[tail.len().saturating_sub(3)..].join(" | ");
        *shared.failed.lock().unwrap_or_else(|e| e.into_inner()) = Some(friendly_error(&tail));
    } else {
        // Saving a clip may be reading the pieces: let it finish first.
        let _wait = shared.saving.lock();
        let mut stdin = stdin;
        if let Some(s) = stdin.as_mut() {
            let _ = s.write_all(b"q\n");
            let _ = s.flush();
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && !matches!(child.try_wait(), Ok(Some(_))) {
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = child.kill();
        let _ = child.wait();
    }
    if let Some(a) = audio {
        a.stop();
    }
}

/// Saves clips from a running buffer.
#[derive(Clone)]
pub struct Saver(Arc<Shared>);

/// One finished piece, from `pieces.csv`: its file and its span on the video's clock.
#[derive(Debug, Clone, PartialEq)]
struct Piece {
    file: String,
    start: f64,
    end: f64,
}

fn parse_pieces(csv: &str) -> Vec<Piece> {
    csv.lines()
        .filter_map(|l| {
            let mut it = l.rsplitn(3, ',');
            let end = it.next()?.trim().parse().ok()?;
            let start = it.next()?.trim().parse().ok()?;
            let file = it.next()?.trim().trim_matches('"').to_owned();
            Some(Piece { file, start, end })
        })
        .collect()
}

/// The newest pieces that together last at least `seconds`, oldest first.
fn newest(pieces: &[Piece], seconds: f64) -> Vec<Piece> {
    let Some(last) = pieces.last() else { return Vec::new() };
    let from = last.end - seconds;
    let mut out: Vec<Piece> = Vec::new();
    for p in pieces.iter().rev() {
        // Only one unbroken run: stop at a gap or when the clock goes backwards.
        if let Some(next) = out.last()
            && (p.end > next.start + 0.05 || next.start - p.end > 1.5)
        {
            break;
        }
        out.push(p.clone());
        if p.start <= from {
            break;
        }
    }
    out.reverse();
    out
}

impl Saver {
    /// Save the last seconds into `folder` as `NovaScreen Clip <time>.mp4`.
    pub fn save(&self, folder: &Path) -> Result<PathBuf, String> {
        let sh = &self.0;
        let _one = sh.saving.lock().map_err(|_| "instant replay is not working".to_string())?;
        if let Some(e) = sh.failed.lock().ok().and_then(|f| f.clone()) {
            return Err(format!("instant replay stopped: {e}"));
        }
        let list = sh.dir.join("pieces.csv");
        let read = || std::fs::read_to_string(&list).map(|s| parse_pieces(&s)).unwrap_or_default();
        // Wait for the piece being written now, so the clip ends at the moment of the press.
        let before = read().len();
        let deadline = Instant::now() + Duration::from_secs_f64(PIECE_S as f64 * 2.0 + 1.0);
        let mut pieces = read();
        while pieces.len() <= before && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
            pieces = read();
        }
        let take = newest(&pieces, sh.seconds as f64);
        if take.is_empty() {
            return Err("nothing is buffered yet: instant replay has only just started".into());
        }

        // Copy the pieces out before ffmpeg overwrites them.
        let work = sh.dir.join(format!("save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
        let result = (|| {
            let mut names = Vec::new();
            for (i, p) in take.iter().enumerate() {
                let name = format!("{i:04}.ts");
                std::fs::copy(sh.dir.join(&p.file), work.join(&name)).map_err(|e| format!("a piece of the replay is missing: {e}"))?;
                names.push(name);
            }
            std::fs::create_dir_all(folder).map_err(|e| format!("cannot create {}: {e}", folder.display()))?;
            let stamp = timestamp();
            let mut out = folder.join(format!("NovaScreen Clip {stamp}.mp4"));
            let mut n = 2;
            while out.exists() {
                out = folder.join(format!("NovaScreen Clip {stamp} ({n}).mp4"));
                n += 1;
            }
            let part = work.join("clip.mp4");

            let (first, last) = (take[0].start, take[take.len() - 1].end);
            let t0 = *sh.video_t0.lock().unwrap_or_else(|e| e.into_inner());
            let sys = match (&sh.audio, t0) {
                (Some(ring), Some(t0)) => {
                    let ring = ring.lock().unwrap_or_else(|e| e.into_inner());
                    let from = t0 + Duration::from_secs_f64(first.max(0.0));
                    Some(ring.write_span(from, last - first, &work.join("system.raw"))?)
                }
                _ => None,
            };

            let mut a: Vec<String> = ["-hide_banner", "-v", "error", "-y", "-i"].map(String::from).to_vec();
            a.push(format!("concat:{}", names.join("|")));
            let has_mic = probe_has_audio(&work.join(&names[0]));
            match sys {
                Some((rate, channels)) => {
                    a.extend(["-f".into(), "f32le".into(), "-ar".into(), rate.to_string(), "-ac".into(), channels.to_string(), "-i".into(), "system.raw".into()]);
                    if has_mic {
                        a.extend(["-filter_complex", "[0:a][1:a]amix=inputs=2:duration=first:normalize=0[a]", "-map", "0:v", "-map", "[a]"].map(String::from));
                    } else {
                        a.extend(["-map", "0:v", "-map", "1:a", "-shortest"].map(String::from));
                    }
                    a.extend(["-c:v", "copy", "-c:a", "aac", "-b:a", "192k"].map(String::from));
                }
                None => a.extend(["-c", "copy"].map(String::from)),
            }
            a.extend(["-movflags", "+faststart", "clip.mp4"].map(String::from));
            let res = no_window(Command::new("ffmpeg")).args(&a).current_dir(&work).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
            if !res.status.success() {
                return Err(String::from_utf8_lossy(&res.stderr).lines().last().unwrap_or("ffmpeg failed").to_owned());
            }
            // Across drives a rename fails: copy then.
            if std::fs::rename(&part, &out).is_err() {
                std::fs::copy(&part, &out).map_err(|e| format!("could not save the clip: {e}"))?;
            }
            Ok(out)
        })();
        let _ = std::fs::remove_dir_all(&work);
        result
    }
}

fn probe_has_audio(p: &Path) -> bool {
    no_window(Command::new("ffprobe"))
        .args(["-v", "error", "-select_streams", "a", "-show_entries", "stream=index", "-of", "csv=p=0"])
        .arg(p)
        .stdin(Stdio::null())
        .output()
        .is_ok_and(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty())
}

// ---- system sound, kept in memory ---------------------------------------------------------

struct AudioRing {
    started: Instant,
    rate: u32,
    channels: u16,
    /// Frames written since `started` (silence included).
    total: u64,
    /// The newest samples, interleaved.
    buf: VecDeque<f32>,
    cap: usize,
}

impl AudioRing {
    /// Write the sound from `from` for `len_s` seconds as raw f32 (silence where there is
    /// none). Returns its rate and channel count.
    fn write_span(&self, from: Instant, len_s: f64, path: &Path) -> Result<(u32, u16), String> {
        let ch = self.channels as usize;
        let rate = f64::from(self.rate);
        let first = if from >= self.started {
            (from.duration_since(self.started).as_secs_f64() * rate) as i64
        } else {
            -((self.started.duration_since(from).as_secs_f64() * rate) as i64)
        };
        let frames = (len_s * rate).ceil() as i64;
        let held = (self.buf.len() / ch) as i64;
        let oldest = self.total as i64 - held;
        let mut out = Vec::with_capacity(frames as usize * ch * 4);
        for f in first..first + frames {
            if f >= oldest && f < self.total as i64 {
                let i = (f - oldest) as usize * ch;
                for c in 0..ch {
                    out.extend_from_slice(&self.buf[i + c].to_le_bytes());
                }
            } else {
                out.extend(std::iter::repeat_n(0u8, ch * 4));
            }
        }
        std::fs::write(path, out).map_err(|e| e.to_string())?;
        Ok((self.rate, self.channels))
    }

    fn push(&mut self, samples: impl IntoIterator<Item = f32>, frames: u64) {
        self.buf.extend(samples);
        self.total += frames;
        let over = self.buf.len().saturating_sub(self.cap);
        self.buf.drain(..over - over % self.channels as usize);
    }
}

struct AudioThread {
    ring: Arc<Mutex<AudioRing>>,
    stop: mpsc::Sender<()>,
    thread: JoinHandle<()>,
}

impl AudioRing {
    fn start(speaker: Option<String>, keep_s: f64) -> Result<AudioThread, String> {
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<Arc<Mutex<AudioRing>>, String>>();
        let thread = std::thread::Builder::new()
            .name("replay-audio".into())
            .spawn(move || {
                let (stream, rate, channels, rx) = match open_loopback(speaker) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                let ch = channels as usize;
                let ring = Arc::new(Mutex::new(AudioRing {
                    started: Instant::now(),
                    rate,
                    channels,
                    total: 0,
                    buf: VecDeque::new(),
                    cap: (keep_s * f64::from(rate)) as usize * ch,
                }));
                let _ = ready_tx.send(Ok(ring.clone()));
                let gap = u64::from(rate) / 10;
                let started = ring.lock().map(|r| r.started).unwrap_or_else(|_| Instant::now());
                let fill_to = |r: &mut AudioRing, upto: u64| {
                    if upto > r.total {
                        let n = upto - r.total;
                        r.push(std::iter::repeat_n(0.0, n as usize * ch), n);
                    }
                };
                loop {
                    let stopping = !matches!(stop_rx.try_recv(), Err(TryRecvError::Empty));
                    while let Ok((at, data)) = rx.try_recv() {
                        let n = (data.len() / ch) as u64;
                        let expected_end = (at.duration_since(started).as_secs_f64() * f64::from(rate)) as u64;
                        let mut r = ring.lock().unwrap_or_else(|e| e.into_inner());
                        // WASAPI sends nothing while nothing plays: fill the silence in.
                        if expected_end > r.total + n + gap {
                            fill_to(&mut r, expected_end - n);
                        }
                        r.push(data, n);
                    }
                    // Keep the clock moving through silence even when nothing arrives.
                    {
                        let mut r = ring.lock().unwrap_or_else(|e| e.into_inner());
                        let now = (started.elapsed().as_secs_f64() * f64::from(rate)) as u64;
                        if now > r.total + gap * 2 {
                            fill_to(&mut r, now - gap);
                        }
                    }
                    if stopping {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                drop(stream);
            })
            .map_err(|e| e.to_string())?;
        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(ring)) => Ok(AudioThread { ring, stop: stop_tx, thread }),
            Ok(Err(e)) => Err(format!("system audio: {e}")),
            Err(_) => Err("system audio did not start".into()),
        }
    }
}

impl AudioThread {
    fn stop(self) {
        let _ = self.stop.send(());
        let _ = self.thread.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Records the real screen for a few seconds: run by hand with
    /// `cargo test -p scaler-capture replay_saves_a_clip -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn replay_saves_a_clip() {
        let base = std::env::temp_dir().join(format!("replay-test-{}", std::process::id()));
        let opts = ReplayOptions { source: Source::Monitor { index: 0 }, microphone: None, system_audio: true, system_audio_device: None, fps: 30, seconds: 5 };
        let r = Replay::start(opts, &base.join("buf")).expect("start");
        std::thread::sleep(Duration::from_secs(9));
        assert!(r.is_running(), "stopped: {:?}", r.failure());
        let clip = r.saver().save(&base.join("out")).expect("save");
        let out = no_window(Command::new("ffprobe"))
            .args(["-v", "error", "-show_entries", "format=duration:stream=codec_type,codec_name", "-of", "compact"])
            .arg(&clip)
            .output()
            .unwrap();
        let info = String::from_utf8_lossy(&out.stdout).to_string();
        println!("{}\n{info}", clip.display());
        drop(r);
        assert!(info.contains("codec_type=video") && info.contains("codec_type=audio"), "{info}");
        let dur: f64 = info.lines().find_map(|l| l.strip_prefix("format|duration=")).and_then(|d| d.trim().parse().ok()).unwrap_or(0.0);
        assert!((4.5..8.0).contains(&dur), "duration {dur}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn reads_the_piece_list() {
        let p = parse_pieces("piece0000.ts,0.000000,1.000000\npiece0001.ts,1.000000,2.033333\nbad line\n");
        assert_eq!(p.len(), 2);
        assert_eq!(p[1], Piece { file: "piece0001.ts".into(), start: 1.0, end: 2.033333 });
    }

    #[test]
    fn takes_the_newest_unbroken_run() {
        let ps: Vec<Piece> = (0..50).map(|i| Piece { file: format!("piece{:04}.ts", i % 20), start: i as f64, end: i as f64 + 1.0 }).collect();
        let t = newest(&ps, 30.0);
        assert_eq!(t.len(), 30);
        assert_eq!(t[0].start, 20.0);
        assert_eq!(t.last().unwrap().end, 50.0);
        // Fewer pieces than asked for: all of them.
        assert_eq!(newest(&ps[..5], 30.0).len(), 5);
        // A restart (clock back to 0) ends the run.
        let mut restarted = ps[..10].to_vec();
        restarted.extend((0..3).map(|i| Piece { file: format!("piece{i:04}.ts"), start: i as f64, end: i as f64 + 1.0 }));
        assert_eq!(newest(&restarted, 30.0).len(), 3);
    }
}

//! How far the video lags behind a cursor log, measured from the video itself: where the
//! log says the cursor moved, the picture changes a little later. The built-in recorder
//! knows the video's start only from ffmpeg's progress reports, which come after the
//! encoder's buffering (about half a second with NVENC), so it measures and corrects.

use std::io::Read;
use std::path::Path;
use std::process::Stdio;

use crate::cursor::CursorLog;
use crate::error::{Error, Result};
use crate::ffmpeg;

const W: usize = 640;
const H: usize = 360;
const FPS: f64 = 30.0;
/// Lags tried, in frames at `FPS`: -0.33 s to +1.5 s.
const LAG_MIN: i64 = -10;
const LAG_MAX: i64 = 45;
/// Half-size of the square looked at around the cursor, in `W`×`H` pixels.
const BOX: usize = 6;
const LISTEN_S: f64 = 45.0;

/// Seconds the video is behind `log` (positive: an event shows up that much later in the
/// video than the log says). `None` when the cursor barely moved or the answer is unclear.
pub fn video_lag(video: &Path, log: &CursorLog) -> Result<Option<f64>> {
    if log.moves.len() < 10 {
        return Ok(None);
    }
    let args: Vec<String> = vec![
        "-hide_banner".into(), "-v".into(), "error".into(), "-hwaccel".into(), "auto".into(),
        "-t".into(), format!("{LISTEN_S}"), "-i".into(), ffmpeg::path_arg(video)?,
        "-vf".into(), format!("fps={FPS},scale={W}:{H},format=gray"), "-f".into(), "rawvideo".into(), "pipe:1".into(),
    ];
    let mut child = ffmpeg::command("ffmpeg", &args, None)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|source| Error::Spawn { tool: "ffmpeg", source })?;
    let mut out = child.stdout.take().expect("piped");

    let mut scorer = Scorer::new(log);
    let mut prev = vec![0u8; W * H];
    let mut frame = vec![0u8; W * H];
    let mut j = 0usize;
    while out.read_exact(&mut frame).is_ok() {
        if j > 0 {
            scorer.add_frame(j, &frame, &prev);
        }
        std::mem::swap(&mut prev, &mut frame);
        j += 1;
    }
    let _ = child.wait();
    Ok(scorer.result())
}

/// Scores each lag as frames arrive, keeping only the previous frame.
struct Scorer<'a> {
    log: &'a CursorLog,
    /// Per lag: summed change around the cursor, and how many samples.
    sums: Vec<(f64, u32)>,
    moving: u32,
}

impl<'a> Scorer<'a> {
    fn new(log: &'a CursorLog) -> Self {
        Scorer { log, sums: vec![(0.0, 0); (LAG_MAX - LAG_MIN + 1) as usize], moving: 0 }
    }

    fn at(&self, t: f64) -> Option<(f64, f64)> {
        self.log.position(t).map(|(x, y)| (x * W as f64, y * H as f64))
    }

    /// Frame `j` (and the one before it) arrived: for every lag, look at the change around
    /// where the log puts the cursor at the matching log time.
    fn add_frame(&mut self, j: usize, cur: &[u8], prev: &[u8]) {
        for (k, lag) in (LAG_MIN..=LAG_MAX).enumerate() {
            let i = j as i64 - lag;
            if i < 1 {
                continue;
            }
            let t = i as f64 / FPS;
            let (Some(p), Some(q)) = (self.at(t), self.at(t - 1.0 / FPS)) else { continue };
            // Only frames where the logged cursor moved.
            if (p.0 - q.0).hypot(p.1 - q.1) < 2.0 {
                continue;
            }
            if lag == 0 {
                self.moving += 1;
            }
            self.sums[k].0 += box_change(cur, prev, p.0, p.1);
            self.sums[k].1 += 1;
        }
    }

    fn result(&self) -> Option<f64> {
        if self.moving < 20 {
            return None;
        }
        let scores: Vec<f64> = self.sums.iter().map(|&(s, n)| if n > 0 { s / n as f64 } else { 0.0 }).collect();
        let (best, &top) = scores.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
        let mut sorted = scores.clone();
        sorted.sort_by(f64::total_cmp);
        let median = sorted[sorted.len() / 2];
        // A clear peak, or nothing (measured: 6.1 at the right lag against 0.5 elsewhere).
        if top < 1.0 || top < median * 2.5 {
            return None;
        }
        // Between frames: fit a parabola through the peak and its neighbours.
        let frac = if best > 0 && best + 1 < scores.len() {
            let (a, b, c) = (scores[best - 1], top, scores[best + 1]);
            let d = a - 2.0 * b + c;
            if d.abs() > 1e-9 { (0.5 * (a - c) / d).clamp(-0.5, 0.5) } else { 0.0 }
        } else {
            0.0
        };
        Some((LAG_MIN as f64 + best as f64 + frac) / FPS)
    }
}

/// Mean brightness change in the square around (x, y).
fn box_change(cur: &[u8], prev: &[u8], x: f64, y: f64) -> f64 {
    let (cx, cy) = (x as usize, y as usize);
    let (x0, x1) = (cx.saturating_sub(BOX), (cx + BOX + 1).min(W));
    let (y0, y1) = (cy.saturating_sub(BOX), (cy + BOX + 1).min(H));
    let mut s = 0u32;
    let mut n = 0u32;
    for yy in y0..y1 {
        let o = yy * W;
        for xx in x0..x1 {
            s += cur[o + xx].abs_diff(prev[o + xx]) as u32;
            n += 1;
        }
    }
    if n == 0 { 0.0 } else { s as f64 / n as f64 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cursor::Rect;

    /// A synthetic video: a bright square drawn where the log's cursor was `lag` seconds earlier.
    #[test]
    fn finds_a_known_lag() {
        let mut log = CursorLog::new(Rect { left: 0, top: 0, width: W as u32, height: H as u32 });
        // The cursor sweeps back and forth.
        for k in 0..600u64 {
            let t = k as f64 / 60.0;
            let x = (W as f64 / 2.0 + 250.0 * (t * 1.3).sin()) as i32;
            let y = (H as f64 / 2.0 + 120.0 * (t * 0.7).cos()) as i32;
            log.moves.push(((t * 1000.0) as u64, x, y));
        }
        let lag_s = 0.5;
        let mut scorer = Scorer::new(&log);
        let draw = |j: usize| {
            let mut f = vec![20u8; W * H];
            if let Some((x, y)) = log.position(j as f64 / FPS - lag_s) {
                let (x, y) = ((x * W as f64) as usize, (y * H as f64) as usize);
                for yy in y.saturating_sub(3)..(y + 4).min(H) {
                    for xx in x.saturating_sub(3)..(x + 4).min(W) {
                        f[yy * W + xx] = 230;
                    }
                }
            }
            f
        };
        let mut prev = draw(0);
        for j in 1..300 {
            let cur = draw(j);
            scorer.add_frame(j, &cur, &prev);
            prev = cur;
        }
        let got = scorer.result().unwrap();
        assert!((got - lag_s).abs() < 0.04, "{got}");
    }

    /// `SCALER_SYNC=<video> cargo test -p scaler-core lag_on_file -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn lag_on_file() {
        let v = std::path::PathBuf::from(std::env::var("SCALER_SYNC").expect("SCALER_SYNC"));
        let log = CursorLog::load(&CursorLog::sidecar_path(&v)).unwrap();
        let t = std::time::Instant::now();
        println!("lag: {:?} in {:.1} s", video_lag(&v, &log).unwrap(), t.elapsed().as_secs_f64());
    }

    #[test]
    fn a_still_cursor_gives_no_answer() {
        let mut log = CursorLog::new(Rect { left: 0, top: 0, width: 100, height: 100 });
        log.moves = (0..100).map(|k| (k * 100, 50, 50)).collect();
        let mut scorer = Scorer::new(&log);
        let f = vec![0u8; W * H];
        for j in 1..100 {
            scorer.add_frame(j, &f, &f);
        }
        assert_eq!(scorer.result(), None);
    }
}

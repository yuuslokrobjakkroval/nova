//! How far the video lags behind a cursor log, measured from the video itself: where the
//! log says the cursor moved, the picture changes a little later. The built-in recorder
//! knows the video's start only from ffmpeg's progress reports, which come after the
//! encoder's buffering (about half a second with NVENC), so it measures and corrects.
//!
//! Recordings made without the cursor in the picture are measured from clicks instead:
//! where the log says a click happened, the app usually reacts right there (a button
//! press, focus, a menu opening).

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
/// Clicks are rarer than moves: listen longer.
const CLICK_LISTEN_S: f64 = 120.0;
/// Half-size of the square looked at around a click (apps react in a wider area).
const CLICK_BOX: usize = 14;
const MIN_CLICKS: usize = 3;

/// Seconds the video is behind `log` (positive: an event shows up that much later in the
/// video than the log says). `None` when the cursor barely moved or the answer is unclear.
pub fn video_lag(video: &Path, log: &CursorLog) -> Result<Option<f64>> {
    if log.moves.len() < 10 {
        return Ok(None);
    }
    let mut scorer = Scorer::new(log);
    scan(video, LISTEN_S, &mut |j, cur, prev| scorer.add_frame(j, cur, prev))?;
    Ok(scorer.result())
}

/// Like `video_lag`, from where the picture changes at the logged clicks: for recordings
/// without the cursor in the picture. `None` with too few clicks or no clear answer.
pub fn click_lag(video: &Path, log: &CursorLog) -> Result<Option<f64>> {
    let mut scorer = ClickScorer::new(log);
    if scorer.clicks.len() < MIN_CLICKS {
        return Ok(None);
    }
    scan(video, CLICK_LISTEN_S, &mut |j, cur, prev| scorer.add_frame(j, cur, prev))?;
    Ok(scorer.result())
}

/// Called with each frame's index, the frame and the one before.
type OnFrame<'a> = dyn FnMut(usize, &[u8], &[u8]) + 'a;

/// Decodes the first `secs` of `video` small and grey, calling `f(j, frame, previous)` for
/// every frame after the first.
fn scan(video: &Path, secs: f64, f: &mut OnFrame) -> Result<()> {
    let args: Vec<String> = vec![
        "-hide_banner".into(), "-v".into(), "error".into(), "-hwaccel".into(), "auto".into(),
        "-t".into(), format!("{secs}"), "-i".into(), ffmpeg::path_arg(video)?,
        "-vf".into(), format!("fps={FPS},scale={W}:{H},format=gray"), "-f".into(), "rawvideo".into(), "pipe:1".into(),
    ];
    let mut child = ffmpeg::command("ffmpeg", &args, None)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|source| Error::Spawn { tool: "ffmpeg", source })?;
    let mut out = child.stdout.take().expect("piped");
    let mut prev = vec![0u8; W * H];
    let mut frame = vec![0u8; W * H];
    let mut j = 0usize;
    while out.read_exact(&mut frame).is_ok() {
        if j > 0 {
            f(j, &frame, &prev);
        }
        std::mem::swap(&mut prev, &mut frame);
        j += 1;
    }
    let _ = child.wait();
    Ok(())
}

/// Scores each lag by the change around each click, in the frame of the click and the next.
struct ClickScorer {
    /// (frame index on the log's clock at `FPS`, x, y in `W`x`H` pixels).
    clicks: Vec<(i64, f64, f64)>,
    sums: Vec<f64>,
}

impl ClickScorer {
    fn new(log: &CursorLog) -> Self {
        let clicks = log
            .clicks
            .iter()
            .filter(|c| (c.0 as f64 / 1000.0) < CLICK_LISTEN_S - LAG_MAX as f64 / FPS)
            .map(|c| {
                let (x, y) = log.normalise(c.1, c.2);
                ((c.0 as f64 / 1000.0 * FPS).ceil() as i64, x * W as f64, y * H as f64)
            })
            .collect();
        ClickScorer { clicks, sums: vec![0.0; (LAG_MAX - LAG_MIN + 1) as usize] }
    }

    fn add_frame(&mut self, j: usize, cur: &[u8], prev: &[u8]) {
        for (k, lag) in (LAG_MIN..=LAG_MAX).enumerate() {
            let i = j as i64 - lag;
            for &(ci, x, y) in &self.clicks {
                if i == ci || i == ci + 1 {
                    self.sums[k] += box_change_r(cur, prev, x, y, CLICK_BOX);
                }
            }
        }
    }

    fn result(&self) -> Option<f64> {
        let n = self.clicks.len() as f64;
        let scores: Vec<f64> = self.sums.iter().map(|s| s / n).collect();
        peak(&scores)
    }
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
        peak(&scores)
    }
}

/// The lag (seconds) at a clear peak of `scores` (one per lag from `LAG_MIN`), between frames.
fn peak(scores: &[f64]) -> Option<f64> {
    let (best, &top) = scores.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
    let mut sorted = scores.to_vec();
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

/// Mean brightness change in the square around (x, y).
fn box_change(cur: &[u8], prev: &[u8], x: f64, y: f64) -> f64 {
    box_change_r(cur, prev, x, y, BOX)
}

fn box_change_r(cur: &[u8], prev: &[u8], x: f64, y: f64, r: usize) -> f64 {
    let (cx, cy) = (x as usize, y as usize);
    let (x0, x1) = (cx.saturating_sub(r), (cx + r + 1).min(W));
    let (y0, y1) = (cy.saturating_sub(r), (cy + r + 1).min(H));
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

    /// A synthetic video with no cursor: each click lights up a button where it happened,
    /// `lag` seconds later in the video; the picture also flickers elsewhere.
    #[test]
    fn finds_a_known_lag_from_clicks() {
        let mut log = CursorLog::new(Rect { left: 0, top: 0, width: W as u32, height: H as u32 });
        let clicks: Vec<(u64, i32, i32)> = (0..6).map(|k| (1000 + k * 1700, 80 + 90 * k as i32, 60 + 45 * k as i32)).collect();
        log.clicks = clicks.clone();
        let lag_s = 0.4;
        let draw = |j: usize| {
            let t = j as f64 / FPS - lag_s;
            let mut f = vec![40u8; W * H];
            // Noise: a band that changes every frame, far from the clicks.
            for x in 0..W {
                f[(H - 3) * W + x] = (j * 37 % 200) as u8;
            }
            for &(ms, x, y) in &clicks {
                if t >= ms as f64 / 1000.0 {
                    let (x, y) = (x as usize, y as usize);
                    for yy in y - 6..y + 6 {
                        for xx in x - 10..x + 10 {
                            f[yy * W + xx] = 200;
                        }
                    }
                }
            }
            f
        };
        let mut scorer = ClickScorer::new(&log);
        let mut prev = draw(0);
        for j in 1..(12 * FPS as usize) {
            let cur = draw(j);
            scorer.add_frame(j, &cur, &prev);
            prev = cur;
        }
        let got = scorer.result().unwrap();
        assert!((got - lag_s).abs() < 0.05, "{got}");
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

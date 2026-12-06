//! Auto-zoom camera. Clicks become zoom segments (rules from Iitz, f:/Project/App/dolly,
//! MIT, same author):
//!
//! - clicks less than 3 s apart form one group; key presses during a group keep it going;
//! - a zoom starts 0.6 s before the group's first click (fully in at the click), holds
//!   1.5 s after its last activity, then moves out over 0.5 s;
//! - groups that would almost touch (less than 1 s between one's end and the next's
//!   start) merge;
//! - depth is the chosen zoom for close clicks, less when they are spread out;
//! - close clicks hold on the first click; spread-out ones follow the cursor, moving only
//!   when it leaves the middle of the view, just far enough to bring it back.
//!
//! Zoom in and out use the same ease as Iitz (cubic-bezier 0.45, 0, 0.25, 1); the pan
//! is a critically damped spring (no overshoot, no jitter).

use serde::{Deserialize, Serialize};

use crate::cursor::CursorLog;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ZoomSettings {
    /// Width / height of the window shown in the vertical video (1.0 = square).
    pub window_aspect: f64,
    /// Zoom on close-together clicks, relative to the widest view.
    pub zoom_in: f64,
    /// Clicks closer together than this form one zoom.
    pub group_gap_s: f64,
    /// Zoom in this long before the first click (it is fully in at the click).
    pub ease_in_s: f64,
    /// Stay zoomed this long after the last click or key press.
    pub hold_s: f64,
    pub ease_out_s: f64,
    /// Zooms with less than this between them become one.
    pub merge_gap_s: f64,
    /// Following: the camera moves only when the cursor leaves this central fraction of the view.
    pub deadzone: f64,
    /// Following: how quickly the camera catches up (seconds).
    pub pan_response_s: f64,
    /// Where the camera heads glides there over about this long, so a twitch of the mouse
    /// or a jump to the next zoom never jerks the view (seconds).
    pub pan_smooth_s: f64,
    /// Shift the cursor log by this many seconds if it is out of sync with the video.
    pub offset_s: f64,
}

// Tuned on real cursor logs with the `camera_smoothness` test: against the old stiff spring
// (0.4 s, no glide) the view's acceleration changes direction a third as often and peaks
// about four times lower, and the cursor stays in view.
const PAN_RESPONSE_S: f64 = 0.7;
const PAN_SMOOTH_S: f64 = 0.2;
/// How much faster the camera moves per view-width it is behind.
const CATCH_UP: f64 = 1.5;

impl Default for ZoomSettings {
    fn default() -> Self {
        ZoomSettings {
            window_aspect: 1.0,
            zoom_in: 1.8,
            group_gap_s: 3.0,
            ease_in_s: 0.6,
            hold_s: 1.5,
            ease_out_s: 0.5,
            merge_gap_s: 1.0,
            deadzone: 0.6,
            pan_response_s: PAN_RESPONSE_S,
            pan_smooth_s: PAN_SMOOTH_S,
            offset_s: 0.0,
        }
    }
}

/// A region of the source frame, in source pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// One planned zoom, in source time and normalised source coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    /// The zoom starts moving in.
    pub start: f64,
    /// The zoom starts moving out.
    pub end: f64,
    pub depth: f64,
    /// Where to look (hold), or where to start (follow).
    pub aim: (f64, f64),
    pub follow: bool,
}

/// cubic-bezier(0.45, 0, 0.25, 1), solved for y at x = t.
pub fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    let (x1, y1, x2, y2) = (0.45, 0.0, 0.25, 1.0);
    let bez = |a: f64, b: f64, s: f64| 3.0 * a * s * (1.0 - s).powi(2) + 3.0 * b * s * s * (1.0 - s) + s.powi(3);
    // Bisection on x(s) = t: monotonic for these control points.
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..30 {
        let mid = (lo + hi) / 2.0;
        if bez(x1, x2, mid) < t { lo = mid } else { hi = mid }
    }
    bez(y1, y2, (lo + hi) / 2.0)
}

/// Group clicks into zooms.
pub fn plan(log: &CursorLog, s: &ZoomSettings) -> Vec<Segment> {
    let off = s.offset_s;
    let clicks: Vec<(f64, f64, f64)> = log
        .clicks
        .iter()
        .map(|c| {
            let (x, y) = log.normalise(c.1, c.2);
            (c.0 as f64 / 1000.0 - off, x, y)
        })
        .collect();
    let keys: Vec<f64> = log.keys.iter().map(|&k| k as f64 / 1000.0 - off).collect();

    // 1. Groups of clicks.
    let mut groups: Vec<Vec<(f64, f64, f64)>> = Vec::new();
    for c in clicks {
        match groups.last_mut() {
            Some(g) if c.0 - g.last().expect("non-empty").0 < s.group_gap_s => g.push(c),
            _ => groups.push(vec![c]),
        }
    }

    // 2. A segment per group; typing during or right after the group keeps it zoomed.
    let mut segs: Vec<Segment> = groups
        .iter()
        .map(|g| {
            let first = g[0].0;
            let mut last = g.last().expect("non-empty").0;
            for &k in keys.iter().filter(|&&k| k >= first) {
                if k - last < s.group_gap_s {
                    last = last.max(k);
                } else if k > last {
                    break;
                }
            }
            let (min_x, max_x) = g.iter().fold((1.0f64, 0.0f64), |(a, b), c| (a.min(c.1), b.max(c.1)));
            let (min_y, max_y) = g.iter().fold((1.0f64, 0.0f64), |(a, b), c| (a.min(c.2), b.max(c.2)));
            let spread = (max_x - min_x).max(max_y - min_y);
            let depth = (if spread > 0.4 { s.zoom_in * 0.9 } else { s.zoom_in }).clamp(1.25, 3.0).min(s.zoom_in.max(1.0));
            // Clicks that would not fit in the middle of the zoomed view: follow the cursor.
            let follow = spread > s.deadzone / depth;
            Segment { start: first - s.ease_in_s, end: last + s.hold_s, depth, aim: (g[0].1, g[0].2), follow }
        })
        .collect();

    // 3. Merge zooms that would almost touch.
    let mut merged: Vec<Segment> = Vec::with_capacity(segs.len());
    for seg in segs.drain(..) {
        match merged.last_mut() {
            Some(m) if seg.start - (m.end + s.ease_out_s) < s.merge_gap_s => {
                m.end = m.end.max(seg.end);
                m.follow = true; // two places: follow between them
                m.depth = m.depth.min(seg.depth);
            }
            _ => merged.push(seg),
        }
    }
    merged
}

/// Zoom level at source time `t` (1.0 = no zoom).
fn level(segs: &[Segment], t: f64, s: &ZoomSettings) -> (f64, Option<usize>) {
    let i = segs.partition_point(|g| g.end + s.ease_out_s < t);
    let Some(g) = segs.get(i) else { return (1.0, None) };
    if t < g.start {
        return (1.0, None);
    }
    let e = if t < g.start + s.ease_in_s {
        ease((t - g.start) / s.ease_in_s)
    } else if t <= g.end {
        1.0
    } else {
        1.0 - ease((t - g.end) / s.ease_out_s)
    };
    (1.0 + (g.depth - 1.0) * e, Some(i))
}

#[derive(Debug, Clone, Copy)]
struct Spring {
    x: f64,
    v: f64,
}

impl Spring {
    fn step(&mut self, target: f64, omega: f64, dt: f64) {
        // Sub-steps keep a stiff spring stable at 30 fps.
        let n = 4;
        let h = dt / n as f64;
        for _ in 0..n {
            let a = omega * omega * (target - self.x) - 2.0 * omega * self.v;
            self.v += a * h;
            self.x += self.v * h;
        }
    }
}

#[allow(clippy::too_many_arguments)]
/// The camera rectangle for each output frame, for the zooms `segs` (from `plan`, or
/// edited by hand). `aspect` is the shape of the view
/// (width / height); `to_source` maps an output time to a source time (they differ once
/// silences are cut).
pub fn camera_path(
    log: &CursorLog,
    src_w: f64,
    src_h: f64,
    aspect: f64,
    fps: f64,
    frames: usize,
    to_source: &dyn Fn(f64) -> f64,
    segs: &[Segment],
    s: &ZoomSettings,
) -> Vec<CameraRect> {
    // Widest view of that shape that fits in the source.
    let (ow, oh) = if aspect < src_w / src_h { (src_h * aspect, src_h) } else { (src_w, src_w / aspect) };
    let clamp_centre = |c: f64, view: f64, full: f64| c.clamp(view / 2.0, full - view / 2.0);
    let omega = std::f64::consts::TAU / s.pan_response_s.max(0.05);

    let dt = 1.0 / fps;
    let mut out = Vec::with_capacity(frames);
    let (mut cx, mut cy) = (Spring { x: src_w / 2.0, v: 0.0 }, Spring { x: src_h / 2.0, v: 0.0 });
    let (mut tx, mut ty) = (src_w / 2.0, src_h / 2.0);
    // The target, glided (a one-pole low-pass ahead of the spring: together they start and
    // stop the camera gently instead of with a kick).
    let (mut gx, mut gy) = (tx, ty);
    let mut view_w = ow;
    let mut current: Option<usize> = None;

    for i in 0..frames {
        let t = to_source(i as f64 * dt);
        let (z, seg) = level(segs, t, s);
        if let Some(k) = seg {
            let g = &segs[k];
            let (vw, vh) = (ow / g.depth, oh / g.depth);
            view_w = vw;
            if current != Some(k) {
                // A new zoom: aim at its first click.
                (tx, ty) = (g.aim.0 * src_w, g.aim.1 * src_h);
            } else if g.follow && let Some((px, py)) = log.position(t + s.offset_s).map(|(x, y)| (x * src_w, y * src_h)) {
                // Move just far enough to bring the cursor back inside the dead zone.
                let (hx, hy) = (vw * s.deadzone / 2.0, vh * s.deadzone / 2.0);
                if px > tx + hx { tx = px - hx } else if px < tx - hx { tx = px + hx }
                if py > ty + hy { ty = py - hy } else if py < ty - hy { ty = py + hy }
            }
            tx = clamp_centre(tx, vw, src_w);
            ty = clamp_centre(ty, vh, src_h);
        }
        current = seg;

        if i == 0 {
            (gx, gy) = (tx, ty);
            (cx.x, cy.x) = (tx, ty);
        } else {
            // Small moves glide slowly; when the camera falls far behind (a quick move across
            // the screen) it catches up faster, so the cursor does not leave the view for long.
            let behind = (tx - cx.x).hypot(ty - cy.x) / view_w.max(1.0);
            let urgency = 1.0 + CATCH_UP * behind;
            let glide = if s.pan_smooth_s > 0.0 { 1.0 - (-dt * urgency / s.pan_smooth_s).exp() } else { 1.0 };
            gx += (tx - gx) * glide;
            gy += (ty - gy) * glide;
            cx.step(gx, omega * urgency.sqrt(), dt);
            cy.step(gy, omega * urgency.sqrt(), dt);
        }
        let (w, h) = (ow / z, oh / z);
        let (x, y) = (clamp_centre(cx.x, w, src_w) - w / 2.0, clamp_centre(cy.x, h, src_h) - h / 2.0);
        out.push(CameraRect { x, y, w, h });
    }
    out
}

/// A click ring to draw on one output frame, in output pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ring {
    pub x: f64,
    pub y: f64,
    pub r: f64,
    /// 0..1
    pub alpha: f64,
}

const RING_S: f64 = 0.36;

#[allow(clippy::too_many_arguments)]
/// Rings for every output frame: each click grows a ring from 0.95x to 1.6x that fades
/// over 360 ms. `fg` is where the camera view lands in the output (x, y, w, h).
pub fn click_rings(
    log: &CursorLog,
    cams: &[CameraRect],
    src_w: f64,
    src_h: f64,
    fg: (f64, f64, f64, f64),
    fps: f64,
    to_source: &dyn Fn(f64) -> f64,
    offset_s: f64,
) -> Vec<Vec<Ring>> {
    let clicks: Vec<(f64, f64, f64)> = log
        .clicks
        .iter()
        .map(|c| {
            let (x, y) = log.normalise(c.1, c.2);
            (c.0 as f64 / 1000.0 - offset_s, x * src_w, y * src_h)
        })
        .collect();
    let base = 0.028 * fg.2.min(fg.3);
    let mut out = vec![Vec::new(); cams.len()];
    if clicks.is_empty() {
        return out;
    }
    for (i, cam) in cams.iter().enumerate() {
        let t = to_source(i as f64 / fps);
        let from = clicks.partition_point(|c| c.0 < t - RING_S);
        for c in clicks[from..].iter().take_while(|c| c.0 <= t) {
            let p = ((t - c.0) / RING_S).clamp(0.0, 1.0);
            let k = fg.2 / cam.w;
            let (x, y) = (fg.0 + (c.1 - cam.x) * k, fg.1 + (c.2 - cam.y) * k);
            if x < fg.0 || y < fg.1 || x > fg.0 + fg.2 || y > fg.1 + fg.3 {
                continue;
            }
            let grow = 1.0 - (1.0 - p).powi(3);
            out[i].push(Ring { x, y, r: base * (0.95 + 0.65 * grow), alpha: 0.9 * (1.0 - p).powf(1.5) });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cursor::Rect;

    fn log_with_clicks(clicks: &[(u64, i32, i32)]) -> CursorLog {
        let mut l = CursorLog::new(Rect { left: 0, top: 0, width: 2560, height: 1440 });
        l.moves = std::iter::once((0, 1280, 720)).chain(clicks.iter().copied()).collect();
        l.clicks = clicks.to_vec();
        l
    }

    #[test]
    fn ease_runs_from_0_to_1_smoothly() {
        assert!(ease(0.0).abs() < 1e-6 && (ease(1.0) - 1.0).abs() < 1e-6);
        assert!((ease(0.5) - 0.7294).abs() < 1e-3); // fast start, gentle landing
        assert!((0..100).all(|i| ease(i as f64 / 100.0) <= ease((i + 1) as f64 / 100.0)));
    }

    #[test]
    fn clicks_group_and_merge() {
        let s = ZoomSettings::default();
        // Two clicks 2 s apart: one zoom. A click 10 s later: another.
        let log = log_with_clicks(&[(5000, 100, 100), (7000, 120, 110), (17000, 2000, 1000)]);
        let p = plan(&log, &s);
        assert_eq!(p.len(), 2);
        assert!((p[0].start - 4.4).abs() < 1e-9 && (p[0].end - 8.5).abs() < 1e-9);
        assert!(!p[0].follow);
        // 3.5 s apart: separate groups, but the zooms nearly touch, so they merge.
        let p = plan(&log_with_clicks(&[(5000, 100, 100), (8500, 2400, 1300)]), &s);
        assert_eq!(p.len(), 1);
        assert!(p[0].follow);
    }

    #[test]
    fn typing_keeps_the_zoom() {
        let s = ZoomSettings::default();
        let mut log = log_with_clicks(&[(5000, 100, 100)]);
        log.keys = vec![6000, 8000, 10000];
        let p = plan(&log, &s);
        assert!((p[0].end - 11.5).abs() < 1e-9, "{p:?}");
    }

    #[test]
    fn zooms_in_on_click_then_back_out() {
        let s = ZoomSettings::default();
        let log = log_with_clicks(&[(3000, 2400, 200)]);
        let path = camera_path(&log, 2560.0, 1440.0, 1.0, 60.0, 60 * 12, &|t| t, &plan(&log, &s), &s);

        // Start: square overview, full height, centred.
        let p0 = path[0];
        assert!((p0.w - 1440.0).abs() < 1e-6 && (p0.h - 1440.0).abs() < 1e-6);
        assert!((p0.x - 560.0).abs() < 1e-6);

        // At the click: fully zoomed in. A bit later: pinned to the top-right corner it clicked.
        assert!((path[180].w - 1440.0 / 1.8).abs() < 1.0, "{:?}", path[180]);
        let p = path[60 * 4];
        assert!((p.x + p.w - 2560.0).abs() < 2.0 && p.y.abs() < 2.0, "{p:?}");

        // Long after: zoomed back out.
        assert!((path[60 * 11].w - 1440.0).abs() < 1e-6);

        // Never leaves the frame.
        assert!(path.iter().all(|r| r.x >= -1e-6 && r.y >= -1e-6 && r.x + r.w <= 2560.0 + 1e-6 && r.y + r.h <= 1440.0 + 1e-6));
    }

    #[test]
    fn landscape_view_keeps_the_source_shape() {
        let s = ZoomSettings::default();
        let log = log_with_clicks(&[(1000, 1280, 720)]);
        let path = camera_path(&log, 2560.0, 1440.0, 16.0 / 9.0, 30.0, 90, &|t| t, &plan(&log, &s), &s);
        assert!((path[0].w - 2560.0).abs() < 1e-6 && (path[0].h - 1440.0).abs() < 1e-6);
        assert!((path[30].w / path[30].h - 16.0 / 9.0).abs() < 1e-6);
    }

    /// Smoothness on a real cursor log:
    /// `SCALER_LOG=<x.cursor.json> cargo test -p scaler-core camera_smoothness -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn camera_smoothness() {
        let log = CursorLog::load(std::path::Path::new(&std::env::var("SCALER_LOG").expect("SCALER_LOG"))).unwrap();
        let (w, h) = (log.monitor.width as f64, log.monitor.height as f64);
        let env = |k: &str, d: f64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
        let s = ZoomSettings { pan_response_s: env("PAN", PAN_RESPONSE_S), pan_smooth_s: env("SMOOTH", PAN_SMOOTH_S), ..ZoomSettings::default() };
        let segs = plan(&log, &s);
        let fps = 60.0;
        let frames = (log.duration_s() * fps) as usize;
        let cams = camera_path(&log, w, h, 1.0, fps, frames, &|t| t, &segs, &s);
        // Centre of the view per frame; speed and acceleration in view-widths per second.
        let c: Vec<(f64, f64, f64)> = cams.iter().map(|r| (r.x + r.w / 2.0, r.y + r.h / 2.0, r.w)).collect();
        let (mut acc, mut flips, mut moving, mut max_acc) = (Vec::new(), 0, 0, 0.0f64);
        let mut last_sign = 0.0;
        for i in 2..c.len() {
            let v1 = ((c[i - 1].0 - c[i - 2].0).hypot(c[i - 1].1 - c[i - 2].1)) / c[i].2 * fps;
            let v2 = ((c[i].0 - c[i - 1].0).hypot(c[i].1 - c[i - 1].1)) / c[i].2 * fps;
            let a = (v2 - v1) * fps;
            if v2 > 0.02 {
                moving += 1;
                acc.push(a.abs());
                max_acc = max_acc.max(a.abs());
                if a.abs() > 0.5 && a.signum() != last_sign {
                    flips += 1;
                    last_sign = a.signum();
                }
            }
        }
        // While following: how often the cursor is outside the view.
        let (mut follow_frames, mut lost, mut far) = (0, 0, 0);
        for (i, r) in cams.iter().enumerate() {
            let t = i as f64 / fps;
            if segs.iter().any(|g| g.follow && t >= g.start + s.ease_in_s && t <= g.end)
                && let Some((x, y)) = log.position(t)
            {
                follow_frames += 1;
                let (px, py) = (x * w, y * h);
                if px < r.x || px > r.x + r.w || py < r.y || py > r.y + r.h {
                    lost += 1;
                }
                let m = r.w * 0.15;
                if px < r.x - m || px > r.x + r.w + m || py < r.y - m || py > r.y + r.h + m {
                    far += 1;
                }
            }
        }
        println!(
            "cursor out of view while following: {:.1}% (far out {:.1}%) of {:.1} s",
            100.0 * lost as f64 / follow_frames.max(1) as f64,
            100.0 * far as f64 / follow_frames.max(1) as f64,
            follow_frames as f64 / fps
        );
        acc.sort_by(f64::total_cmp);
        let p = |q: f64| acc.get(((acc.len() as f64 * q) as usize).min(acc.len().saturating_sub(1))).copied().unwrap_or(0.0);
        println!(
            "segments {} (follow {}), moving {:.1} s, accel flips/s {:.2}, accel p50 {:.2} p95 {:.2} max {:.2} (view widths/s^2)",
            segs.len(),
            segs.iter().filter(|g| g.follow).count(),
            moving as f64 / fps,
            flips as f64 / (moving as f64 / fps).max(0.1),
            p(0.5),
            p(0.95),
            max_acc
        );
    }

    #[test]
    fn no_clicks_no_zoom() {
        let s = ZoomSettings::default();
        let mut log = log_with_clicks(&[]);
        log.moves = (0..100).map(|i| (i * 50, 1280 + (i as i32 % 2) * 400, 720)).collect();
        let path = camera_path(&log, 2560.0, 1440.0, 1.0, 60.0, 300, &|t| t, &plan(&log, &s), &s);
        assert!(path.iter().all(|r| (r.x - path[0].x).abs() < 1e-9 && (r.w - 1440.0).abs() < 1e-9));
    }

    #[test]
    fn rings_appear_after_a_click_and_fade() {
        let log = log_with_clicks(&[(1000, 1280, 720)]);
        let cams = vec![CameraRect { x: 0.0, y: 0.0, w: 2560.0, h: 1440.0 }; 60];
        let rings = click_rings(&log, &cams, 2560.0, 1440.0, (0.0, 0.0, 1280.0, 720.0), 30.0, &|t| t, 0.0);
        assert!(rings[29].is_empty());
        let r = rings[31][0];
        assert!((r.x - 640.0).abs() < 1e-6 && (r.y - 360.0).abs() < 1e-6);
        assert!(rings[35][0].alpha < r.alpha && rings[35][0].r > r.r);
        assert!(rings[45].is_empty());
    }
}

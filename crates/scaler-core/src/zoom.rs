//! Auto-zoom camera: zooms in while the user clicks or types, follows the cursor,
//! and eases every move with critically damped springs (no overshoot, no jitter).

use serde::{Deserialize, Serialize};

use crate::cursor::CursorLog;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ZoomSettings {
    /// Width / height of the window shown in the vertical video (1.0 = square).
    pub window_aspect: f64,
    /// Zoom while focused, relative to the widest view that fits the window.
    pub zoom_in: f64,
    /// Start zooming this long before a click or key press.
    pub lead_s: f64,
    /// Stay zoomed this long after the last activity.
    pub hold_s: f64,
    /// Activity closer together than this keeps the zoom continuous.
    pub merge_gap_s: f64,
    /// The camera recentres only when the cursor leaves this central fraction of the view.
    pub deadzone: f64,
    /// Spring speeds (rad/s): higher is snappier.
    pub pan_speed: f64,
    pub zoom_speed: f64,
    /// Shift the cursor log by this many seconds if it is out of sync with the video.
    pub offset_s: f64,
}

impl Default for ZoomSettings {
    fn default() -> Self {
        ZoomSettings {
            window_aspect: 1.0,
            zoom_in: 1.8,
            lead_s: 0.4,
            hold_s: 2.5,
            merge_gap_s: 1.5,
            deadzone: 0.6,
            pan_speed: 5.0,
            zoom_speed: 3.5,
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

#[derive(Debug, Clone, Copy)]
struct Spring {
    x: f64,
    v: f64,
}

impl Spring {
    fn step(&mut self, target: f64, omega: f64, dt: f64) {
        let a = omega * omega * (target - self.x) - 2.0 * omega * self.v;
        self.v += a * dt;
        self.x += self.v * dt;
    }
}

/// Merge `[t - lead, t + hold]` around every activity time into focus intervals.
pub fn focus_intervals(activity: &[f64], s: &ZoomSettings) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::new();
    for &t in activity {
        let (a, b) = (t - s.lead_s, t + s.hold_s);
        match out.last_mut() {
            Some(last) if a <= last.1 + s.merge_gap_s => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// The camera rectangle for each output frame.
///
/// `to_source` maps an output time to a source time (they differ once silences are cut).
pub fn camera_path(
    log: &CursorLog,
    src_w: f64,
    src_h: f64,
    fps: f64,
    frames: usize,
    to_source: &dyn Fn(f64) -> f64,
    s: &ZoomSettings,
) -> Vec<CameraRect> {
    // Widest window-shaped view that fits in the source.
    let (ow, oh) = if s.window_aspect < src_w / src_h { (src_h * s.window_aspect, src_h) } else { (src_w, src_w / s.window_aspect) };
    let intervals = focus_intervals(&log.activity_times(), s);
    let focused = |t: f64| {
        let i = intervals.partition_point(|iv| iv.1 < t);
        intervals.get(i).is_some_and(|iv| iv.0 <= t)
    };
    let clamp_centre = |c: f64, view: f64, full: f64| c.clamp(view / 2.0, full - view / 2.0);

    let dt = 1.0 / fps;
    let mut out = Vec::with_capacity(frames);
    let (mut cx, mut cy, mut z) = (Spring { x: src_w / 2.0, v: 0.0 }, Spring { x: src_h / 2.0, v: 0.0 }, Spring { x: 1.0, v: 0.0 });
    let (mut tx, mut ty) = (src_w / 2.0, src_h / 2.0);
    let mut was_focused = false;

    for i in 0..frames {
        let t = to_source(i as f64 * dt) + s.offset_s;
        let (px, py) = log.position(t).map(|(x, y)| (x * src_w, y * src_h)).unwrap_or((src_w / 2.0, src_h / 2.0));
        let is_focused = focused(t);
        let tz = if is_focused { s.zoom_in } else { 1.0 };
        let (vw, vh) = (ow / tz, oh / tz);

        if is_focused && !was_focused {
            // Entering focus: aim at what was clicked, or else at the cursor.
            let (ax, ay) = log.click_at(t + s.lead_s, s.lead_s * 2.0).map(|(x, y)| (x * src_w, y * src_h)).unwrap_or((px, py));
            tx = ax;
            ty = ay;
        } else if (px - tx).abs() > vw * s.deadzone / 2.0 || (py - ty).abs() > vh * s.deadzone / 2.0 {
            tx = px;
            ty = py;
        }
        was_focused = is_focused;
        tx = clamp_centre(tx, vw, src_w);
        ty = clamp_centre(ty, vh, src_h);

        if i == 0 {
            (cx.x, cy.x, z.x) = (tx, ty, tz);
        } else {
            cx.step(tx, s.pan_speed, dt);
            cy.step(ty, s.pan_speed, dt);
            z.step(tz, s.zoom_speed, dt);
        }

        let zz = z.x.max(1.0);
        let (w, h) = (ow / zz, oh / zz);
        let (x, y) = (clamp_centre(cx.x, w, src_w) - w / 2.0, clamp_centre(cy.x, h, src_h) - h / 2.0);
        out.push(CameraRect { x, y, w, h });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cursor::Rect;

    fn log_with_click_at(t_ms: u64, x: i32, y: i32) -> CursorLog {
        let mut l = CursorLog::new(Rect { left: 0, top: 0, width: 2560, height: 1440 });
        l.moves = vec![(0, 1280, 720), (t_ms, x, y)];
        l.clicks = vec![(t_ms, x, y)];
        l
    }

    #[test]
    fn intervals_merge() {
        let s = ZoomSettings::default();
        let iv = focus_intervals(&[1.0, 2.0, 10.0], &s);
        assert_eq!(iv.len(), 2);
        assert_eq!(iv[0], (0.6, 4.5));
    }

    #[test]
    fn zooms_in_on_click_then_back_out() {
        let s = ZoomSettings::default();
        let log = log_with_click_at(3000, 2400, 200);
        let path = camera_path(&log, 2560.0, 1440.0, 60.0, 60 * 12, &|t| t, &s);

        // Start: square overview, full height, centred.
        let p0 = path[0];
        assert!((p0.w - 1440.0).abs() < 1e-6 && (p0.h - 1440.0).abs() < 1e-6);
        assert!((p0.x - 560.0).abs() < 1e-6);

        // 1.5 s after the click: zoomed in, pinned to the top-right corner it clicked.
        let p = path[60 * 4 + 30];
        assert!((p.w - 1440.0 / 1.8).abs() < 5.0, "{p:?}");
        assert!((p.x + p.w - 2560.0).abs() < 2.0 && p.y.abs() < 2.0, "{p:?}");

        // Long after: zoomed back out.
        assert!((path[60 * 11].w - 1440.0).abs() < 5.0);

        // Never leaves the frame.
        assert!(path.iter().all(|r| r.x >= -1e-6 && r.y >= -1e-6 && r.x + r.w <= 2560.0 + 1e-6 && r.y + r.h <= 1440.0 + 1e-6));
    }

    #[test]
    fn small_movements_do_not_move_the_camera() {
        let s = ZoomSettings::default();
        let mut log = CursorLog::new(Rect { left: 0, top: 0, width: 2560, height: 1440 });
        log.moves = (0..100).map(|i| (i * 50, 1280 + (i as i32 % 2) * 40, 720)).collect();
        let path = camera_path(&log, 2560.0, 1440.0, 60.0, 300, &|t| t, &s);
        assert!(path.iter().all(|r| (r.x - path[0].x).abs() < 1e-9));
    }
}

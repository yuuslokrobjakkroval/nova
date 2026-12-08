//! Auto-zoom camera. Clicks become zoom segments (rules from Iitz, f:/Project/App/dolly,
//! MIT, same author):
//!
//! - a zoom starts 0.45 s before a click, so it is all the way in as you click (the log is
//!   known in advance); more clicks (or key presses) keep it
//!   in, and once nothing happens for "zoom out after" (1.5 s, or 3 s) it moves out over
//!   0.6 s. A click after that starts a new zoom;
//! - a click while the view is still moving out zooms back in from where it is;
//! - depth is the chosen zoom for close clicks, less when they are spread out;
//! - close clicks hold on the first click; spread-out ones follow the cursor, moving only
//!   when it leaves the middle of the view, just far enough to bring it back.
//!
//! Zooming in reacts at once and lands gently (cubic-bezier 0.3, 0.45, 0.15, 1); zooming
//! out is a calm ease in and out (0.45, 0, 0.25, 1). The scale changes evenly to the eye
//! (in log space), and while it zooms the view glides from where it was to the click, so
//! the clicked spot moves steadily to the middle instead of swinging past it. Between
//! zooms the pan is a critically damped spring (no overshoot, no jitter).

use serde::{Deserialize, Serialize};

use crate::cursor::CursorLog;
use crate::cursor::Shape;
use crate::pointer::CursorMark;
use crate::style::ClickEffect;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ZoomSettings {
    /// Width / height of the window shown in the vertical video (1.0 = square).
    pub window_aspect: f64,
    /// Zoom on close-together clicks, relative to the widest view.
    pub zoom_in: f64,
    /// Clicks closer together than this form one zoom (see `zoom_out_after`).
    pub group_gap_s: f64,
    /// Zooming in takes this long, from the first click.
    pub ease_in_s: f64,
    /// Stay zoomed this long after the last click or key press (see `zoom_out_after`).
    pub hold_s: f64,
    pub ease_out_s: f64,
    /// Zooms that start less than this after the one before starts moving out become one
    /// (0: only overlapping ones; the app always zooms out after `hold_s`).
    pub merge_gap_s: f64,
    /// Following: the camera moves only when the cursor leaves this central fraction of the view.
    pub deadzone: f64,
    /// Following: how quickly the camera catches up (seconds).
    pub pan_response_s: f64,
    /// Where the camera heads glides there over about this long, so a twitch of the mouse
    /// or a jump to the next zoom never jerks the view (seconds).
    pub pan_smooth_s: f64,
    /// Following: aim where the cursor will be this much later (seconds). The glide and the
    /// spring make the view trail the cursor; the whole log is known before rendering, so
    /// looking ahead lets the view move with the cursor instead of after it.
    pub pan_lead_s: f64,
    /// Shift the cursor log by this many seconds if it is out of sync with the video.
    pub offset_s: f64,
}

// Tuned on real cursor logs with the `camera_smoothness` test: against the old stiff spring
// (0.4 s, no glide) the view's acceleration changes direction a third as often and peaks
// about four times lower, and the cursor stays in view.
const PAN_RESPONSE_S: f64 = 0.7;
const PAN_SMOOTH_S: f64 = 0.2;
/// About the delay of the glide and the spring together (measured with `camera_smoothness`).
const PAN_LEAD_S: f64 = 0.3;
/// How much faster the camera moves per view-width it is behind.
const CATCH_UP: f64 = 1.5;
/// Zoom out once there has been no click or key press for this long (the default).
pub const ZOOM_OUT_AFTER_S: f64 = 1.5;

impl ZoomSettings {
    /// Zoom out once there has been no click or key press for `secs` (1.5 or 3 in the app);
    /// a click after that is a new zoom.
    pub fn zoom_out_after(mut self, secs: f64) -> Self {
        let secs = if secs.is_finite() { secs.clamp(0.5, 10.0) } else { ZOOM_OUT_AFTER_S };
        self.group_gap_s = secs;
        self.hold_s = secs;
        self
    }
}

impl Default for ZoomSettings {
    fn default() -> Self {
        ZoomSettings {
            window_aspect: 1.0,
            zoom_in: 1.8,
            group_gap_s: ZOOM_OUT_AFTER_S,
            ease_in_s: 0.45,
            hold_s: ZOOM_OUT_AFTER_S,
            ease_out_s: 0.6,
            merge_gap_s: 0.0,
            deadzone: 0.6,
            pan_response_s: PAN_RESPONSE_S,
            pan_smooth_s: PAN_SMOOTH_S,
            pan_lead_s: PAN_LEAD_S,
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

/// cubic-bezier(0.45, 0, 0.25, 1), solved for y at x = t: zooming out.
pub fn ease(t: f64) -> f64 {
    bezier((0.45, 0.0, 0.25, 1.0), t)
}

/// cubic-bezier(0.3, 0.45, 0.15, 1): zooming in, moving from the first frame and settling softly.
pub fn ease_in(t: f64) -> f64 {
    bezier((0.3, 0.45, 0.15, 1.0), t)
}

fn bezier((x1, y1, x2, y2): (f64, f64, f64, f64), t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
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
            // In by the time of the click; a zoom that would end right away still holds a moment.
            let start = (first - s.ease_in_s).max(0.0);
            Segment { start, end: (last + s.hold_s).max(first + 0.5), depth, aim: (g[0].1, g[0].2), follow }
        })
        .collect();

    // 3. Merge zooms that would almost touch.
    let mut merged: Vec<Segment> = Vec::with_capacity(segs.len());
    for seg in segs.drain(..) {
        match merged.last_mut() {
            Some(m) if seg.start - m.end < s.merge_gap_s => {
                m.end = m.end.max(seg.end);
                m.follow = true; // two places: follow between them
                m.depth = m.depth.min(seg.depth);
            }
            _ => merged.push(seg),
        }
    }
    merged
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    /// Zooming in: eased progress 0..1.
    In(f64),
    Hold,
    /// Zooming out: eased progress 0..1.
    Out(f64),
}

/// Which zoom is on at source time `t`, and how far along it is.
fn phase(segs: &[Segment], t: f64, s: &ZoomSettings) -> Option<(usize, Phase)> {
    let mut i = segs.partition_point(|g| g.end + s.ease_out_s < t);
    // A zoom that starts while the one before is still moving out takes over from it.
    while segs.get(i + 1).is_some_and(|n| t >= n.start) {
        i += 1;
    }
    let g = segs.get(i)?;
    if t < g.start {
        return None;
    }
    Some((
        i,
        if t < g.start + s.ease_in_s {
            Phase::In(ease_in((t - g.start) / s.ease_in_s))
        } else if t <= g.end {
            Phase::Hold
        } else {
            Phase::Out(ease((t - g.end) / s.ease_out_s))
        },
    ))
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
    // Where the view was and how far it was zoomed when the current move began.
    let (mut from, mut from_z) = ((src_w / 2.0, src_h / 2.0), 1.0f64);
    let mut z = 1.0f64;
    let mut out_started = false;

    for i in 0..frames {
        let t = to_source(i as f64 * dt);
        let ph = phase(segs, t, s);
        let seg = ph.map(|p| p.0);
        if let Some((k, _)) = ph {
            let g = &segs[k];
            let (vw, vh) = (ow / g.depth, oh / g.depth);
            view_w = vw;
            if current != Some(k) {
                // A new zoom: aim at its first click, from wherever the view is now.
                (tx, ty) = (g.aim.0 * src_w, g.aim.1 * src_h);
                from = (cx.x, cy.x);
                from_z = z;
                out_started = false;
            } else if g.follow
                // While zooming in the view heads for the click; following starts once it is in.
                && !matches!(ph, Some((_, Phase::In(_))))
                && let Some((px, py)) = log.position(t + s.offset_s + s.pan_lead_s.max(0.0)).map(|(x, y)| (x * src_w, y * src_h)) {
                // Move just far enough to bring the cursor back inside the dead zone.
                let (hx, hy) = (vw * s.deadzone / 2.0, vh * s.deadzone / 2.0);
                if px > tx + hx { tx = px - hx } else if px < tx - hx { tx = px + hx }
                if py > ty + hy { ty = py - hy } else if py < ty - hy { ty = py + hy }
            }
            tx = clamp_centre(tx, vw, src_w);
            ty = clamp_centre(ty, vh, src_h);
        }
        current = seg;

        // Zoom level: even steps to the eye (log space).
        let lerp_z = |a: f64, b: f64, e: f64| (a.ln() + (b.ln() - a.ln()) * e).exp();
        let mut glide_to: Option<(f64, f64)> = None;
        match ph {
            Some((k, Phase::In(e))) => {
                let depth = segs[k].depth;
                z = lerp_z(from_z, depth, e);
                // The view glides to the target as the zoom closes in: progress measured in
                // 1/zoom, so the target moves to the middle at an even pace on screen.
                let u = if (1.0 / from_z - 1.0 / depth).abs() > 1e-6 { ((1.0 / from_z - 1.0 / z) / (1.0 / from_z - 1.0 / depth)).clamp(0.0, 1.0) } else { e };
                glide_to = Some((from.0 + (tx - from.0) * u, from.1 + (ty - from.1) * u));
            }
            Some((k, Phase::Hold)) => z = segs[k].depth,
            Some((k, Phase::Out(e))) => {
                let depth = segs[k].depth;
                if !out_started {
                    out_started = true;
                    from = (cx.x, cy.x);
                }
                z = lerp_z(depth, 1.0, e);
                let u = if depth > 1.0 + 1e-6 { ((1.0 / depth - 1.0 / z) / (1.0 / depth - 1.0)).clamp(0.0, 1.0) } else { e };
                glide_to = Some((from.0 + (src_w / 2.0 - from.0) * u, from.1 + (src_h / 2.0 - from.1) * u));
                (tx, ty) = (src_w / 2.0, src_h / 2.0);
            }
            None => z = 1.0,
        }

        if i == 0 {
            (gx, gy) = (tx, ty);
            (cx.x, cy.x) = (tx, ty);
        }
        if let Some((x, y)) = glide_to {
            // Zooming: the view follows the glide exactly; the spring picks up from there.
            (gx, gy) = (x, y);
            (cx.x, cy.x, cx.v, cy.v) = (x, y, 0.0, 0.0);
        } else if i > 0 {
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

/// The 3D lean of the recording for one frame (`ZoomLook::Tilt`), in radians: `ry` turns
/// it about the vertical axis (positive: the right side comes closer), `rx` about the
/// horizontal one (positive: the bottom comes closer). It grows with the zoom and leans
/// toward the part of the screen the camera looks at; flat when zoomed out.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Tilt {
    pub rx: f64,
    pub ry: f64,
    /// 0 (flat) to 1 (fully leaning), to scale the recording down a little as it leans.
    pub amount: f64,
}

/// Most lean about each axis (degrees), and the always-there lean once zoomed in.
const TILT_MAX_Y: f64 = 9.0;
const TILT_MAX_X: f64 = 6.0;
const TILT_BASE_X: f64 = 3.5;
/// The camera's distance from the screen, in screen widths (larger: flatter perspective).
pub const TILT_FOCAL: f64 = 1.8;

/// The lean for camera `cam` on a `src_w`×`src_h` recording whose widest view is `full_w` wide.
/// The editor preview does the same sum (frontend `lib/editor.ts` `tiltAt`).
pub fn tilt(cam: &CameraRect, src_w: f64, src_h: f64, full_w: f64) -> Tilt {
    let z = full_w / cam.w.max(1.0);
    // Grows over the first 0.6x of zoom, eased.
    let p = ((z - 1.0) / 0.6).clamp(0.0, 1.0);
    let amount = p * p * (3.0 - 2.0 * p);
    if amount <= 0.0 {
        return Tilt::default();
    }
    let nx = (((cam.x + cam.w / 2.0) / src_w - 0.5) / 0.3).clamp(-1.0, 1.0);
    let ny = (((cam.y + cam.h / 2.0) / src_h - 0.5) / 0.3).clamp(-1.0, 1.0);
    Tilt {
        ry: (TILT_MAX_Y * nx * amount).to_radians(),
        rx: ((TILT_BASE_X + TILT_MAX_X * ny).clamp(-TILT_MAX_X, TILT_MAX_X + TILT_BASE_X) * amount).to_radians(),
        amount,
    }
}

/// Maps the flat recording to the leaning one. Coordinates are relative to the
/// recording's centre, in output pixels; `size` is its larger side.
#[derive(Debug, Clone, Copy)]
pub struct Perspective {
    /// Row-major 3x3, flat (x, y, 1) -> leaning (x w, y w, w).
    pub m: [f64; 9],
    pub inv: [f64; 9],
    /// The overall scale-down.
    k: f64,
}

impl Perspective {
    pub fn new(t: Tilt, size: f64) -> Self {
        let f = TILT_FOCAL * size;
        let (st, ct) = t.ry.sin_cos();
        let (sp, cp) = t.rx.sin_cos();
        // z points away from the viewer (negative: closer). Turn (x, y, 0) about y so the
        // right side comes closer, (x ct, y, -x st), then about x so the bottom does:
        let (r00, r01) = (ct, 0.0);
        let (r10, r11) = (-st * sp, cp);
        let (r20, r21) = (-st * cp, -sp);
        // Scaled down a little as it leans, so the near side stays inside the frame.
        let k = 1.0 - 0.05 * t.amount;
        // x_out = k f x' / (f + z'), y_out likewise.
        let m = [k * f * r00, k * f * r01, 0.0, k * f * r10, k * f * r11, 0.0, r20, r21, f];
        Perspective { m, inv: invert3(&m), k }
    }

    /// Flat -> leaning, with the local scale there (for ring sizes).
    pub fn forward(&self, x: f64, y: f64) -> (f64, f64, f64) {
        let m = &self.m;
        let w = m[6] * x + m[7] * y + m[8];
        ((m[0] * x + m[1] * y + m[2]) / w, (m[3] * x + m[4] * y + m[5]) / w, self.k * m[8] / w)
    }

    /// Leaning -> flat.
    pub fn back(&self, x: f64, y: f64) -> (f64, f64) {
        let m = &self.inv;
        let w = m[6] * x + m[7] * y + m[8];
        ((m[0] * x + m[1] * y + m[2]) / w, (m[3] * x + m[4] * y + m[5]) / w)
    }
}

fn invert3(m: &[f64; 9]) -> [f64; 9] {
    let [a, b, c, d, e, f, g, h, i] = *m;
    let (ca, cb, cc) = (e * i - f * h, -(d * i - f * g), d * h - e * g);
    let k = 1.0 / (a * ca + b * cb + c * cc);
    [
        ca * k, -(b * i - c * h) * k, (b * f - c * e) * k,
        cb * k, (a * i - c * g) * k, -(a * f - c * d) * k,
        cc * k, -(a * h - b * g) * k, (a * e - b * d) * k,
    ]
}

/// A click ring to draw on one output frame, in output pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ring {
    pub x: f64,
    pub y: f64,
    pub r: f64,
    /// 0..1
    pub alpha: f64,
    /// A filled dot instead of a ring.
    pub dot: bool,
}

const RING_S: f64 = 0.36;
/// Ripple: the second ring starts this much later.
const RIPPLE_GAP_S: f64 = 0.14;

#[allow(clippy::too_many_arguments)]
/// Click effects for every output frame. Ring: each click grows a ring from 0.95x to 1.6x
/// that fades over 360 ms. Ripple: the same, and a second, fainter ring 140 ms later.
/// Dot: a soft dot that swells a little and fades. `fg` is where the camera view lands in
/// the output (x, y, w, h).
pub fn click_rings(
    log: &CursorLog,
    cams: &[CameraRect],
    src_w: f64,
    src_h: f64,
    fg: (f64, f64, f64, f64),
    fps: f64,
    to_source: &dyn Fn(f64) -> f64,
    offset_s: f64,
    effect: ClickEffect,
) -> Vec<Vec<Ring>> {
    // (delay, alpha) of each shape a click makes.
    let shapes: &[(f64, f64)] = match effect {
        ClickEffect::Ripple => &[(0.0, 0.9), (RIPPLE_GAP_S, 0.6)],
        _ => &[(0.0, 0.9)],
    };
    let dot = effect == ClickEffect::Dot;
    let span = RING_S + shapes.last().map_or(0.0, |s| s.0);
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
        let from = clicks.partition_point(|c| c.0 < t - span);
        for c in clicks[from..].iter().take_while(|c| c.0 <= t) {
            let k = fg.2 / cam.w;
            let (x, y) = (fg.0 + (c.1 - cam.x) * k, fg.1 + (c.2 - cam.y) * k);
            if x < fg.0 || y < fg.1 || x > fg.0 + fg.2 || y > fg.1 + fg.3 {
                continue;
            }
            for &(delay, a) in shapes {
                let age = t - c.0 - delay;
                if !(0.0..=RING_S).contains(&age) {
                    continue;
                }
                let p = age / RING_S;
                let grow = 1.0 - (1.0 - p).powi(3);
                let r = if dot { base * (0.55 + 0.2 * grow) } else { base * (0.95 + 0.65 * grow) };
                out[i].push(Ring { x, y, r, alpha: a * (1.0 - p).powf(1.5), dot });
            }
        }
    }
    out
}

/// The drawn cursor on every output frame (`frames` of them): where the log puts it,
/// seen through that frame's camera (the last one in `cams` when it is shorter), at
/// `unit_src` source pixels per unit. `None` where the cursor is hidden or off the view.
#[allow(clippy::too_many_arguments)]
pub fn cursor_path(
    log: &CursorLog,
    cams: &[CameraRect],
    frames: usize,
    src_w: f64,
    src_h: f64,
    fg: (f64, f64, f64, f64),
    fps: f64,
    to_source: &dyn Fn(f64) -> f64,
    offset_s: f64,
    unit_src: f64,
) -> Vec<Option<CursorMark>> {
    if cams.is_empty() || log.moves.is_empty() {
        return vec![None; frames];
    }
    (0..frames)
        .map(|i| {
            let cam = cams[i.min(cams.len() - 1)];
            // Log times are ahead of the video by `offset_s` (as for clicks).
            let t = to_source(i as f64 / fps) + offset_s;
            let shape = log.shape(t);
            if shape == Shape::Hidden {
                return None;
            }
            let (nx, ny) = log.position(t)?;
            let k = fg.2 / cam.w;
            let (x, y) = (fg.0 + (nx * src_w - cam.x) * k, fg.1 + (ny * src_h - cam.y) * k);
            if x < fg.0 || y < fg.1 || x > fg.0 + fg.2 || y > fg.1 + fg.3 {
                return None;
            }
            Some(CursorMark { x, y, unit: unit_src * k, shape })
        })
        .collect()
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
        // Two clicks 1 s apart: one zoom, out 1.5 s after the second. A click 10 s later: another.
        let log = log_with_clicks(&[(5000, 100, 100), (6000, 120, 110), (16000, 2000, 1000)]);
        let p = plan(&log, &s);
        assert_eq!(p.len(), 2);
        // In by the click: it starts moving 0.45 s before.
        assert!((p[0].start - 4.55).abs() < 1e-9 && (p[0].end - 7.5).abs() < 1e-9);
        assert!(!p[0].follow);
        // 2.5 s apart: it zooms out in between...
        let apart = log_with_clicks(&[(5000, 100, 100), (7500, 2400, 1300)]);
        assert_eq!(plan(&apart, &s).len(), 2);
        // ...unless the zoom holds 3 s.
        let p = plan(&apart, &s.zoom_out_after(3.0));
        assert_eq!(p.len(), 1);
        assert!(p[0].follow);
        // A click that would have to start zooming in before the view goes out: it stays in.
        let p = plan(&log_with_clicks(&[(5000, 100, 100), (6800, 2400, 1300)]), &s);
        assert_eq!(p.len(), 1);
        // Further apart: out at 6.5 s, back in from 7.55 s so it is in at the 8 s click.
        let p = plan(&log_with_clicks(&[(5000, 100, 100), (8000, 2400, 1300)]), &s);
        assert_eq!(p.len(), 2);
        assert!((p[0].end - 6.5).abs() < 1e-9 && (p[1].start - 7.55).abs() < 1e-9);
    }

    #[test]
    fn typing_keeps_the_zoom() {
        let s = ZoomSettings::default();
        let mut log = log_with_clicks(&[(5000, 100, 100)]);
        log.keys = vec![6000, 7000, 8000];
        let p = plan(&log, &s);
        assert!((p[0].end - 9.5).abs() < 1e-9, "{p:?}");
        // A pause in the typing longer than the hold: it zooms out.
        log.keys = vec![6000, 8000];
        let p = plan(&log, &s);
        assert!((p[0].end - 7.5).abs() < 1e-9, "{p:?}");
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

        // Starts 0.45 s before the click (frame 153) and is fully in at the click (frame 180).
        // A bit later: pinned to the top-right corner it clicked.
        assert!((path[152].w - 1440.0).abs() < 1e-6, "{:?}", path[152]);
        assert!(path[156].w < 1440.0 * 0.92, "{:?}", path[156]);
        assert!((path[181].w - 1440.0 / 1.8).abs() < 1.0, "{:?}", path[181]);
        let p = path[60 * 4];
        assert!((p.x + p.w - 2560.0).abs() < 2.0 && p.y.abs() < 2.0, "{p:?}");

        // Long after: zoomed back out.
        assert!((path[60 * 11].w - 1440.0).abs() < 1e-6);

        // Never leaves the frame.
        assert!(path.iter().all(|r| r.x >= -1e-6 && r.y >= -1e-6 && r.x + r.w <= 2560.0 + 1e-6 && r.y + r.h <= 1440.0 + 1e-6));
    }

    #[test]
    fn zooming_moves_steadily_toward_the_click() {
        let s = ZoomSettings::default();
        let log = log_with_clicks(&[(1000, 2000, 400)]);
        let path = camera_path(&log, 2560.0, 1440.0, 16.0 / 9.0, 60.0, 60 * 3, &|t| t, &plan(&log, &s), &s);
        // The view's centre heads for the click without stepping back or past it.
        let cx: Vec<f64> = path.iter().map(|r| r.x + r.w / 2.0).collect();
        assert!(cx.windows(2).take(60 * 2).all(|w| w[1] >= w[0] - 1e-6), "{cx:?}");
        // Scale steps are even to the eye: no frame changes the zoom by more than 7 %.
        let steps: Vec<f64> = path.windows(2).map(|w| (w[0].w / w[1].w).ln().abs()).collect();
        assert!(steps.iter().all(|&d| d < 0.07), "{steps:?}");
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
        let s = ZoomSettings { pan_response_s: env("PAN", PAN_RESPONSE_S), pan_smooth_s: env("SMOOTH", PAN_SMOOTH_S), pan_lead_s: env("LEAD", PAN_LEAD_S), ..ZoomSettings::default() };
        let segs = plan(&log, &s);
        let fps = 60.0;
        let frames = (log.duration_s() * fps) as usize;
        let cams = camera_path(&log, w, h, 1.0, fps, frames, &|t| t, &segs, &s);
        // Centre of the view per frame; speed and acceleration in view-widths per second.
        let c: Vec<(f64, f64, f64)> = cams.iter().map(|r| (r.x + r.w / 2.0, r.y + r.h / 2.0, r.w)).collect();
        let (mut acc, mut flips, mut moving, mut max_acc, mut max_at) = (Vec::new(), 0, 0, 0.0f64, 0.0f64);
        let mut last_sign = 0.0;
        for i in 2..c.len() {
            let v1 = ((c[i - 1].0 - c[i - 2].0).hypot(c[i - 1].1 - c[i - 2].1)) / c[i].2 * fps;
            let v2 = ((c[i].0 - c[i - 1].0).hypot(c[i].1 - c[i - 1].1)) / c[i].2 * fps;
            let a = (v2 - v1) * fps;
            if v2 > 0.02 {
                moving += 1;
                acc.push(a.abs());
                if a.abs() > max_acc {
                    max_at = i as f64 / fps;
                }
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
        // How far the view trails the cursor while following: the shift of the cursor's path
        // that best matches the view's centre (positive: the view is late).
        let follow_at = |t: f64| segs.iter().any(|g| g.follow && t >= g.start + s.ease_in_s + 0.5 && t <= g.end);
        let delay = (-40..=60)
            .map(|k| {
                let d = k as f64 / 100.0;
                let (mut sum, mut n) = (0.0, 0);
                for (i, r) in cams.iter().enumerate() {
                    let t = i as f64 / fps;
                    if follow_at(t) && let Some((x, y)) = log.position(t - d) {
                        sum += (x * w - (r.x + r.w / 2.0)).hypot(y * h - (r.y + r.h / 2.0)) / r.w;
                        n += 1;
                    }
                }
                (d, sum / n.max(1) as f64)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(d, _)| d)
            .unwrap_or(0.0);
        println!("the view trails the cursor by {delay:.2} s");
        acc.sort_by(f64::total_cmp);
        let p = |q: f64| acc.get(((acc.len() as f64 * q) as usize).min(acc.len().saturating_sub(1))).copied().unwrap_or(0.0);
        println!(
            "segments {} (follow {}), moving {:.1} s, accel flips/s {:.2}, accel p50 {:.2} p95 {:.2} max {:.2} at {max_at:.2} s (view widths/s^2)",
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
    fn tilt_leans_toward_the_view_and_flattens_out() {
        let full = CameraRect { x: 320.0, y: 0.0, w: 1440.0, h: 1440.0 };
        assert_eq!(tilt(&full, 2560.0, 1440.0, 1440.0), Tilt::default());
        // Zoomed in on the top right: the right side comes closer, the top too.
        let cam = CameraRect { x: 1760.0, y: 0.0, w: 800.0, h: 800.0 };
        let t = tilt(&cam, 2560.0, 1440.0, 1440.0);
        assert!(t.ry > 0.1 && t.rx < 0.0 && t.amount == 1.0, "{t:?}");
        let p = Perspective::new(t, 1000.0);
        // The right edge is drawn taller than the left one, the top wider than the bottom.
        let h = |x: f64| p.forward(x, 400.0).1 - p.forward(x, -400.0).1;
        assert!(h(500.0) > h(-500.0));
        let w = |y: f64| p.forward(500.0, y).0 - p.forward(-500.0, y).0;
        assert!(w(-400.0) > w(400.0));
        // back() undoes forward().
        let (x, y, _) = p.forward(123.0, -321.0);
        let (bx, by) = p.back(x, y);
        assert!((bx - 123.0).abs() < 1e-6 && (by + 321.0).abs() < 1e-6);
    }

    #[test]
    fn rings_appear_after_a_click_and_fade() {
        let log = log_with_clicks(&[(1000, 1280, 720)]);
        let cams = vec![CameraRect { x: 0.0, y: 0.0, w: 2560.0, h: 1440.0 }; 60];
        let rings = click_rings(&log, &cams, 2560.0, 1440.0, (0.0, 0.0, 1280.0, 720.0), 30.0, &|t| t, 0.0, ClickEffect::Ring);
        assert!(rings[29].is_empty());
        let r = rings[31][0];
        assert!((r.x - 640.0).abs() < 1e-6 && (r.y - 360.0).abs() < 1e-6);
        assert!(rings[35][0].alpha < r.alpha && rings[35][0].r > r.r);
        assert!(rings[45].is_empty());
    }

    #[test]
    fn cursor_follows_the_log_through_the_camera() {
        let mut log = log_with_clicks(&[]);
        log.moves = vec![(0, 0, 0), (1000, 2560, 1440)];
        log.shapes = vec![(500, 1), (900, 3)];
        // Zoomed 2x on the middle of the screen, drawn into a 1280x720 view.
        let cams = vec![CameraRect { x: 640.0, y: 360.0, w: 1280.0, h: 720.0 }];
        let marks = cursor_path(&log, &cams, 40, 2560.0, 1440.0, (0.0, 0.0, 1280.0, 720.0), 30.0, &|t| t, 0.0, 1.5);
        assert_eq!(marks.len(), 40);
        // At 0.5 s the cursor is in the middle of the screen: the middle of the view, text shape.
        let m = marks[15].unwrap();
        assert!((m.x - 640.0).abs() < 1.0 && (m.y - 360.0).abs() < 1.0, "{m:?}");
        assert_eq!(m.shape, Shape::Text);
        // The view is as wide as the camera: one source pixel per output pixel.
        assert!((m.unit - 1.5).abs() < 1e-9);
        // At 0.1 s it is near the top left: outside the zoomed view.
        assert!(marks[3].is_none());
        // Hidden from 0.9 s.
        assert!(marks[28].is_none());
    }

    #[test]
    fn ripple_adds_a_later_ring_and_dot_fills() {
        let log = log_with_clicks(&[(1000, 1280, 720)]);
        let cams = vec![CameraRect { x: 0.0, y: 0.0, w: 2560.0, h: 1440.0 }; 60];
        let fg = (0.0, 0.0, 1280.0, 720.0);
        let ripple = click_rings(&log, &cams, 2560.0, 1440.0, fg, 30.0, &|t| t, 0.0, ClickEffect::Ripple);
        // 140 ms in, the second ring starts; it outlives the first.
        assert_eq!(ripple[31].len(), 1);
        assert_eq!(ripple[36].len(), 2);
        assert!(ripple[36][1].r < ripple[36][0].r);
        assert_eq!(ripple[44].len(), 1);
        let dot = click_rings(&log, &cams, 2560.0, 1440.0, fg, 30.0, &|t| t, 0.0, ClickEffect::Dot);
        assert!(dot[31][0].dot && !ripple[31][0].dot);
        assert!(dot[31][0].r < ripple[31][0].r);
    }
}

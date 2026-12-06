//! The cursor Scaler draws, for recordings made without one in the picture: the arrow,
//! the text I-beam and the pointing hand as anti-aliased sprites (white with a dark
//! outline, the I-beam the other way round) with a soft shadow, and blending them into a
//! YUV frame at sub-pixel positions.
//!
//! Shapes are in "units": about one screen pixel at 100% Windows scaling, so the arrow is
//! 12 x 19 units like the system one.

use crate::cursor::Shape;

/// One cursor to draw on an output frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CursorMark {
    /// Where the hotspot (the arrow's tip) lands, in output pixels.
    pub x: f64,
    pub y: f64,
    /// Output pixels per unit.
    pub unit: f64,
    pub shape: Shape,
}

/// A drawn cursor: per pixel, the shadow's and the cursor's coverage and the cursor's
/// brightness (0 black to 1 white).
#[derive(Debug, Clone)]
pub struct Sprite {
    pub w: usize,
    pub h: usize,
    /// The hotspot, in sprite pixels.
    pub hot: (f64, f64),
    shadow: Vec<f32>,
    alpha: Vec<f32>,
    value: Vec<f32>,
}

type Point = (f64, f64);

struct Design {
    polys: &'static [&'static [(f64, f64)]],
    /// Short lines drawn in the outline colour over the fill (the hand's fingers).
    lines: &'static [(Point, Point)],
    hot: (f64, f64),
    /// Fill brightness; the outline is the opposite.
    fill: f32,
}

const ARROW: Design = Design {
    polys: &[&[(0.0, 0.0), (0.0, 16.5), (3.9, 12.8), (6.4, 18.6), (8.9, 17.5), (6.4, 11.8), (11.6, 11.8)]],
    lines: &[],
    hot: (0.0, 0.0),
    fill: 1.0,
};

const TEXT: Design = Design {
    polys: &[
        &[(3.85, 0.6), (5.15, 0.6), (5.15, 17.4), (3.85, 17.4)],
        &[(1.2, 0.0), (7.8, 0.0), (7.8, 1.3), (1.2, 1.3)],
        &[(1.2, 16.7), (7.8, 16.7), (7.8, 18.0), (1.2, 18.0)],
    ],
    lines: &[],
    hot: (4.5, 9.0),
    fill: 0.06,
};

const HAND: Design = Design {
    polys: &[&[
        (6.0, 1.6),
        (6.4, 0.5),
        (7.5, 0.0),
        (8.6, 0.5),
        (9.0, 1.6),
        (9.0, 9.4),
        (9.4, 8.6),
        (10.5, 8.2),
        (11.6, 8.6),
        (12.0, 9.6),
        (12.0, 10.2),
        (12.4, 9.5),
        (13.5, 9.1),
        (14.6, 9.5),
        (15.0, 10.5),
        (15.0, 11.2),
        (15.4, 10.5),
        (16.5, 10.2),
        (17.6, 10.6),
        (18.0, 11.6),
        (18.0, 17.2),
        (17.2, 20.2),
        (15.8, 22.4),
        (8.6, 22.4),
        (7.2, 20.4),
        (3.0, 16.0),
        (2.2, 14.6),
        (2.4, 13.4),
        (3.4, 12.8),
        (4.6, 13.1),
        (6.0, 14.6),
    ]],
    lines: &[((9.0, 9.4), (9.0, 13.0)), ((12.0, 10.2), (12.0, 13.4)), ((15.0, 11.2), (15.0, 13.8))],
    hot: (7.5, 0.3),
    fill: 1.0,
};

/// Outline width, shadow offset and blur, in units.
const OUTLINE: f64 = 1.1;
const SHADOW_DX: f64 = 0.7;
const SHADOW_DY: f64 = 1.4;
const SHADOW_BLUR: f64 = 1.3;
const SHADOW_ALPHA: f32 = 0.38;

fn design(shape: Shape) -> Option<&'static Design> {
    match shape {
        Shape::Arrow => Some(&ARROW),
        Shape::Text => Some(&TEXT),
        Shape::Hand => Some(&HAND),
        Shape::Hidden => None,
    }
}

fn inside(poly: &[(f64, f64)], x: f64, y: f64) -> bool {
    let mut c = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + n - 1) % n]);
        if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 {
            c = !c;
        }
    }
    c
}

fn seg_dist(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l = dx * dx + dy * dy;
    let t = if l > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l).clamp(0.0, 1.0) } else { 0.0 };
    ((p.0 - a.0 - t * dx).powi(2) + (p.1 - a.1 - t * dy).powi(2)).sqrt()
}

impl Design {
    fn filled(&self, x: f64, y: f64) -> bool {
        self.polys.iter().any(|p| inside(p, x, y))
    }

    /// Within `r` of the filled shape.
    fn near(&self, x: f64, y: f64, r: f64) -> bool {
        self.filled(x, y)
            || self.polys.iter().any(|p| (0..p.len()).any(|i| seg_dist((x, y), p[i], p[(i + 1) % p.len()]) <= r))
    }

    fn on_line(&self, x: f64, y: f64, half: f64) -> bool {
        self.lines.iter().any(|&(a, b)| seg_dist((x, y), a, b) <= half)
    }

    fn bounds(&self) -> (f64, f64, f64, f64) {
        let pts = self.polys.iter().flat_map(|p| p.iter());
        pts.fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |b, &(x, y)| (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y)))
    }
}

/// The sprite for `shape` at `unit` pixels per unit; `None` for a hidden cursor.
pub fn sprite(shape: Shape, unit: f64) -> Option<Sprite> {
    let d = design(shape)?;
    let unit = unit.max(0.3);
    let (bx0, by0, bx1, by1) = d.bounds();
    // Room for the outline, and the shadow's offset and blur.
    let pad = OUTLINE + SHADOW_BLUR * 2.0 + 1.0;
    let (ox, oy) = (bx0 - pad, by0 - pad);
    let w = (((bx1 - bx0 + 2.0 * pad + SHADOW_DX) * unit).ceil() as usize).max(1);
    let h = (((by1 - by0 + 2.0 * pad + SHADOW_DY) * unit).ceil() as usize).max(1);
    const SS: usize = 4;
    let mut alpha = vec![0f32; w * h];
    let mut value = vec![0f32; w * h];
    let mut outer = vec![0f32; w * h];
    let line_half = 0.4;
    for py in 0..h {
        for px in 0..w {
            let (mut fill, mut edge, mut ink) = (0u32, 0u32, 0u32);
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = ox + (px as f64 + (sx as f64 + 0.5) / SS as f64) / unit;
                    let y = oy + (py as f64 + (sy as f64 + 0.5) / SS as f64) / unit;
                    if d.filled(x, y) {
                        fill += 1;
                        if d.on_line(x, y, line_half) {
                            ink += 1;
                        }
                    } else if d.near(x, y, OUTLINE) {
                        edge += 1;
                    }
                }
            }
            let n = (SS * SS) as f32;
            let i = py * w + px;
            let a = (fill + edge) as f32 / n;
            alpha[i] = a;
            outer[i] = a;
            if a > 0.0 {
                // Fill in the fill colour, outline and finger lines in the opposite one.
                let lit = (fill - ink) as f32 * d.fill + (edge + ink) as f32 * (1.0 - d.fill);
                value[i] = lit / (fill + edge) as f32;
            }
        }
    }
    // The shadow: the whole cursor, moved down and right, blurred.
    let (sdx, sdy) = ((SHADOW_DX * unit).round() as isize, (SHADOW_DY * unit).round() as isize);
    let mut shadow = vec![0f32; w * h];
    for y in 0..h as isize {
        for x in 0..w as isize {
            let (fx, fy) = (x - sdx, y - sdy);
            if fx >= 0 && fy >= 0 && (fx as usize) < w && (fy as usize) < h {
                shadow[y as usize * w + x as usize] = outer[fy as usize * w + fx as usize];
            }
        }
    }
    let r = ((SHADOW_BLUR * unit).round() as usize).max(1);
    for _ in 0..2 {
        box_blur(&mut shadow, w, h, r);
    }
    shadow.iter_mut().for_each(|s| *s *= SHADOW_ALPHA);
    Some(Sprite { w, h, hot: ((d.hot.0 - ox) * unit, (d.hot.1 - oy) * unit), shadow, alpha, value })
}

fn box_blur(p: &mut [f32], w: usize, h: usize, r: usize) {
    let mut tmp = vec![0f32; p.len()];
    let k = (2 * r + 1) as f32;
    for y in 0..h {
        for x in 0..w {
            let (a, b) = (x.saturating_sub(r), (x + r).min(w - 1));
            tmp[y * w + x] = p[y * w + a..=y * w + b].iter().sum::<f32>() / k;
        }
    }
    for y in 0..h {
        for x in 0..w {
            let (a, b) = (y.saturating_sub(r), (y + r).min(h - 1));
            p[y * w + x] = (a..=b).map(|yy| tmp[yy * w + x]).sum::<f32>() / k;
        }
    }
}

impl Sprite {
    /// Bilinear sample of (shadow, alpha, value) at sprite coordinates.
    fn at(&self, x: f64, y: f64) -> (f32, f32, f32) {
        if x < -1.0 || y < -1.0 || x >= self.w as f64 || y >= self.h as f64 {
            return (0.0, 0.0, 0.0);
        }
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = ((x - x0) as f32, (y - y0) as f32);
        let get = |xx: isize, yy: isize| -> (f32, f32, f32) {
            if xx < 0 || yy < 0 || xx as usize >= self.w || yy as usize >= self.h {
                return (0.0, 0.0, 0.0);
            }
            let i = yy as usize * self.w + xx as usize;
            (self.shadow[i], self.alpha[i], self.value[i] * self.alpha[i])
        };
        let (xi, yi) = (x0 as isize, y0 as isize);
        let (a, b, c, d) = (get(xi, yi), get(xi + 1, yi), get(xi, yi + 1), get(xi + 1, yi + 1));
        let mix = |p: f32, q: f32, r: f32, s: f32| (p * (1.0 - fx) + q * fx) * (1.0 - fy) + (r * (1.0 - fx) + s * fx) * fy;
        let alpha = mix(a.1, b.1, c.1, d.1);
        // Brightness was premultiplied so the edges blend right.
        let value = if alpha > 1e-4 { mix(a.2, b.2, c.2, d.2) / alpha } else { 0.0 };
        (mix(a.0, b.0, c.0, d.0), alpha, value)
    }

    /// Draws the cursor with its hotspot at (`x`, `y`) on one plane of `w` x `h`, where one
    /// plane pixel is `step` sprite pixels (2 for the half-size chroma planes), inside
    /// `clip`. `luma`: draw brightness (shadow dark, cursor black to white); otherwise the
    /// colour plane goes toward neutral where the cursor and shadow are.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, p: &mut [u8], w: usize, h: usize, x: f64, y: f64, step: f64, clip: (f64, f64, f64, f64), luma: bool) {
        // The sprite's top left, in plane pixels.
        let (left, top) = ((x - self.hot.0) / step, (y - self.hot.1) / step);
        let (sw, sh) = (self.w as f64 / step, self.h as f64 / step);
        let x0 = left.floor().max(clip.0).max(0.0) as usize;
        let y0 = top.floor().max(clip.1).max(0.0) as usize;
        let x1 = ((left + sw).ceil().min(clip.2).min(w as f64)).max(0.0) as usize;
        let y1 = ((top + sh).ceil().min(clip.3).min(h as f64)).max(0.0) as usize;
        for py in y0..y1 {
            for px in x0..x1 {
                let sx = (px as f64 + 0.5 - left) * step - 0.5;
                let sy = (py as f64 + 0.5 - top) * step - 0.5;
                let (s, a, v) = self.at(sx, sy);
                if s <= 0.0 && a <= 0.0 {
                    continue;
                }
                let o = &mut p[py * w + px];
                let mut c = *o as f32;
                if luma {
                    c += (16.0 - c) * s * (1.0 - a);
                    c += (16.0 + 219.0 * v - c) * a;
                } else {
                    c += (128.0 - c) * (a + s * 0.5 * (1.0 - a));
                }
                *o = c.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// Pixels per unit for a cursor size on a recording `src_h` pixels tall (a 1080p screen at
/// 100% scaling draws the normal arrow a little larger than Windows does, for video).
pub fn unit_for(size: crate::style::CursorSize, src_h: f64) -> Option<f64> {
    use crate::style::CursorSize;
    let base = src_h / 1080.0 * 1.15;
    match size {
        CursorSize::Off => None,
        CursorSize::Normal => Some(base),
        CursorSize::Large => Some(base * 1.5),
        CursorSize::ExtraLarge => Some(base * 2.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrow_is_white_with_a_dark_edge_and_a_shadow() {
        let s = sprite(Shape::Arrow, 2.0).unwrap();
        // Inside the arrow, a few units below and right of the tip.
        let i = |x: f64, y: f64| ((s.hot.1 + y * 2.0) as usize) * s.w + (s.hot.0 + x * 2.0) as usize;
        let mid = i(2.0, 8.0);
        assert!(s.alpha[mid] > 0.99 && s.value[mid] > 0.95);
        // Just left of the tip's edge: outline, dark.
        let edge = i(-0.6, 8.0);
        assert!(s.alpha[edge] > 0.3 && s.value[edge] < 0.2, "{} {}", s.alpha[edge], s.value[edge]);
        // Below the right corner of the tail: shadow only.
        let sh = i(8.0, 20.5);
        assert!(s.shadow[sh] > 0.02 && s.alpha[sh] < 0.05, "shadow {} alpha {}", s.shadow[sh], s.alpha[sh]);
    }

    #[test]
    fn text_cursor_is_dark_and_hidden_draws_nothing() {
        let s = sprite(Shape::Text, 2.0).unwrap();
        let stem = (s.hot.1 as usize) * s.w + s.hot.0 as usize;
        assert!(s.alpha[stem] > 0.9 && s.value[stem] < 0.2);
        assert!(sprite(Shape::Hidden, 2.0).is_none());
    }

    #[test]
    fn drawing_lands_at_the_hotspot() {
        let s = sprite(Shape::Arrow, 1.5).unwrap();
        let (w, h) = (64usize, 64usize);
        let mut y = vec![30u8; w * h];
        s.draw(&mut y, w, h, 20.0, 20.0, 1.0, (0.0, 0.0, w as f64, h as f64), true);
        // Inside the arrow just below the tip: bright; above and left of the tip: untouched.
        assert!(y[26 * w + 22] > 200, "{}", y[26 * w + 22]);
        assert_eq!(y[10 * w + 10], 30);
        // Chroma goes neutral under the cursor.
        let mut u = vec![200u8; w * h];
        s.draw(&mut u, w, h, 20.0, 20.0, 1.0, (0.0, 0.0, w as f64, h as f64), false);
        assert!(u[26 * w + 22] < 140);
    }
}

//! Frame-by-frame renderer. FFmpeg decodes raw YUV frames into Rust; Rust places the
//! moving camera region (sub-pixel accurate, so pans are smooth) over the backdrop, with
//! rounded corners, a soft shadow and click rings; a second FFmpeg encodes the result.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};

use crate::cancel;
use crate::error::{Error, Result};
use crate::ffmpeg;
pub use crate::style::Layout;
use crate::style::{self, Style, ZoomLook};
use crate::pointer::{self, CursorMark};
use crate::zoom::{self, CameraRect, Perspective, Ring, Tilt};
use rayon::prelude::*;

/// The vertical (TikTok) frame.
pub const OUT_W: u32 = 1080;
pub const OUT_H: u32 = 1920;

#[derive(Debug, Clone, Copy)]
struct Dims {
    w: usize,
    h: usize,
}

impl Dims {
    fn y_len(&self) -> usize {
        self.w * self.h
    }
    fn c_len(&self) -> usize {
        (self.w / 2) * (self.h / 2)
    }
    fn frame_len(&self) -> usize {
        self.y_len() + 2 * self.c_len()
    }
}

fn err<E: std::fmt::Display>(e: E) -> Error {
    Error::Invalid(format!("frame resize failed: {e}"))
}

type Rect4 = (f64, f64, f64, f64);

fn resize_plane(rz: &mut Resizer, src: &[u8], (sw, sh): (usize, usize), crop: Rect4, dst: &mut [u8], (dw, dh): (usize, usize), alg: ResizeAlg) -> Result<()> {
    let src = ImageRef::new(sw as u32, sh as u32, src, PixelType::U8).map_err(err)?;
    let mut dst = Image::from_slice_u8(dw as u32, dh as u32, dst, PixelType::U8).map_err(err)?;
    let opts = ResizeOptions::new().resize_alg(alg).crop(crop.0, crop.1, crop.2, crop.3);
    rz.resize(&src, &mut dst, &opts).map_err(err)
}

/// Separable box blur, edges clamped. Two passes look close to a Gaussian.
pub(crate) fn box_blur(p: &mut [u8], w: usize, h: usize, r: usize, tmp: &mut Vec<u8>) {
    tmp.resize(p.len(), 0);
    let div = (2 * r + 1) as u32;
    for _ in 0..2 {
        for y in 0..h {
            let row = &p[y * w..(y + 1) * w];
            let at = |i: isize| row[i.clamp(0, w as isize - 1) as usize] as u32;
            let mut sum: u32 = (-(r as isize)..=r as isize).map(at).sum();
            for x in 0..w {
                tmp[y * w + x] = (sum / div) as u8;
                sum += at(x as isize + r as isize + 1);
                sum -= at(x as isize - r as isize);
            }
        }
        for x in 0..w {
            let at = |i: isize| tmp[i.clamp(0, h as isize - 1) as usize * w + x] as u32;
            let mut sum: u32 = (-(r as isize)..=r as isize).map(at).sum();
            for y in 0..h {
                p[y * w + x] = (sum / div) as u8;
                sum += at(y as isize + r as isize + 1);
                sum -= at(y as isize - r as isize);
            }
        }
    }
}

const BILINEAR: ResizeAlg = ResizeAlg::Convolution(FilterType::Bilinear);
const LANCZOS: ResizeAlg = ResizeAlg::Convolution(FilterType::Lanczos3);

struct PlaneWork {
    rz: Resizer,
    small: Vec<u8>,
    tmp: Vec<u8>,
    fg: Vec<u8>,
}

impl PlaneWork {
    fn new() -> Self {
        PlaneWork { rz: Resizer::new(), small: Vec::new(), tmp: Vec::new(), fg: Vec::new() }
    }
}

/// Everything about one plane (luma, or one chroma plane at half size) that stays the same between frames.
struct PlaneSpec {
    src: (usize, usize),
    out: (usize, usize),
    /// Where the camera view goes: x, y, w, h.
    fg: (usize, usize, usize, usize),
    /// A static backdrop with the shadow already in it; `None` = blurred screen.
    backdrop: Option<Vec<u8>>,
    /// Blurred screen: the source region it comes from, its small size, blur radius.
    bg_crop: Rect4,
    bg_small: (usize, usize),
    blur_r: usize,
    chroma: bool,
    /// Rounded corners: coverage of the top-left corner, `radius`² values.
    corner: Vec<u8>,
    radius: usize,
    /// Blurred screen only: how much to darken each pixel for the shadow.
    shadow: Option<Vec<u8>>,
    /// 3D zoom: the static backdrop without the shadow, and the shadow on its own, to lean
    /// it with the recording.
    plain_backdrop: Option<Vec<u8>>,
    shadow_map: Option<Vec<u8>>,
}

fn darken(v: u8, f: u8, chroma: bool) -> u8 {
    if chroma {
        (128 + ((v as i32 - 128) * (510 - f as i32)) / 510) as u8
    } else {
        (v as i32 - ((v as i32 - 16).max(0) * f as i32) / 255) as u8
    }
}

impl PlaneSpec {
    fn tone(&self, v: u8) -> u8 {
        if self.chroma { (128.0 + (v as f32 - 128.0) * 0.85) as u8 } else { v.saturating_sub(20).max(16) }
    }

    fn compose(&self, work: &mut PlaneWork, src: &[u8], cam: Rect4, tilt: Option<Tilt>, out: &mut [u8]) -> Result<()> {
        let (ow, oh) = self.out;
        let (fx, fy, fw, fh) = self.fg;
        if (fx, fy, fw, fh) != (0, 0, ow, oh) || tilt.is_some() {
            match &self.backdrop {
                Some(p) => out.copy_from_slice(if tilt.is_some() { self.plain_backdrop.as_ref().unwrap_or(p) } else { p }),
                None => {
                    let (bw, bh) = self.bg_small;
                    work.small.resize(bw * bh, 0);
                    resize_plane(&mut work.rz, src, self.src, self.bg_crop, &mut work.small, (bw, bh), BILINEAR)?;
                    box_blur(&mut work.small, bw, bh, self.blur_r, &mut work.tmp);
                    for i in 0..work.small.len() {
                        work.small[i] = self.tone(work.small[i]);
                    }
                    if fw == ow && self.radius == 0 && self.shadow.is_none() && tilt.is_none() {
                        // Only the bands above and below show: resize just those rows.
                        let k = bh as f64 / oh as f64;
                        let (top, rest) = out.split_at_mut(fy * ow);
                        let bottom = &mut rest[fh * ow..];
                        for (band, y0, rows) in [(top, 0, fy), (bottom, fy + fh, oh - fy - fh)] {
                            if rows > 0 {
                                let crop = (0.0, y0 as f64 * k, bw as f64, rows as f64 * k);
                                resize_plane(&mut work.rz, &work.small, (bw, bh), crop, band, (ow, rows), BILINEAR)?;
                            }
                        }
                    } else {
                        resize_plane(&mut work.rz, &work.small, (bw, bh), (0.0, 0.0, bw as f64, bh as f64), out, (ow, oh), BILINEAR)?;
                        if let Some(m) = self.shadow.as_ref().filter(|_| tilt.is_none()) {
                            for (v, &f) in out.iter_mut().zip(m) {
                                if f > 0 {
                                    *v = darken(*v, f, self.chroma);
                                }
                            }
                        }
                    }
                }
            }
        }

        if let Some(t) = tilt {
            work.fg.resize(fw * fh, 0);
            resize_plane(&mut work.rz, src, self.src, cam, &mut work.fg, (fw, fh), LANCZOS)?;
            self.lean(&work.fg, t, out);
            return Ok(());
        }

        let (sw, sh) = self.src;
        let identity = (fw, fh) == (sw, sh) && cam.0.abs() < 1e-9 && cam.1.abs() < 1e-9 && (cam.2 - sw as f64).abs() < 1e-9 && (cam.3 - sh as f64).abs() < 1e-9;
        if fw == ow && self.radius == 0 {
            // The view spans the full width: write straight into the output rows.
            let rows = &mut out[fy * ow..(fy + fh) * ow];
            if identity {
                rows.copy_from_slice(&src[..fw * fh]);
                return Ok(());
            }
            return resize_plane(&mut work.rz, src, self.src, cam, rows, (fw, fh), LANCZOS);
        }
        work.fg.resize(fw * fh, 0);
        if identity {
            work.fg.copy_from_slice(&src[..fw * fh]);
        } else {
            resize_plane(&mut work.rz, src, self.src, cam, &mut work.fg, (fw, fh), LANCZOS)?;
        }
        let r = self.radius.min(fw / 2).min(fh / 2);
        for y in 0..fh {
            let dst = &mut out[(fy + y) * ow + fx..(fy + y) * ow + fx + fw];
            let row = &work.fg[y * fw..(y + 1) * fw];
            let cy = if y < r { Some(y) } else if y >= fh - r { Some(fh - 1 - y) } else { None };
            match cy {
                None => dst.copy_from_slice(row),
                Some(cy) => {
                    dst[r..fw - r].copy_from_slice(&row[r..fw - r]);
                    let blend = |b: u8, f: u8, m: u8| ((b as u32 * (255 - m as u32) + f as u32 * m as u32 + 127) / 255) as u8;
                    for x in 0..r {
                        let m = self.corner[cy * self.radius + x];
                        dst[x] = blend(dst[x], row[x], m);
                        let xr = fw - 1 - x;
                        dst[xr] = blend(dst[xr], row[xr], m);
                    }
                }
            }
        }
        Ok(())
    }
}

impl PlaneSpec {
    /// The perspective for this plane, and the recording's centre in it.
    fn perspective(&self, t: Tilt) -> (Perspective, f64, f64) {
        let (fx, fy, fw, fh) = self.fg;
        (Perspective::new(t, fw.max(fh) as f64), fx as f64 + fw as f64 / 2.0, fy as f64 + fh as f64 / 2.0)
    }

    /// Draws the recording `fg` (already scaled to the flat view's size) leaning by `t`,
    /// with its shadow, round corners and smooth edges.
    fn lean(&self, fg: &[u8], t: Tilt, out: &mut [u8]) {
        let (ow, oh) = self.out;
        let (_, _, fw, fh) = self.fg;
        let (p, ccx, ccy) = self.perspective(t);
        let (hw, hh) = (fw as f64 / 2.0, fh as f64 / 2.0);
        // Where the leaning recording lands, plus room for the shadow.
        let corners = [(-hw, -hh), (hw, -hh), (-hw, hh), (hw, hh)].map(|(x, y)| p.forward(x, y));
        let margin = if self.shadow_map.is_some() { 0.06 * ow.min(oh) as f64 } else { 1.0 };
        let x0 = (corners.iter().map(|c| c.0).fold(f64::MAX, f64::min) + ccx - margin).floor().max(0.0) as usize;
        let x1 = ((corners.iter().map(|c| c.0).fold(f64::MIN, f64::max) + ccx + margin).ceil() as usize).min(ow);
        let y0 = (corners.iter().map(|c| c.1).fold(f64::MAX, f64::min) + ccy - margin).floor().max(0.0) as usize;
        let y1 = ((corners.iter().map(|c| c.1).fold(f64::MIN, f64::max) + ccy + 1.5 * margin).ceil() as usize).min(oh);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let r = (self.radius as f64).min(hw).min(hh);
        let (fwf, fhf) = (fw as f64, fh as f64);
        let chroma = self.chroma;
        let m = p.inv;
        let shadow = self.shadow_map.as_deref();
        out[y0 * ow..y1 * ow].par_chunks_mut(ow).enumerate().for_each(|(k, row)| {
            let y = (y0 + k) as f64 + 0.5 - ccy;
            // back() is linear in x before the divide: step it along the row.
            let x = x0 as f64 + 0.5 - ccx;
            let (nu, nv, nw) = (m[0] * x + m[1] * y + m[2], m[3] * x + m[4] * y + m[5], m[6] * x + m[7] * y + m[8]);
            let at = |i: usize| {
                let (i, w) = (i as f64, nw + m[6] * i as f64);
                ((nu + m[0] * i) / w, (nv + m[3] * i) / w)
            };
            // Exact every SPAN pixels, straight lines in between: the lean is slight, so the
            // error stays far below a pixel and most divides go.
            const SPAN: usize = 16;
            let (mut u, mut v) = at(0);
            let (mut du, mut dv) = (0.0, 0.0);
            for (i, px) in row[x0..x1].iter_mut().enumerate() {
                if i % SPAN == 0 {
                    let (eu, ev) = at(i + SPAN);
                    let (su, sv) = if i == 0 { (u, v) } else { at(i) };
                    (u, v) = (su, sv);
                    (du, dv) = ((eu - su) / SPAN as f64, (ev - sv) / SPAN as f64);
                } else {
                    u += du;
                    v += dv;
                }
                let (fu, fv) = (u + hw, v + hh);
                let edge = fu.min(fwf - fu).min(fv).min(fhf - fv) + 0.5;
                let in_corner = r > 0.0 && (fu < r || fu > fwf - r) && (fv < r || fv > fhf - r);
                if edge >= 1.0 && !in_corner {
                    // Well inside: the recording alone.
                    *px = bilinear(fg, fw, fh, fu - 0.5, fv - 0.5);
                    continue;
                }
                // Near or outside the edge: the shadow under it first.
                if let Some(sm) = shadow {
                    let (sx, sy) = (u + ccx, v + ccy);
                    if sx >= 0.0 && sy >= 0.0 && (sx as usize) < ow && (sy as usize) < oh {
                        let f = sm[sy as usize * ow + sx as usize];
                        if f > 0 {
                            *px = darken(*px, f, chroma);
                        }
                    }
                }
                let mut a = edge.clamp(0.0, 1.0);
                if a > 0.0 && in_corner {
                    let dx = if fu < r { r - fu } else { fu - (fwf - r) };
                    let dy = if fv < r { r - fv } else { fv - (fhf - r) };
                    a *= (r - dx.hypot(dy) + 0.5).clamp(0.0, 1.0);
                }
                if a > 0.0 {
                    let c = bilinear(fg, fw, fh, fu - 0.5, fv - 0.5) as f64;
                    *px = (*px as f64 * (1.0 - a) + c * a + 0.5) as u8;
                }
            }
        });
    }
}

/// Bilinear sample, fixed point.
#[inline]
fn bilinear(p: &[u8], w: usize, h: usize, x: f64, y: f64) -> u8 {
    let x = x.clamp(0.0, (w - 1) as f64);
    let y = y.clamp(0.0, (h - 1) as f64);
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (ax, ay) = (((x - x0 as f64) * 256.0) as u32, ((y - y0 as f64) * 256.0) as u32);
    let (r0, r1) = (y0 * w, y1 * w);
    let top = p[r0 + x0] as u32 * (256 - ax) + p[r0 + x1] as u32 * ax;
    let bottom = p[r1 + x0] as u32 * (256 - ax) + p[r1 + x1] as u32 * ax;
    ((top * (256 - ay) + bottom * ay + (1 << 15)) >> 16) as u8
}

/// Builds one output frame from one source frame. Keeps its scratch buffers between frames.
pub struct Compositor {
    src: Dims,
    out: Dims,
    layout: Layout,
    luma: (PlaneSpec, PlaneWork),
    u: (PlaneSpec, PlaneWork),
    v: (PlaneSpec, PlaneWork),
    /// 3D zoom: lean the recording; the widest view's width, in source pixels.
    tilt_full_w: Option<f64>,
    /// The click effect's colour as Y, U, V.
    click_yuv: (f64, f64, f64),
    /// Drawn cursors by shape and size (sizes change smoothly while zooming).
    sprites: std::collections::HashMap<(u8, u32), crate::pointer::Sprite>,
    /// A small private pool: using every core starves the ffmpeg decoder running
    /// alongside, and one preempted chunk stalls the whole frame (measured: 39 fps
    /// with 16 threads, 120+ fps with 4).
    pool: rayon::ThreadPool,
}

impl Compositor {
    pub fn new(src_w: u32, src_h: u32, layout: Layout, look: &Style) -> Result<Self> {
        let (sw, sh) = (src_w as f64, src_h as f64);
        let (ow, oh) = (layout.out_w as usize, layout.out_h as usize);
        // Blurred screen: the output-shaped slice from the middle of the screen.
        let target = ow as f64 / oh as f64;
        let bg_crop = if sw / sh > target {
            let w = sh * target;
            ((sw - w) / 2.0, 0.0, w, sh)
        } else {
            let h = sw / target;
            (0.0, (sh - h) / 2.0, sw, h)
        };
        let bg_small = ((ow / 4) & !1, (oh / 4) & !1);
        let blur_r = ((bg_small.0.min(bg_small.1) as f64 * 10.0 / 270.0).round() as usize).max(2);

        let radius = layout.corner_radius(look) as usize;
        let fills = layout.fills();
        let shadow = (!fills && look.shadow > 0.0).then(|| style::shadow_map(&layout, radius as u32, look.shadow));
        let shadow_c = shadow.as_ref().map(|m| style::half(m, ow, oh));
        let leans = look.zoom == ZoomLook::Tilt;
        let mut statics = if fills && !leans { None } else { style::backdrop_planes(look.parsed_backdrop()?, ow, oh) };
        let plain = if leans { statics.clone() } else { None };
        // A static backdrop: put the shadow in once.
        if let (Some(planes), Some(m), Some(mc)) = (statics.as_mut(), &shadow, &shadow_c) {
            planes[0].iter_mut().zip(m).for_each(|(v, &f)| *v = darken(*v, f, false));
            for p in &mut planes[1..] {
                p.iter_mut().zip(mc).for_each(|(v, &f)| *v = darken(*v, f, true));
            }
        }
        let blurred = statics.is_none();
        let [by, bu, bv] = match statics {
            Some([a, b, c]) => [Some(a), Some(b), Some(c)],
            None => [None, None, None],
        };
        let [py, pu, pv] = match plain {
            Some([a, b, c]) => [Some(a), Some(b), Some(c)],
            None => [None, None, None],
        };
        let fg = (layout.fg_x as usize, layout.fg_y as usize, layout.fg_w as usize, layout.fg_h as usize);
        let half4 = |r: Rect4| (r.0 / 2.0, r.1 / 2.0, r.2 / 2.0, r.3 / 2.0);
        let chroma_spec = |backdrop: Option<Vec<u8>>, plain_backdrop: Option<Vec<u8>>| PlaneSpec {
            src: (src_w as usize / 2, src_h as usize / 2),
            out: (ow / 2, oh / 2),
            fg: (fg.0 / 2, fg.1 / 2, fg.2 / 2, fg.3 / 2),
            backdrop,
            bg_crop: half4(bg_crop),
            bg_small: (bg_small.0 / 2, bg_small.1 / 2),
            blur_r: (blur_r / 2).max(1),
            chroma: true,
            corner: style::corner_mask(radius / 2),
            radius: radius / 2,
            shadow: if blurred { shadow_c.clone() } else { None },
            plain_backdrop,
            shadow_map: if leans { shadow_c.clone() } else { None },
        };
        let luma = PlaneSpec {
            src: (src_w as usize, src_h as usize),
            out: (ow, oh),
            fg,
            backdrop: by,
            bg_crop,
            bg_small,
            blur_r,
            chroma: false,
            corner: style::corner_mask(radius),
            radius,
            shadow_map: if leans { shadow.clone() } else { None },
            shadow: if blurred { shadow } else { None },
            plain_backdrop: py,
        };
        Ok(Compositor {
            click_yuv: look.click_color.yuv(),
            sprites: std::collections::HashMap::new(),
            src: Dims { w: src_w as usize, h: src_h as usize },
            out: Dims { w: ow, h: oh },
            layout,
            luma: (luma, PlaneWork::new()),
            u: (chroma_spec(bu, pu), PlaneWork::new()),
            v: (chroma_spec(bv, pv), PlaneWork::new()),
            tilt_full_w: leans.then(|| {
                let a = layout.aspect();
                if a < sw / sh { sh * a } else { sw }
            }),
            pool: {
                let n = std::thread::available_parallelism().map_or(4, |n| n.get());
                rayon::ThreadPoolBuilder::new()
                    .num_threads((n / 4).clamp(2, 8))
                    .thread_name(|i| format!("scaler-compose-{i}"))
                    .build()
                    .expect("thread pool")
            },
        })
    }

    pub fn src_frame_len(&self) -> usize {
        self.src.frame_len()
    }

    pub fn out_frame_len(&self) -> usize {
        self.out.frame_len()
    }

    pub fn compose(&mut self, src: &[u8], cam: CameraRect, rings: &[Ring], cursor: Option<&CursorMark>, out: &mut [u8]) -> Result<()> {
        let (s, o) = (self.src, self.out);
        let (sy, sc) = src.split_at(s.y_len());
        let (su, sv) = sc.split_at(s.c_len());
        let (oy, oc) = out.split_at_mut(o.y_len());
        let (ou, ov) = oc.split_at_mut(o.c_len());
        let full = (cam.x, cam.y, cam.w, cam.h);
        let half = (cam.x / 2.0, cam.y / 2.0, cam.w / 2.0, cam.h / 2.0);
        let tilt = self
            .tilt_full_w
            .map(|fw| zoom::tilt(&cam, s.w as f64, s.h as f64, fw))
            .filter(|t| t.amount > 1e-3);
        let (luma, u, v) = (&mut self.luma, &mut self.u, &mut self.v);

        // Luma and chroma are independent; the resizer also splits each plane across the pool.
        let (ry, ruv) = self.pool.install(|| {
            rayon::join(
                || luma.0.compose(&mut luma.1, sy, full, tilt, oy),
                || -> Result<()> {
                    u.0.compose(&mut u.1, su, half, tilt, ou)?;
                    v.0.compose(&mut v.1, sv, half, tilt, ov)
                },
            )
        });
        ry.and(ruv)?;
        // Rings follow the lean: their centres move with the recording, their size with its depth there.
        let lean = tilt.map(|t| self.luma.0.perspective(t));
        let leaned: Vec<Ring>;
        let rings = match lean {
            Some((p, cx, cy)) => {
                leaned = rings
                    .iter()
                    .map(|r| {
                        let (x, y, k) = p.forward(r.x - cx, r.y - cy);
                        Ring { x: x + cx, y: y + cy, r: r.r * k, ..*r }
                    })
                    .collect();
                &leaned[..]
            }
            None => rings,
        };

        let l = self.layout;
        let clip = if lean.is_some() {
            (0.0, 0.0, o.w as f64, o.h as f64)
        } else {
            (l.fg_x as f64, l.fg_y as f64, (l.fg_x + l.fg_w) as f64, (l.fg_y + l.fg_h) as f64)
        };
        let (cy, cu, cv) = self.click_yuv;
        for r in rings {
            draw_ring(oy, o.w, o.h, *r, 1.0, clip, cy, true);
            let rc = Ring { x: r.x / 2.0, y: r.y / 2.0, r: r.r / 2.0, ..*r };
            let cc = (clip.0 / 2.0, clip.1 / 2.0, clip.2 / 2.0, clip.3 / 2.0);
            draw_ring(ou, o.w / 2, o.h / 2, rc, 0.5, cc, cu, false);
            draw_ring(ov, o.w / 2, o.h / 2, rc, 0.5, cc, cv, false);
        }

        // The cursor goes on top, moved and sized with the lean like the rings.
        if let Some(m) = cursor {
            let (x, y, unit) = match lean {
                Some((p, cx, cy)) => {
                    let (x, y, k) = p.forward(m.x - cx, m.y - cy);
                    (x + cx, y + cy, m.unit * k)
                }
                None => (m.x, m.y, m.unit),
            };
            // Sizes in steps of 2%: zooming reuses sprites instead of drawing new ones every frame.
            let q = ((unit.max(0.3).ln() / 0.02).round() as i32 + 10_000) as u32;
            if self.sprites.len() > 96 {
                self.sprites.clear();
            }
            let sprite = match self.sprites.entry((m.shape.code(), q)) {
                std::collections::hash_map::Entry::Occupied(e) => Some(e.into_mut()),
                std::collections::hash_map::Entry::Vacant(e) => {
                    pointer::sprite(m.shape, ((q as f64 - 10_000.0) * 0.02).exp()).map(|s| e.insert(s))
                }
            };
            if let Some(s) = sprite {
                let cc = (clip.0 / 2.0, clip.1 / 2.0, clip.2 / 2.0, clip.3 / 2.0);
                s.draw(oy, o.w, o.h, x, y, 1.0, clip, true);
                s.draw(ou, o.w / 2, o.h / 2, x, y, 2.0, cc, false);
                s.draw(ov, o.w / 2, o.h / 2, x, y, 2.0, cc, false);
            }
        }
        Ok(())
    }
}

/// A ring (with a faint dark edge on luma and a light fill) or a soft filled dot,
/// anti-aliased, clipped to `clip`, drawn toward `target` (this plane's value of the colour).
#[allow(clippy::too_many_arguments)]
fn draw_ring(p: &mut [u8], w: usize, h: usize, ring: Ring, scale: f64, clip: Rect4, target: f64, luma: bool) {
    let thick = (ring.r * 0.14).max(2.0 * scale);
    let reach = ring.r + thick * 2.0 + 1.0;
    let x0 = (ring.x - reach).max(clip.0).max(0.0) as usize;
    let y0 = (ring.y - reach).max(clip.1).max(0.0) as usize;
    let x1 = ((ring.x + reach).min(clip.2).min(w as f64)) as usize;
    let y1 = ((ring.y + reach).min(clip.3).min(h as f64)) as usize;
    for y in y0..y1 {
        for x in x0..x1 {
            let d = ((x as f64 + 0.5 - ring.x).powi(2) + (y as f64 + 0.5 - ring.y).powi(2)).sqrt();
            let v = &mut p[y * w + x];
            let toward = |v: u8, t: f64, a: f64| (v as f64 + (t - v as f64) * a).round().clamp(0.0, 255.0) as u8;
            if ring.dot {
                // Solid in the middle, a soft rim, a faint dark halo on luma so it shows on white.
                let cover = ((ring.r - d) / (ring.r * 0.25).max(1.0) + 0.5).clamp(0.0, 1.0);
                if luma {
                    let halo = (1.0 - ((d - ring.r).abs() / (thick * 1.5).max(1.0))).clamp(0.0, 1.0) * 0.25;
                    *v = toward(*v, 16.0, halo * ring.alpha);
                }
                *v = toward(*v, target, cover * 0.7 * ring.alpha);
                continue;
            }
            let line = (thick / 2.0 + 0.5 - (d - ring.r).abs()).clamp(0.0, 1.0);
            let edge = (thick / 2.0 + 0.5 - (d - ring.r - thick).abs()).clamp(0.0, 1.0) * 0.35;
            let fill = if d < ring.r { 0.16 } else { 0.0 };
            if luma {
                *v = toward(*v, 16.0, edge * ring.alpha);
            }
            *v = toward(*v, target, (line + fill).min(1.0) * ring.alpha);
        }
    }
}

/// Everything needed to run the decode -> composite -> encode pipeline.
pub struct RenderJob<'a> {
    pub input: &'a Path,
    pub workdir: &'a Path,
    pub src_w: u32,
    pub src_h: u32,
    pub fps: f64,
    /// `[0:v]` -> `[v]`: cuts, constant frame rate, BT.709 limited range, yuv420p.
    pub decode_graph: String,
    /// `[0:v]` (composited frames) -> `[v]`.
    pub encode_graph: String,
    /// `[1:a:N]` -> `[a]`, in a separate graph so it runs on its own thread.
    pub encode_audio_graph: Option<String>,
    /// Codec args through to the output path.
    pub encode_tail: Vec<String>,
    pub layout: Layout,
    pub style: &'a Style,
    pub cams: &'a [CameraRect],
    /// Click rings per output frame (may be shorter than `cams`, or empty).
    pub rings: &'a [Vec<Ring>],
    /// The drawn cursor per output frame (empty when the recording has its own).
    pub cursors: &'a [Option<CursorMark>],
    /// YouTube chapters (ffmetadata), added as input 2.
    pub chapters: Option<PathBuf>,
}

// Frames travel over loopback TCP, not stdio pipes: Windows anonymous pipes move
// 4 KB at a time, which capped the whole render at ~30 fps.

pub fn decode_args(job: &RenderJob, script: &Path, to: &str) -> Result<Vec<String>> {
    Ok(vec![
        "-hide_banner".into(), "-loglevel".into(), "error".into(), "-nostats".into(),
        "-i".into(), ffmpeg::path_arg(job.input)?,
        "-/filter_complex".into(), ffmpeg::path_arg(script)?,
        "-map".into(), "[v]".into(), "-f".into(), "rawvideo".into(), "-pix_fmt".into(), "yuv420p".into(), to.into(),
    ])
}

pub fn encode_args(job: &RenderJob, script: &Path, from: &str) -> Result<Vec<String>> {
    let mut a: Vec<String> = vec![
        "-hide_banner".into(), "-loglevel".into(), "error".into(), "-nostats".into(), "-y".into(),
        "-f".into(), "rawvideo".into(), "-pix_fmt".into(), "yuv420p".into(),
        "-video_size".into(), format!("{}x{}", job.layout.out_w, job.layout.out_h), "-framerate".into(), format!("{:.6}", job.fps),
        "-i".into(), from.into(),
        "-i".into(), ffmpeg::path_arg(job.input)?,
    ];
    if let Some(c) = &job.chapters {
        a.extend(["-f".into(), "ffmetadata".into(), "-i".into(), ffmpeg::path_arg(c)?]);
    }
    a.extend([
        "-/filter_complex".into(), ffmpeg::path_arg(script)?,
    ]);
    if job.encode_audio_graph.is_some() {
        a.extend(["-/filter_complex".into(), ffmpeg::path_arg(&script.with_extension("audio.txt"))?]);
    }
    a.extend(job.encode_tail.iter().cloned());
    Ok(a)
}

pub fn render(job: &RenderJob, on_progress: &mut dyn FnMut(f64)) -> Result<()> {
    let dec_script = job.workdir.join("decode.txt");
    let enc_script = job.workdir.join("encode.txt");
    std::fs::write(&dec_script, &job.decode_graph)?;
    std::fs::write(&enc_script, &job.encode_graph)?;
    if let Some(ag) = &job.encode_audio_graph {
        std::fs::write(enc_script.with_extension("audio.txt"), ag)?;
    }

    let dec_listen = TcpListener::bind("127.0.0.1:0")?;
    let enc_listen = TcpListener::bind("127.0.0.1:0")?;
    let url = |l: &TcpListener| -> Result<String> { Ok(format!("tcp://127.0.0.1:{}", l.local_addr()?.port())) };

    let spawn_err = |source| Error::Spawn { tool: "ffmpeg", source };
    let mut dec = ffmpeg::command("ffmpeg", &decode_args(job, &dec_script, &url(&dec_listen)?)?, Some(job.workdir))
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(spawn_err)?;
    let mut enc = match ffmpeg::command("ffmpeg", &encode_args(job, &enc_script, &url(&enc_listen)?)?, Some(job.workdir))
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            let _ = dec.kill();
            return Err(spawn_err(e));
        }
    };
    let dec_err = ffmpeg::drain(dec.stderr.take().expect("piped"));
    let enc_err = ffmpeg::drain(enc.stderr.take().expect("piped"));

    let connected = accept_from(&dec_listen, &mut dec).and_then(|d| Ok((d, accept_from(&enc_listen, &mut enc)?)));
    let (mut dec_out, mut enc_in) = match connected {
        Ok(pair) => pair,
        Err(e) => {
            let _ = (dec.kill(), enc.kill());
            let logs = format!("{}\n{}", dec_err.join().unwrap_or_default(), enc_err.join().unwrap_or_default());
            return Err(Error::Invalid(format!("{e}\n{}", ffmpeg::tail(logs.trim(), 20))));
        }
    };

    let mut comp = Compositor::new(job.src_w, job.src_h, job.layout, job.style)?;
    let (in_len, out_len) = (comp.src_frame_len(), comp.out_frame_len());

    // Reader -> main (composite) -> writer, with recycled buffers.
    let (in_tx, in_rx) = mpsc::sync_channel::<Vec<u8>>(3);
    let (in_free_tx, in_free_rx) = mpsc::channel::<Vec<u8>>();
    let (out_tx, out_rx) = mpsc::sync_channel::<Vec<u8>>(3);
    let (out_free_tx, out_free_rx) = mpsc::channel::<Vec<u8>>();
    for _ in 0..4 {
        in_free_tx.send(vec![0; in_len]).ok();
        out_free_tx.send(vec![0; out_len]).ok();
    }

    let reader = std::thread::spawn(move || -> std::io::Result<()> {
        while let Ok(mut buf) = in_free_rx.recv() {
            match dec_out.read_exact(&mut buf) {
                Ok(()) => {
                    if in_tx.send(buf).is_err() {
                        break;
                    }
                }
                Err(e) if e.kind() == ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    });

    let writer = std::thread::spawn(move || -> std::io::Result<()> {
        for buf in out_rx {
            enc_in.write_all(&buf)?;
            let _ = out_free_tx.send(buf);
        }
        enc_in.shutdown(std::net::Shutdown::Write)?; // end of stream for the encoder
        Ok(())
    });

    let total = job.cams.len().max(1);
    let mut result: Result<()> = Ok(());
    // SCALER_PROFILE=1 prints where the time goes: waiting on the decoder, compositing, or waiting on the encoder.
    let profile = std::env::var_os("SCALER_PROFILE").is_some();
    let (mut t_in, mut t_comp, mut t_out, mut frames) = (Duration::ZERO, Duration::ZERO, Duration::ZERO, 0usize);
    let started = Instant::now();
    loop {
        if cancel::requested() {
            result = Err(Error::Cancelled);
            break;
        }
        let t0 = Instant::now();
        let Ok(frame) = in_rx.recv() else { break };
        let t1 = Instant::now();
        let i = frames;
        let cam = job.cams[i.min(job.cams.len() - 1)];
        let Ok(mut out) = out_free_rx.recv() else { break };
        let t2 = Instant::now();
        let rings = job.rings.get(i).map(Vec::as_slice).unwrap_or(&[]);
        let cursor = job.cursors.get(i).and_then(Option::as_ref);
        if let Err(e) = comp.compose(&frame, cam, rings, cursor, &mut out) {
            result = Err(e);
            break;
        }
        let t3 = Instant::now();
        let _ = in_free_tx.send(frame);
        if out_tx.send(out).is_err() {
            break; // writer stopped: the encoder failed, reported below
        }
        t_in += t1 - t0;
        t_out += (t2 - t1) + t3.elapsed();
        t_comp += t3 - t2;
        frames += 1;
        if i % 15 == 0 {
            on_progress((i as f64 / total as f64).min(1.0));
        }
    }
    if profile && frames > 0 {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0 / frames as f64;
        eprintln!(
            "render: {frames} frames, {:.0} fps | per frame: waiting for decoder {:.1} ms, compositing {:.1} ms, waiting for encoder {:.1} ms",
            frames as f64 / started.elapsed().as_secs_f64(), ms(t_in), ms(t_comp), ms(t_out)
        );
    }
    drop(out_tx);
    drop(in_free_tx);
    drop(in_rx); // a reader blocked on a full channel must not hang the join below
    if matches!(result, Err(Error::Cancelled)) {
        // Do not let the encoder finish a partial file; unblock the writer thread.
        let _ = (enc.kill(), dec.kill());
    }

    let write_res = writer.join().unwrap_or(Ok(()));
    let enc_status = enc.wait()?;
    let _ = dec.kill(); // only matters if we stopped early
    let read_res = reader.join().unwrap_or(Ok(()));
    let dec_status = dec.wait()?;
    let (dec_log, enc_log) = (dec_err.join().unwrap_or_default(), enc_err.join().unwrap_or_default());

    result?;
    if !enc_status.success() || write_res.is_err() {
        return Err(Error::ToolFailed { tool: "ffmpeg", status: enc_status, stderr: format!("encoder: {}", ffmpeg::tail(&enc_log, 30)) });
    }
    if !dec_status.success() {
        return Err(Error::ToolFailed { tool: "ffmpeg", status: dec_status, stderr: format!("decoder: {}", ffmpeg::tail(&dec_log, 30)) });
    }
    read_res?;
    on_progress(1.0);
    Ok(())
}

/// Wait for `child` to connect, failing fast if it exits first.
fn accept_from(l: &TcpListener, child: &mut Child) -> Result<TcpStream> {
    l.set_nonblocking(true)?;
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        match l.accept() {
            Ok((s, _)) => {
                s.set_nonblocking(false)?;
                s.set_nodelay(true)?;
                return Ok(s);
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                if let Some(status) = child.try_wait()? {
                    return Err(Error::Invalid(format!("ffmpeg exited ({status}) before connecting")));
                }
                if Instant::now() > deadline {
                    return Err(Error::Invalid("ffmpeg did not connect within 60 s".into()));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(e.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vertical(aspect: f64) -> Layout {
        Layout::new(OUT_W, OUT_H, aspect, 0.0)
    }

    #[test]
    fn blur_keeps_flat_planes_flat_and_softens_edges() {
        let (w, h) = (20, 10);
        let mut p = vec![100u8; w * h];
        let mut tmp = Vec::new();
        box_blur(&mut p, w, h, 3, &mut tmp);
        assert!(p.iter().all(|&v| v == 100));

        let mut p: Vec<u8> = (0..w * h).map(|i| if i % w < w / 2 { 0 } else { 200 }).collect();
        box_blur(&mut p, w, h, 3, &mut tmp);
        let mid = p[5 * w + w / 2];
        assert!(mid > 20 && mid < 180, "{mid}");
    }

    /// `cargo test --release -p scaler-core bench_compose -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench_compose() {
        let (sw, sh) = (2560usize, 1440usize);
        let src: Vec<u8> = (0..sw * sh * 3 / 2).map(|i| (i * 7 % 251) as u8).collect();
        let n = 120;
        let plain = Style::default();
        let look = Style { backdrop: "harbor".into(), padding: 0.05, corners: 0.02, shadow: 0.6, ..Style::default() };
        let tilted = Style { zoom: ZoomLook::Tilt, ..look.clone() };
        let cases = [
            ("vertical square, overview  ", vertical(1.0), 1440.0, &plain),
            ("vertical square, zoomed    ", vertical(1.0), 800.0, &plain),
            ("vertical, padded gradient  ", Layout::new(OUT_W, OUT_H, 1.0, 0.05), 800.0, &look),
            ("1440p, full frame (copy)   ", Layout::new(2560, 1440, 16.0 / 9.0, 0.0), 2560.0, &plain),
            ("1440p, zoomed              ", Layout::new(2560, 1440, 16.0 / 9.0, 0.0), 1400.0, &plain),
            ("1440p, padded gradient     ", Layout::new(2560, 1440, 16.0 / 9.0, 0.05), 1400.0, &look),
            ("vertical, padded, 3D zoom  ", Layout::new(OUT_W, OUT_H, 1.0, 0.05), 800.0, &tilted),
            ("1440p, padded, 3D zoom     ", Layout::new(2560, 1440, 16.0 / 9.0, 0.05), 1400.0, &tilted),
        ];
        for (label, layout, w, st) in cases {
            let mut c = Compositor::new(sw as u32, sh as u32, layout, st).unwrap();
            let mut out = vec![0u8; c.out_frame_len()];
            let h = w / layout.aspect();
            let t = std::time::Instant::now();
            for i in 0..n {
                let x = if w >= sw as f64 { 0.0 } else { 100.0 + i as f64 * 1.37 };
                c.compose(&src, CameraRect { x, y: 0.0, w, h: h.min(1440.0) }, &[], None, &mut out).unwrap();
            }
            let el = t.elapsed().as_secs_f64();
            println!("compose {label}: {:.2} ms/frame, {:.0} fps", el * 1000.0 / n as f64, n as f64 / el);
        }
    }

    /// Source: left half black, right half white (luma), neutral chroma.
    fn half_and_half(sw: usize, sh: usize) -> Vec<u8> {
        let mut src = vec![128u8; sw * sh * 3 / 2];
        for y in 0..sh {
            for x in 0..sw {
                src[y * sw + x] = if x < sw / 2 { 16 } else { 235 };
            }
        }
        src
    }

    #[test]
    fn composes_a_frame() {
        let (sw, sh) = (640usize, 360usize);
        let src = half_and_half(sw, sh);
        let layout = vertical(1.0);
        let mut c = Compositor::new(sw as u32, sh as u32, layout, &Style::default()).unwrap();
        let mut out = vec![0u8; c.out_frame_len()];
        // Camera on the white right-hand side.
        c.compose(&src, CameraRect { x: 400.0, y: 60.0, w: 200.0, h: 200.0 }, &[], None, &mut out).unwrap();
        let ow = OUT_W as usize;
        let centre = out[(layout.fg_y as usize + 540) * ow + 540];
        assert!(centre > 225, "fg centre {centre}");
        // Background rows exist above the window and are darkened.
        let top = out[10 * ow + 1000];
        assert!(top < 235, "bg {top}");
    }

    #[test]
    fn padded_look_has_backdrop_round_corners_and_shadow() {
        let (sw, sh) = (640usize, 360usize);
        let src = vec![235u8; sw * sh * 3 / 2]; // white everywhere (chroma 235 too, fine for luma checks)
        let look = Style { backdrop: "#000000".into(), padding: 0.1, corners: 0.08, shadow: 1.0, ..Style::default() };
        let l = Layout::new(1280, 720, 16.0 / 9.0, 0.1);
        let mut c = Compositor::new(sw as u32, sh as u32, l, &look).unwrap();
        let mut out = vec![0u8; c.out_frame_len()];
        c.compose(&src, CameraRect { x: 0.0, y: 0.0, w: 640.0, h: 360.0 }, &[], None, &mut out).unwrap();
        let ow = 1280usize;
        let at = |x: u32, y: u32| out[y as usize * ow + x as usize];
        assert_eq!(at(5, 5), 16, "black backdrop");
        assert!(at(l.fg_x + l.fg_w / 2, l.fg_y + l.fg_h / 2) > 230, "recording in the middle");
        assert!(at(l.fg_x, l.fg_y) < 60, "rounded corner shows the backdrop");
        assert!(at(l.fg_x + 40, l.fg_y + 1) > 200, "top edge away from the corner is the recording");
    }

    #[test]
    fn blurred_backdrop_with_padding_and_rings() {
        let (sw, sh) = (640usize, 360usize);
        let src = half_and_half(sw, sh);
        let look = Style { padding: 0.08, corners: 0.03, shadow: 0.5, ..Style::default() };
        let l = Layout::new(1280, 720, 16.0 / 9.0, 0.08);
        let mut c = Compositor::new(sw as u32, sh as u32, l, &look).unwrap();
        let mut out = vec![0u8; c.out_frame_len()];
        let ring = Ring { x: (l.fg_x + l.fg_w / 4) as f64, y: (l.fg_y + l.fg_h / 2) as f64, r: 30.0, alpha: 1.0, dot: false };
        c.compose(&src, CameraRect { x: 0.0, y: 0.0, w: 640.0, h: 360.0 }, &[ring], None, &mut out).unwrap();
        let ow = 1280usize;
        // The ring brightens the black left half on its circle.
        let on_ring = out[ring.y as usize * ow + (ring.x + 30.0) as usize];
        assert!(on_ring > 150, "ring {on_ring}");
        // Blurred backdrop at the far left edge is dark-ish but not pure black-level everywhere.
        assert!(out[360 * ow + 2] < 120);
    }

    /// A test pattern: a grid with a bright box in the top-right corner.
    fn grid(sw: usize, sh: usize) -> Vec<u8> {
        let mut src = vec![128u8; sw * sh * 3 / 2];
        for y in 0..sh {
            for x in 0..sw {
                let line = x % 80 < 3 || y % 80 < 3;
                let corner = x > sw * 3 / 4 && y < sh / 4;
                src[y * sw + x] = if corner { 235 } else if line { 180 } else { 60 };
            }
        }
        src
    }

    #[test]
    fn tilted_zoom_leans_and_flattens_when_out() {
        let (sw, sh) = (1280usize, 720usize);
        let src = grid(sw, sh);
        let look = Style { backdrop: "#000000".into(), padding: 0.06, corners: 0.03, shadow: 0.6, zoom: ZoomLook::Tilt, ..Style::default() };
        let l = Layout::new(1280, 720, 16.0 / 9.0, 0.06);
        let mut c = Compositor::new(sw as u32, sh as u32, l, &look).unwrap();
        let mut flat = vec![0u8; c.out_frame_len()];
        c.compose(&src, CameraRect { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, &[], None, &mut flat).unwrap();
        // Zoomed out: same as the flat look.
        let mut plain = Compositor::new(sw as u32, sh as u32, l, &Style { zoom: ZoomLook::Flat, ..look.clone() }).unwrap();
        let mut reference = vec![0u8; c.out_frame_len()];
        plain.compose(&src, CameraRect { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, &[], None, &mut reference).unwrap();
        assert_eq!(flat, reference);

        // Zoomed in on the top right: the left edge moves in (farther away), so the
        // backdrop shows where the flat recording's left edge was.
        let mut out = vec![0u8; c.out_frame_len()];
        c.compose(&src, CameraRect { x: 640.0, y: 0.0, w: 640.0, h: 360.0 }, &[], None, &mut out).unwrap();
        let ow = 1280usize;
        let at = |p: &[u8], x: u32, y: u32| p[y as usize * ow + x as usize];
        let (lx, my) = (l.fg_x + 4, l.fg_y + l.fg_h / 2);
        assert!(at(&reference, lx, my) > 50, "flat: recording at the left edge");
        assert!(at(&out, lx, my) < 30, "leaning: backdrop at the left edge, got {}", at(&out, lx, my));
        assert!(out.iter().all(|&v| v >= 16 || v == 0));
        if let Ok(path) = std::env::var("SCALER_TILT_OUT") {
            std::fs::write(path, &out).unwrap();
        }
    }
}

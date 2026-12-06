//! The look of rendered exports: what is behind the recording (a blurred copy of the
//! screen, a gradient or a flat colour), the space around it, rounded corners and a soft
//! shadow. Also where the recording sits in the output frame (`Layout`).
//!
//! The gradients and flat colours come from Iitz (f:/Project/App/dolly, MIT, same author):
//! a linear gradient plus one soft elliptical light.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    /// `blur` (a blurred copy of the screen), a gradient name (`harbor`, `ember`, `slate`,
    /// `moss`, `rose`, `sand`) or a colour `#RRGGBB`.
    pub backdrop: String,
    /// Space around the recording, as a fraction of the output's short side (0 to 0.15).
    pub padding: f64,
    /// Corner radius, as a fraction of the recording's short side on screen (0 to 0.1).
    pub corners: f64,
    /// Drop shadow strength (0 to 1). Only visible with padding.
    pub shadow: f64,
    /// Show each click (the name is from when the only effect was a ring).
    pub click_rings: bool,
    /// How a click is shown, when `click_rings` is on.
    pub click_effect: ClickEffect,
    /// The click effect's colour.
    pub click_color: ClickColor,
    /// The cursor Scaler draws, for recordings made without one in the picture.
    pub cursor: CursorSize,
    /// Also render YouTube and Discord exports this way (with auto-zoom when it is on).
    /// Off: they are the plain recording, scaled.
    pub landscape: bool,
    /// Zoom in on clicks (flat or tilted in 3D) or never.
    pub zoom: ZoomLook,
}

/// How the auto-zoom looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ZoomLook {
    /// No zooming: the whole recording all the time.
    #[serde(rename = "off")]
    Off,
    /// Zoom straight in.
    #[default]
    #[serde(rename = "2d")]
    Flat,
    /// Zoom in and lean the recording a little toward where the action is, in perspective.
    #[serde(rename = "3d")]
    Tilt,
}

/// How a click is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClickEffect {
    /// One ring that grows and fades.
    #[default]
    Ring,
    /// Two rings, one after the other, like a ripple.
    Ripple,
    /// A soft filled dot that fades, like a fingertip.
    Dot,
}

/// The cursor Scaler draws (only for recordings whose cursor log says `drawn`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CursorSize {
    /// No cursor.
    #[serde(rename = "off")]
    Off,
    #[default]
    #[serde(rename = "normal")]
    Normal,
    #[serde(rename = "large")]
    Large,
    #[serde(rename = "xl")]
    ExtraLarge,
}

/// The click effect's colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClickColor {
    #[default]
    White,
    Yellow,
    Teal,
    Pink,
}

impl ClickColor {
    pub fn rgb(self) -> (u8, u8, u8) {
        match self {
            ClickColor::White => (255, 255, 255),
            ClickColor::Yellow => (255, 214, 10),
            ClickColor::Teal => (45, 212, 191),
            ClickColor::Pink => (255, 64, 160),
        }
    }

    /// Limited-range BT.709 Y, U, V (what the compositor's frames use).
    pub fn yuv(self) -> (f64, f64, f64) {
        let (r, g, b) = self.rgb();
        let (r, g, b) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        (16.0 + 219.0 * y, 128.0 + 224.0 * (b - y) / 1.8556, 128.0 + 224.0 * (r - y) / 1.5748)
    }
}

impl Default for Style {
    fn default() -> Self {
        Style {
            backdrop: "blur".into(),
            padding: 0.0,
            corners: 0.0,
            shadow: 0.0,
            click_rings: false,
            click_effect: ClickEffect::Ring,
            click_color: ClickColor::White,
            cursor: CursorSize::Normal,
            landscape: false,
            zoom: ZoomLook::Flat,
        }
    }
}

pub struct Gradient {
    pub id: &'static str,
    pub top: u32,
    pub bottom: u32,
    pub light: u32,
    /// The light's centre, in unit coordinates from the top-left.
    pub light_at: (f64, f64),
    /// CSS degrees: 180 runs straight down.
    pub angle: f64,
}

pub const GRADIENTS: [Gradient; 6] = [
    Gradient { id: "harbor", top: 0x3E8C8C, bottom: 0x0F3B4A, light: 0xCFE3D6, light_at: (0.20, 0.10), angle: 160.0 },
    Gradient { id: "ember", top: 0xB4442B, bottom: 0x3A1410, light: 0xF3B562, light_at: (0.80, 0.15), angle: 200.0 },
    Gradient { id: "slate", top: 0x46566B, bottom: 0x1C2430, light: 0x9AA8B8, light_at: (0.15, 0.00), angle: 170.0 },
    Gradient { id: "moss", top: 0x556B2F, bottom: 0x1E2A1A, light: 0xC9C27A, light_at: (0.85, 0.05), angle: 190.0 },
    Gradient { id: "rose", top: 0xD2577F, bottom: 0x4A1630, light: 0xF6C3B5, light_at: (0.25, 0.00), angle: 165.0 },
    Gradient { id: "sand", top: 0xD9C3A0, bottom: 0x8C6B4A, light: 0xF4EBDD, light_at: (0.70, 0.00), angle: 180.0 },
];

/// What fills the frame around the recording.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Backdrop {
    Blur,
    Gradient(usize),
    Color(u32),
}

impl Style {
    pub fn parsed_backdrop(&self) -> Result<Backdrop> {
        let b = self.backdrop.trim().to_ascii_lowercase();
        if b.is_empty() || b == "blur" {
            return Ok(Backdrop::Blur);
        }
        if let Some(i) = GRADIENTS.iter().position(|g| g.id == b) {
            return Ok(Backdrop::Gradient(i));
        }
        if let Some(hex) = b.strip_prefix('#')
            && hex.len() == 6
            && let Ok(v) = u32::from_str_radix(hex, 16)
        {
            return Ok(Backdrop::Color(v));
        }
        Err(Error::Invalid(format!("unknown background '{}' (use blur, a gradient name or #RRGGBB)", self.backdrop)))
    }

    pub fn validate(&self) -> Result<()> {
        self.parsed_backdrop()?;
        let bad = |m: String| Err(Error::Invalid(m));
        if !(0.0..=0.15).contains(&self.padding) {
            return bad(format!("padding must be between 0 and 0.15, got {}", self.padding));
        }
        if !(0.0..=0.1).contains(&self.corners) {
            return bad(format!("corners must be between 0 and 0.1, got {}", self.corners));
        }
        if !(0.0..=1.0).contains(&self.shadow) {
            return bad(format!("shadow must be between 0 and 1, got {}", self.shadow));
        }
        Ok(())
    }
}

// ---- layout -------------------------------------------------------------------------

/// Where the recording sits in the output frame. All values even, so the half-size
/// chroma planes line up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub out_w: u32,
    pub out_h: u32,
    pub fg_x: u32,
    pub fg_y: u32,
    pub fg_w: u32,
    pub fg_h: u32,
}

fn even(v: f64) -> u32 {
    (((v / 2.0).round() * 2.0).max(2.0)) as u32
}

impl Layout {
    /// The largest `aspect`-shaped area inside the frame minus `padding` (fraction of the short side), centred.
    pub fn new(out_w: u32, out_h: u32, aspect: f64, padding: f64) -> Self {
        let pad = if padding > 0.0 { even(padding * out_w.min(out_h) as f64) } else { 0 };
        let (aw, ah) = ((out_w - 2 * pad) as f64, (out_h - 2 * pad) as f64);
        let (fg_w, fg_h) = if aw / ah > aspect { (even(ah * aspect), even(ah)) } else { (even(aw), even(aw / aspect)) };
        let (fg_w, fg_h) = (fg_w.min(out_w - 2 * pad), fg_h.min(out_h - 2 * pad));
        let fg_x = ((out_w - fg_w) / 2) & !1;
        let fg_y = ((out_h - fg_h) / 2) & !1;
        Layout { out_w, out_h, fg_x, fg_y, fg_w, fg_h }
    }

    pub fn aspect(&self) -> f64 {
        self.fg_w as f64 / self.fg_h as f64
    }

    /// The recording fills the whole frame: nothing behind it shows.
    pub fn fills(&self) -> bool {
        self.fg_w == self.out_w && self.fg_h == self.out_h
    }

    pub fn corner_radius(&self, style: &Style) -> u32 {
        (style.corners * self.fg_w.min(self.fg_h) as f64).round() as u32 & !1
    }
}

// ---- colour --------------------------------------------------------------------------

/// sRGB (0-255) to BT.709 limited-range YUV.
pub fn rgb_to_yuv(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let (r, g, b) = (r / 255.0, g / 255.0, b / 255.0);
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let u = (b - y) / 1.8556;
    let v = (r - y) / 1.5748;
    (16.0 + 219.0 * y, 128.0 + 224.0 * u, 128.0 + 224.0 * v)
}

fn rgb(c: u32) -> (f64, f64, f64) {
    ((c >> 16 & 0xFF) as f64, (c >> 8 & 0xFF) as f64, (c & 0xFF) as f64)
}

/// A tiny ordered dither, so gradients do not band in 8 bits.
fn dither(x: usize, y: usize) -> f64 {
    const M: [[f64; 4]; 4] = [[0.0, 8.0, 2.0, 10.0], [12.0, 4.0, 14.0, 6.0], [3.0, 11.0, 1.0, 9.0], [15.0, 7.0, 13.0, 5.0]];
    (M[y & 3][x & 3] + 0.5) / 16.0 - 0.5
}

/// A static backdrop as YUV 4:2:0 planes (Y, U, V), or `None` for the blurred screen.
pub fn backdrop_planes(b: Backdrop, w: usize, h: usize) -> Option<[Vec<u8>; 3]> {
    let colour_at: Box<dyn Fn(f64, f64) -> (f64, f64, f64)> = match b {
        Backdrop::Blur => return None,
        Backdrop::Color(c) => {
            let c = rgb(c);
            Box::new(move |_, _| c)
        }
        Backdrop::Gradient(i) => {
            let g = &GRADIENTS[i];
            let (top, bottom, light) = (rgb(g.top), rgb(g.bottom), rgb(g.light));
            let a = g.angle.to_radians();
            // CSS: the gradient line runs through the centre at `angle`, long enough to reach the corners.
            let (dx, dy) = (a.sin(), -a.cos());
            let (fw, fh) = (w as f64, h as f64);
            let half = (fw * dx.abs() + fh * dy.abs()) / 2.0;
            let (lx, ly) = (g.light_at.0 * fw, g.light_at.1 * fh);
            Box::new(move |x: f64, y: f64| {
                let t = (((x - fw / 2.0) * dx + (y - fh / 2.0) * dy) / (2.0 * half) + 0.5).clamp(0.0, 1.0);
                let mix = |a: f64, b: f64| a + (b - a) * t;
                let base = (mix(top.0, bottom.0), mix(top.1, bottom.1), mix(top.2, bottom.2));
                // One soft elliptical light, fading linearly to nothing.
                let d = (((x - lx) / (1.2 * fw)).powi(2) + ((y - ly) / (0.9 * fh)).powi(2)).sqrt();
                let k = (1.0 - d / 0.55).clamp(0.0, 1.0);
                (base.0 + (light.0 - base.0) * k, base.1 + (light.1 - base.1) * k, base.2 + (light.2 - base.2) * k)
            })
        }
    };
    let (cw, ch) = (w / 2, h / 2);
    let mut py = vec![0u8; w * h];
    let mut pu = vec![0u8; cw * ch];
    let mut pv = vec![0u8; cw * ch];
    for y in 0..h {
        for x in 0..w {
            let (r, g, b) = colour_at(x as f64 + 0.5, y as f64 + 0.5);
            py[y * w + x] = (rgb_to_yuv(r, g, b).0 + dither(x, y)).round().clamp(16.0, 235.0) as u8;
        }
    }
    for y in 0..ch {
        for x in 0..cw {
            let (r, g, b) = colour_at(2.0 * x as f64 + 1.0, 2.0 * y as f64 + 1.0);
            let (_, u, v) = rgb_to_yuv(r, g, b);
            pu[y * cw + x] = (u + dither(x, y)).round().clamp(16.0, 240.0) as u8;
            pv[y * cw + x] = (v + dither(x + 1, y)).round().clamp(16.0, 240.0) as u8;
        }
    }
    Some([py, pu, pv])
}

// ---- corners and shadow -----------------------------------------------------------------

/// Coverage (0-255) of the top-left `r`×`r` corner of a rounded rectangle; mirrored for the others.
pub fn corner_mask(r: usize) -> Vec<u8> {
    let mut m = vec![255u8; r * r];
    let rf = r as f64;
    for y in 0..r {
        for x in 0..r {
            let (dx, dy) = (rf - (x as f64 + 0.5), rf - (y as f64 + 0.5));
            let d = (dx * dx + dy * dy).sqrt();
            m[y * r + x] = ((rf - d + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    m
}

/// How much to darken each pixel (0-255) for a soft shadow under the recording, slightly
/// below it. Full-size (luma) map; `half` gives the chroma-size one.
pub fn shadow_map(l: &Layout, radius: u32, strength: f64) -> Vec<u8> {
    let (w, h) = (l.out_w as usize, l.out_h as usize);
    let short = l.out_w.min(l.out_h) as f64;
    let blur = ((short * 0.022).round() as usize).max(2);
    let drop = (short * 0.012).round() as usize;
    let mut m = vec![0u8; w * h];
    let (x0, y0) = (l.fg_x as usize, (l.fg_y as usize + drop).min(h));
    let (x1, y1) = ((l.fg_x + l.fg_w) as usize, ((l.fg_y + l.fg_h) as usize + drop).min(h));
    let corner = corner_mask(radius as usize);
    let r = radius as usize;
    for y in y0..y1 {
        for x in x0..x1 {
            let (cx, cy) = (x - x0, y - y0);
            let (rw, rh) = (x1 - x0, y1 - y0);
            let mx = if cx < r { Some(cx) } else if cx >= rw - r { Some(rw - 1 - cx) } else { None };
            let my = if cy < r { Some(cy) } else if cy >= rh - r { Some(rh - 1 - cy) } else { None };
            m[y * w + x] = match (mx, my) {
                (Some(a), Some(b)) => corner[b * r + a],
                _ => 255,
            };
        }
    }
    let mut tmp = Vec::new();
    crate::render::box_blur(&mut m, w, h, blur, &mut tmp);
    let k = strength.clamp(0.0, 1.0) * 0.6;
    m.iter_mut().for_each(|v| *v = (*v as f64 * k).round() as u8);
    m
}

/// The chroma-size version of a full-size map.
pub fn half(m: &[u8], w: usize, h: usize) -> Vec<u8> {
    let (cw, ch) = (w / 2, h / 2);
    let mut out = vec![0u8; cw * ch];
    for y in 0..ch {
        for x in 0..cw {
            out[y * cw + x] = m[(2 * y) * w + 2 * x];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_colours_in_yuv() {
        let (y, u, v) = ClickColor::White.yuv();
        assert!((y - 235.0).abs() < 0.01 && (u - 128.0).abs() < 0.01 && (v - 128.0).abs() < 0.01);
        // Yellow: bright, little blue; pink: lots of red.
        let (y, u, _) = ClickColor::Yellow.yuv();
        assert!(y > 180.0 && u < 70.0);
        assert!(ClickColor::Pink.yuv().2 > 200.0);
        // Older settings without the new fields still load.
        let s: Style = serde_json::from_str(r#"{"click_rings":true}"#).unwrap();
        assert_eq!((s.click_effect, s.click_color), (ClickEffect::Ring, ClickColor::White));
        let s: Style = serde_json::from_str(r#"{"click_effect":"ripple","click_color":"teal"}"#).unwrap();
        assert_eq!((s.click_effect, s.click_color), (ClickEffect::Ripple, ClickColor::Teal));
    }

    #[test]
    fn layouts_without_padding_match_the_old_vertical_ones() {
        let l = Layout::new(1080, 1920, 1.0, 0.0);
        assert_eq!((l.fg_x, l.fg_y, l.fg_w, l.fg_h), (0, 420, 1080, 1080));
        let l = Layout::new(1080, 1920, 16.0 / 9.0, 0.0);
        assert_eq!((l.fg_w, l.fg_h, l.fg_y), (1080, 608, 656));
        assert!(Layout::new(2560, 1440, 16.0 / 9.0, 0.0).fills());
    }

    #[test]
    fn padding_shrinks_and_centres_the_recording() {
        let l = Layout::new(2560, 1440, 16.0 / 9.0, 0.05);
        assert_eq!(l.fg_h, 1440 - 2 * 72);
        assert!((l.aspect() - 16.0 / 9.0).abs() < 0.01);
        assert_eq!(l.fg_x, (2560 - l.fg_w) / 2 & !1);
        assert!(l.fg_x % 2 == 0 && l.fg_y % 2 == 0 && l.fg_w % 2 == 0 && l.fg_h % 2 == 0);
    }

    #[test]
    fn backdrops_parse() {
        let mut s = Style::default();
        assert_eq!(s.parsed_backdrop().unwrap(), Backdrop::Blur);
        s.backdrop = "Harbor".into();
        assert_eq!(s.parsed_backdrop().unwrap(), Backdrop::Gradient(0));
        s.backdrop = "#3E4A4F".into();
        assert_eq!(s.parsed_backdrop().unwrap(), Backdrop::Color(0x3E4A4F));
        s.backdrop = "plaid".into();
        assert!(s.parsed_backdrop().is_err());
    }

    #[test]
    fn colours_convert_to_limited_range() {
        let (y, u, v) = rgb_to_yuv(255.0, 255.0, 255.0);
        assert!((y - 235.0).abs() < 0.01 && (u - 128.0).abs() < 0.01 && (v - 128.0).abs() < 0.01);
        assert!((rgb_to_yuv(0.0, 0.0, 0.0).0 - 16.0).abs() < 0.01);
    }

    #[test]
    fn gradient_runs_from_top_to_bottom_colour() {
        let [py, ..] = backdrop_planes(Backdrop::Gradient(5), 64, 64).unwrap(); // sand: light top, dark bottom, straight down
        assert!(py[2 * 64 + 32] > py[61 * 64 + 32]);
    }

    #[test]
    fn corners_are_transparent_outside_and_solid_inside() {
        let m = corner_mask(16);
        assert_eq!(m[0], 0);
        assert_eq!(m[15 * 16 + 15], 255);
    }
}

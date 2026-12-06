//! Video filter graphs per platform. Each graph reads a source label (`[0:v]`, or the
//! output of the cut graph) and produces `[v]`.

use crate::encoder::RateControl;
use crate::preset::{Platform, Reframe};
use crate::probe::MediaInfo;

pub const VERTICAL_W: u32 = 1080;
pub const VERTICAL_H: u32 = 1920;
const MAX_FPS: f64 = 60.0;

#[derive(Debug, Clone, PartialEq)]
pub struct VideoPlan {
    pub graph: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub rate: RateControl,
}

/// Inputs to the graph that are not part of the media itself.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub reframe: Reframe,
    /// Unsharp-mask strength applied after scaling; 0 disables it.
    pub sharpen: f32,
}

pub fn out_fps(info: &MediaInfo) -> f64 {
    info.fps.min(MAX_FPS)
}

/// Height of the screen picture inside the vertical frame (the rest is blurred background).
pub fn vertical_fg_height(info: &MediaInfo, reframe: Reframe) -> u32 {
    match reframe {
        Reframe::Crop { .. } => VERTICAL_H,
        _ => (even(VERTICAL_W as f64 * info.height as f64 / info.width as f64) as u32).min(VERTICAL_H),
    }
}

/// `subs` is an extra filter such as `subtitles=f=captions.ass`, drawn on the final frame.
pub fn plan(info: &MediaInfo, platform: Platform, look: Look, discord_kbps: Option<u32>, src: &str, subs: Option<&str>) -> VideoPlan {
    let fps = out_fps(info);
    let sharp = sharpen(look.sharpen);
    let subs = subs.map(|s| format!(",{s}")).unwrap_or_default();
    let post = format!("{}{subs},format=yuv420p[v]", fps_filter(info.fps));
    let tail = format!("{sharp}{post}");

    match platform {
        Platform::TikTok => {
            let graph = vertical_graph(info, look.reframe, src, &sharp, &post);
            VideoPlan { graph, width: VERTICAL_W, height: VERTICAL_H, fps, rate: RateControl::Quality { cq: 20, max_kbps: 20_000 } }
        }
        Platform::YouTube => {
            // YouTube encodes 1440p+ uploads with VP9/AV1 at much higher bitrates than 1080p.
            let h = if info.width >= info.height && info.height < 1440 { 1440 } else { info.height.min(2160) };
            let (w, h) = scaled_to_height(info, h);
            let max_kbps = if h >= 1440 { 40_000 } else { 16_000 };
            // Same size: no resampling, so nothing to sharpen either (unsharp at 1440p60 is costly).
            let graph = if (w, h) == (info.width, info.height) { format!("{src}null{post}") } else { format!("{src}scale={w}:{h}:flags=lanczos{tail}") };
            VideoPlan {
                graph,
                width: w,
                height: h,
                fps,
                rate: RateControl::Quality { cq: 18, max_kbps },
            }
        }
        Platform::Discord => {
            let kbps = discord_kbps.unwrap_or(2_000);
            // Fewer pixels at low bitrates looks cleaner than blocky 1080p.
            let wanted = match kbps {
                4_000.. => 1080,
                1_800.. => 720,
                _ => 480,
            };
            let (w, h) = scaled_to_height(info, wanted.min(info.height));
            VideoPlan {
                graph: format!("{src}scale={w}:{h}:flags=lanczos{tail}"),
                width: w,
                height: h,
                fps,
                rate: RateControl::Target { kbps },
            }
        }
    }
}

fn vertical_graph(info: &MediaInfo, reframe: Reframe, src: &str, sharp: &str, post: &str) -> String {
    let (sw, sh) = (info.width as f64, info.height as f64);
    // Auto is rendered frame by frame (see render.rs); here it falls back to the plain fit.
    let reframe = if reframe == Reframe::Auto { Reframe::default() } else { reframe };
    match reframe {
        Reframe::Auto => unreachable!("replaced above"),
        Reframe::Fit { zoom, focus_x, focus_y } => {
            let region = if zoom > 1.0 {
                let (cw, ch) = (even(sw / zoom as f64), even(sh / zoom as f64));
                let cx = (focus_x as f64 * sw - cw / 2.0).clamp(0.0, sw - cw).round();
                let cy = (focus_y as f64 * sh - ch / 2.0).clamp(0.0, sh - ch).round();
                format!("crop={cw}:{ch}:{cx}:{cy},")
            } else {
                String::new()
            };
            // The background is blurred at quarter size: same look, a fraction of the CPU.
            format!(
                "{src}split=2[bgsrc][fgsrc];\
                 [bgsrc]scale=270:480:force_original_aspect_ratio=increase,crop=270:480,\
                 boxblur=10:2,eq=brightness=-0.08:saturation=0.85,scale={VERTICAL_W}:{VERTICAL_H}[bg];\
                 [fgsrc]{region}scale={VERTICAL_W}:{VERTICAL_H}:force_original_aspect_ratio=decrease:\
                 force_divisible_by=2:flags=lanczos{sharp}[fg];\
                 [bg][fg]overlay=(W-w)/2:(H-h)/2{post}"
            )
        }
        Reframe::Crop { focus_x } => {
            let target = VERTICAL_W as f64 / VERTICAL_H as f64;
            let (cw, ch) = if sw / sh > target { (even(sh * target), even(sh)) } else { (even(sw), even(sw / target)) };
            let cx = (focus_x as f64 * sw - cw / 2.0).clamp(0.0, sw - cw).round();
            let cy = ((sh - ch) / 2.0).round();
            format!("{src}crop={cw}:{ch}:{cx}:{cy},scale={VERTICAL_W}:{VERTICAL_H}:flags=lanczos{sharp}{post}")
        }
    }
}

fn scaled_to_height(info: &MediaInfo, h: u32) -> (u32, u32) {
    let h = even(h as f64) as u32;
    let w = even(info.width as f64 * h as f64 / info.height as f64) as u32;
    (w, h)
}

fn even(v: f64) -> f64 {
    ((v / 2.0).round() * 2.0).max(2.0)
}

fn sharpen(amount: f32) -> String {
    if amount > 0.0 { format!(",unsharp=5:5:{amount:.2}:5:5:0") } else { String::new() }
}

fn fps_filter(src_fps: f64) -> String {
    if src_fps > MAX_FPS + 0.5 { format!(",fps={MAX_FPS}") } else { String::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(w: u32, h: u32, fps: f64) -> MediaInfo {
        MediaInfo {
            width: w,
            height: h,
            fps,
            duration_s: 600.0,
            video_codec: "h264".into(),
            bitrate_kbps: None,
            audio_tracks: 1,
            audio_codec: None,
            audio_titles: Vec::new(),
            color_space: None,
            color_range: None,
        }
    }
    const LOOK: Look = Look { reframe: Reframe::Fit { zoom: 1.0, focus_x: 0.5, focus_y: 0.5 }, sharpen: 0.4 };

    #[test]
    fn tiktok_fit_is_vertical_with_blur() {
        let p = plan(&info(2560, 1440, 60.0), Platform::TikTok, LOOK, None, "[0:v]", None);
        assert_eq!((p.width, p.height), (1080, 1920));
        assert!(p.graph.contains("boxblur"));
        assert!(p.graph.contains("flags=lanczos,unsharp=5:5:0.40:5:5:0[fg]"), "{}", p.graph);
        assert!(p.graph.ends_with("overlay=(W-w)/2:(H-h)/2,format=yuv420p[v]"));
        assert!(!p.graph.contains("crop=1280"));
    }

    #[test]
    fn tiktok_zoom_crops_region() {
        let look = Look { reframe: Reframe::Fit { zoom: 2.0, focus_x: 0.0, focus_y: 1.0 }, sharpen: 0.0 };
        let p = plan(&info(2560, 1440, 60.0), Platform::TikTok, look, None, "[0:v]", None);
        // Half-size region pinned to the bottom-left corner.
        assert!(p.graph.contains("crop=1280:720:0:720,"), "{}", p.graph);
        assert!(!p.graph.contains("unsharp"));
    }

    #[test]
    fn tiktok_crop_full_height_slice() {
        let look = Look { reframe: Reframe::Crop { focus_x: 1.0 }, sharpen: 0.0 };
        let p = plan(&info(2560, 1440, 30.0), Platform::TikTok, look, None, "[0:v]", None);
        // 1440 * 9/16 = 810, pinned to the right edge.
        assert!(p.graph.starts_with("[0:v]crop=810:1440:1750:0,scale=1080:1920"), "{}", p.graph);
    }

    #[test]
    fn youtube_lifts_1080p_to_1440p() {
        let p = plan(&info(1920, 1080, 60.0), Platform::YouTube, LOOK, None, "[0:v]", None);
        assert_eq!((p.width, p.height), (2560, 1440));
        let p = plan(&info(3840, 2160, 60.0), Platform::YouTube, LOOK, None, "[0:v]", None);
        assert_eq!((p.width, p.height), (3840, 2160));
        assert_eq!(p.graph, "[0:v]null,format=yuv420p[v]");
    }

    #[test]
    fn discord_scales_down_for_low_bitrate_and_caps_fps() {
        let p = plan(&info(2560, 1440, 120.0), Platform::Discord, LOOK, Some(1200), "[0:v]", None);
        assert_eq!((p.width, p.height), (854, 480));
        assert_eq!(p.fps, 60.0);
        assert!(p.graph.contains(",fps=60"));
    }
}

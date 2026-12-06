//! Encoder selection (NVIDIA NVENC when it works, x264 otherwise) and its arguments.

use serde::Serialize;

use crate::ffmpeg;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Encoder {
    Nvenc,
    X264,
}

impl Encoder {
    pub fn name(self) -> &'static str {
        match self {
            Encoder::Nvenc => "h264_nvenc (GPU)",
            Encoder::X264 => "libx264 (CPU)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateControl {
    /// Constant quality (lower `cq` = better), capped at `max_kbps`.
    Quality { cq: u8, max_kbps: u32 },
    /// Average bitrate, for size-limited uploads.
    Target { kbps: u32 },
}

/// Listing h264_nvenc in `ffmpeg -encoders` does not prove a usable GPU and driver,
/// so encode a fraction of a second to be sure.
pub fn detect() -> Encoder {
    let args: Vec<String> = [
        "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
        "color=c=black:s=256x256:r=30:d=0.2", "-c:v", "h264_nvenc", "-f", "null", "-",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    match ffmpeg::output("ffmpeg", &args) {
        Ok(out) if out.status.success() => Encoder::Nvenc,
        _ => Encoder::X264,
    }
}

pub fn video_args(encoder: Encoder, rate: RateControl, fps: f64) -> Vec<String> {
    let gop = ((fps * 2.0).round() as u32).max(1).to_string();
    let mut a: Vec<String> = Vec::new();
    let mut push = |items: &[&str]| a.extend(items.iter().map(|s| s.to_string()));

    match encoder {
        Encoder::Nvenc => {
            push(&["-c:v", "h264_nvenc", "-preset", "p7", "-tune", "hq", "-profile:v", "high"]);
            // Adaptive quantisation spends bits on edges: keeps small UI text crisp.
            push(&["-spatial-aq", "1", "-temporal-aq", "1", "-rc-lookahead", "32", "-rc", "vbr"]);
            match rate {
                RateControl::Quality { cq, max_kbps } => {
                    let (cq, max, buf) = (cq.to_string(), format!("{max_kbps}k"), format!("{}k", max_kbps * 2));
                    push(&["-cq", &cq, "-b:v", "0", "-maxrate", &max, "-bufsize", &buf]);
                }
                RateControl::Target { kbps } => {
                    let (b, max, buf) = (format!("{kbps}k"), format!("{}k", kbps * 3 / 2), format!("{}k", kbps * 2));
                    push(&["-multipass", "fullres", "-b:v", &b, "-maxrate", &max, "-bufsize", &buf]);
                }
            }
        }
        Encoder::X264 => {
            push(&["-c:v", "libx264", "-preset", "medium", "-profile:v", "high"]);
            match rate {
                RateControl::Quality { cq, max_kbps } => {
                    let (crf, max, buf) = (cq.to_string(), format!("{max_kbps}k"), format!("{}k", max_kbps * 2));
                    push(&["-crf", &crf, "-maxrate", &max, "-bufsize", &buf]);
                }
                RateControl::Target { kbps } => {
                    let (b, max, buf) = (format!("{kbps}k"), format!("{}k", kbps * 3 / 2), format!("{}k", kbps * 2));
                    push(&["-b:v", &b, "-maxrate", &max, "-bufsize", &buf]);
                }
            }
        }
    }
    push(&["-g", &gop]);
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nvenc_quality_args() {
        let a = video_args(Encoder::Nvenc, RateControl::Quality { cq: 20, max_kbps: 20000 }, 60.0).join(" ");
        assert!(a.contains("-c:v h264_nvenc"));
        assert!(a.contains("-cq 20 -b:v 0 -maxrate 20000k -bufsize 40000k"));
        assert!(a.ends_with("-g 120"));
    }

    #[test]
    fn x264_target_args() {
        let a = video_args(Encoder::X264, RateControl::Target { kbps: 1000 }, 30.0).join(" ");
        assert!(a.contains("-b:v 1000k -maxrate 1500k -bufsize 2000k"));
    }
}

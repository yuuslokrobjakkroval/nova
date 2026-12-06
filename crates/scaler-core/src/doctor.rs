//! Is this machine ready? (ffmpeg, GPU encoder, whisper) and recording tips.

use serde::Serialize;

use crate::captions;
use crate::encoder::{self, Encoder};
use crate::probe::MediaInfo;

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    /// Short machine name: ffmpeg, ffprobe, encoder, whisper, model.
    pub name: &'static str,
    pub ok: bool,
    pub detail: String,
}

fn version(tool: &str) -> Result<String, String> {
    crate::ffmpeg::command(tool, &["-version".to_owned()], None)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next().map(str::to_owned))
        .ok_or_else(|| format!("{tool} not found on PATH"))
}

/// Run every check. Takes a second or two (the encoder check encodes a tiny clip).
pub fn checks() -> Vec<Check> {
    let mut out = Vec::new();
    let mut push = |name, r: Result<String, String>| {
        let (ok, detail) = match r {
            Ok(d) => (true, d),
            Err(d) => (false, d),
        };
        out.push(Check { name, ok, detail });
    };
    let ffmpeg = version("ffmpeg");
    let have_ffmpeg = ffmpeg.is_ok();
    push("ffmpeg", ffmpeg);
    push("ffprobe", version("ffprobe"));
    push(
        "encoder",
        match have_ffmpeg.then(encoder::detect) {
            Some(Encoder::Nvenc) => Ok("NVENC (GPU)".into()),
            Some(Encoder::X264) => Err("NVENC unavailable; the CPU encoder will be used (slower)".into()),
            None => Err("needs ffmpeg".into()),
        },
    );
    match captions::locate(None) {
        Ok(w) => {
            let found: Vec<String> = w.exes.iter().filter(|p| p.is_file()).map(|p| p.display().to_string()).collect();
            push("whisper", if found.is_empty() { Err("whisper-cli not found; captions need it".into()) } else { Ok(found.join("\n")) });
            push("model", if w.model.is_file() { Ok(w.model.display().to_string()) } else { Err(format!("{} not found", w.model.display())) });
        }
        Err(e) => push("whisper", Err(e.to_string())),
    }
    out
}

/// Advice for better source recordings.
pub fn tips(info: &MediaInfo) -> Vec<String> {
    let mut t = Vec::new();
    if info.width > info.height && info.height < 1440 {
        t.push(format!("Recorded at {}p. Recording at 1440p in OBS gives zoomed vertical video more detail to work with.", info.height));
    }
    if info.fps < 50.0 {
        t.push("60 fps recordings make scrolling and cursor movement look smoother.".into());
    }
    if info.duration_s > 10.0 * 60.0 {
        t.push("Over 10 minutes: post the full video on YouTube and share parts or highlights on TikTok.".into());
    }
    if let Some(kbps) = info.bitrate_kbps {
        if kbps < 8_000 && info.height >= 1080 {
            t.push(format!("{:.1} Mbps is low for screen content; use CQP 16-18 in OBS.", kbps as f64 / 1000.0));
        }
    }
    t
}

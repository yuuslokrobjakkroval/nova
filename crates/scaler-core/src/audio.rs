//! Voice cleanup and two-pass loudness normalisation (EBU R128, -14 LUFS like TikTok/YouTube).

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::ffmpeg;

pub const TARGET_I: f64 = -14.0;
pub const TARGET_TP: f64 = -1.5;
pub const TARGET_LRA: f64 = 11.0;

/// Cuts low rumble (desk bumps, fans) and removes steady background hiss.
pub(crate) const CLEANUP: &str = "highpass=f=80,afftdn=nf=-25";

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Loudness {
    pub input_i: f64,
    pub input_tp: f64,
    pub input_lra: f64,
    pub input_thresh: f64,
    pub target_offset: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub enum AudioLevel {
    /// First pass done: the second pass can normalise linearly (most natural sound).
    Measured(Loudness),
    /// Track is silent; normalising would only amplify noise.
    Silent,
    /// Not measured (e.g. dry run): fall back to single-pass loudnorm.
    Unknown,
}

fn loudnorm_base() -> String {
    format!("loudnorm=I={TARGET_I}:TP={TARGET_TP}:LRA={TARGET_LRA}")
}

/// First pass: decode the audio once and let loudnorm report what it found.
pub fn measure(
    input: &Path,
    track: usize,
    clean: bool,
    duration_s: f64,
    on_progress: &mut dyn FnMut(f64),
) -> Result<AudioLevel> {
    let mut filter = String::new();
    if clean {
        filter.push_str(CLEANUP);
        filter.push(',');
    }
    filter.push_str(&loudnorm_base());
    filter.push_str(":print_format=json");

    let args: Vec<String> = vec![
        "-hide_banner".into(), "-nostats".into(), "-progress".into(), "pipe:1".into(),
        "-i".into(), ffmpeg::path_arg(input)?,
        "-map".into(), format!("0:a:{track}"), "-af".into(), filter,
        "-f".into(), "null".into(), "-".into(),
    ];
    let stderr = ffmpeg::run_with_progress(&args, None, duration_s, on_progress)?;
    let l = parse_loudnorm_json(&stderr)?;
    Ok(if !l.input_i.is_finite() || l.input_i < -70.0 { AudioLevel::Silent } else { AudioLevel::Measured(l) })
}

pub fn parse_loudnorm_json(stderr: &str) -> Result<Loudness> {
    #[derive(Deserialize)]
    struct Raw {
        input_i: String,
        input_tp: String,
        input_lra: String,
        input_thresh: String,
        target_offset: String,
    }
    let err = |detail: String| Error::Parse { what: "loudnorm measurement", detail };
    let start = stderr.rfind('{').ok_or_else(|| err("no JSON in ffmpeg output".into()))?;
    let end = stderr[start..].find('}').ok_or_else(|| err("unterminated JSON".into()))? + start;
    let raw: Raw = serde_json::from_str(&stderr[start..=end]).map_err(|e| err(e.to_string()))?;
    // Rust parses "-inf" / "inf", which loudnorm prints for silence.
    let num = |s: &str| s.trim().parse::<f64>().map_err(|e| err(format!("'{s}': {e}")));
    Ok(Loudness {
        input_i: num(&raw.input_i)?,
        input_tp: num(&raw.input_tp)?,
        input_lra: num(&raw.input_lra)?,
        input_thresh: num(&raw.input_thresh)?,
        target_offset: num(&raw.target_offset)?,
    })
}

/// The audio filter chain for the final encode.
pub fn filter_chain(clean: bool, level: &AudioLevel) -> String {
    let mut parts: Vec<String> = Vec::new();
    if clean {
        parts.push(CLEANUP.into());
    }
    match level {
        AudioLevel::Measured(l) => parts.push(format!(
            "{}:measured_I={:.2}:measured_TP={:.2}:measured_LRA={:.2}:measured_thresh={:.2}:offset={:.2}:linear=true",
            loudnorm_base(), l.input_i, l.input_tp, l.input_lra, l.input_thresh, l.target_offset
        )),
        AudioLevel::Unknown => parts.push(loudnorm_base()),
        AudioLevel::Silent => {}
    }
    // loudnorm resamples to 192 kHz internally; bring it back to 48 kHz.
    parts.push("aresample=48000".into());
    parts.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    const STDERR: &str = r#"
[Parsed_loudnorm_2 @ 000001]
{
	"input_i" : "-27.61",
	"input_tp" : "-9.02",
	"input_lra" : "6.10",
	"input_thresh" : "-38.07",
	"output_i" : "-14.20",
	"output_tp" : "-1.50",
	"output_lra" : "5.20",
	"output_thresh" : "-24.60",
	"normalization_type" : "dynamic",
	"target_offset" : "0.20"
}
"#;

    #[test]
    fn parses_measurement() {
        let l = parse_loudnorm_json(STDERR).unwrap();
        assert_eq!(l.input_i, -27.61);
        assert_eq!(l.target_offset, 0.20);
    }

    #[test]
    fn silence_parses_as_infinite() {
        let s = STDERR.replace("\"-27.61\"", "\"-inf\"");
        assert!(parse_loudnorm_json(&s).unwrap().input_i.is_infinite());
    }

    #[test]
    fn chain_for_measured_audio() {
        let l = parse_loudnorm_json(STDERR).unwrap();
        let c = filter_chain(true, &AudioLevel::Measured(l));
        assert!(c.starts_with("highpass=f=80,afftdn=nf=-25,loudnorm=I=-14:TP=-1.5:LRA=11:measured_I=-27.61"));
        assert!(c.ends_with("linear=true,aresample=48000"));
        assert_eq!(filter_chain(false, &AudioLevel::Silent), "aresample=48000");
    }
}

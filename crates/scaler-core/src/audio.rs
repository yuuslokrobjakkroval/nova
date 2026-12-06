//! Voice cleanup and two-pass loudness normalisation (EBU R128, -14 LUFS like TikTok/YouTube).

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::ffmpeg;
use crate::probe::MediaInfo;

pub const TARGET_I: f64 = -14.0;
pub const TARGET_TP: f64 = -1.5;
pub const TARGET_LRA: f64 = 11.0;

/// Titles of the extra tracks in Scaler's own recordings (scaler-capture screen.rs).
pub const MIC_TITLE: &str = "Microphone";
pub const SYSTEM_TITLE: &str = "System sound";

/// Where the voice comes from.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Voice {
    /// One track, cleaned as a whole.
    Track { track: usize },
    /// A Scaler recording with the microphone and the system sound also on tracks of their
    /// own: only the microphone is cleaned, and the system sound is mixed back under it.
    Split { mic: usize, system: usize },
}

impl Voice {
    /// `track` is the one asked for; the default (0, the mix) uses the separate tracks when the
    /// recording has them.
    pub fn detect(info: &MediaInfo, track: usize) -> Voice {
        let find = |title: &str| info.audio_titles.iter().position(|t| t.eq_ignore_ascii_case(title));
        match (track, find(MIC_TITLE), find(SYSTEM_TITLE)) {
            (0, Some(mic), Some(system)) => Voice::Split { mic, system },
            _ => Voice::Track { track },
        }
    }

    /// The track to listen to for speech: pauses and captions.
    pub fn speech_track(&self) -> usize {
        match *self {
            Voice::Track { track } => track,
            Voice::Split { mic, .. } => mic,
        }
    }
}

/// How much to clean the voice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Noise {
    /// As recorded.
    Off,
    /// FFmpeg filters: rumble, mains hum, steady hiss.
    #[default]
    Standard,
    /// DeepFilterNet (`voice.rs`): any background noise, not only steady.
    Ai,
}

/// How the voice is cleaned, and what the checks found out about it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Cleanup {
    pub noise: Noise,
    /// Mains hum (50 or 60 Hz) heard on the voice track.
    pub hum_hz: Option<f64>,
    /// The voice was processed (echo cancelled and/or denoised) into `voice::VOICE_FILE`
    /// in the work folder: FFmpeg must run there, and reads it instead of the track.
    pub voice_file: bool,
}

impl Cleanup {
    /// At least the standard cleanup (speech recognition does better without noise).
    pub fn for_speech(&self) -> Cleanup {
        Cleanup { noise: if self.noise == Noise::Off { Noise::Standard } else { self.noise }, ..*self }
    }
}

/// Voice cleanup: cut rumble below the voice, notch out mains hum and its harmonics, then
/// remove steady background noise (the noise level is tracked as it changes) unless
/// DeepFilterNet already removed it.
pub fn cleanup_chain(c: &Cleanup) -> String {
    if c.noise == Noise::Off {
        return "anull".into();
    }
    let mut s = String::from("highpass=f=80");
    if let Some(f) = c.hum_hz {
        for k in 1..=4 {
            s.push_str(&format!(",bandreject=f={:.0}:width_type=q:w=12", f * k as f64));
        }
    }
    if !(c.noise == Noise::Ai && c.voice_file) {
        s.push_str(",afftdn=nr=18:nf=-40:tn=1");
    }
    s
}

/// `[<input>:a:..]` -> the voice (cleaned as `c` says), with the system sound at
/// `system_volume` for split recordings -> `out` (a label such as `[src]`).
pub fn source_graph(input: usize, voice: Voice, c: &Cleanup, system_volume: f64, out: &str) -> String {
    let chain = cleanup_chain(c);
    let track = |t: usize| {
        if c.voice_file { format!("amovie={},aresample=48000,", crate::voice::VOICE_FILE) } else { format!("[{input}:a:{t}]") }
    };
    match voice {
        Voice::Track { track: t } => format!("{}{chain}{out}", track(t)),
        Voice::Split { mic, system } => format!(
            "{}{chain}[vmic];[{input}:a:{system}]volume={:.3}[vsys];[vmic][vsys]amix=inputs=2:duration=longest:normalize=0{out}",
            track(mic),
            system_volume.clamp(0.0, 1.0)
        ),
    }
}

/// Look for mains hum: narrow peaks at the harmonics of 50 or 60 Hz, well above the
/// frequencies just beside them. Listens to the first two minutes.
pub fn detect_hum(input: &Path, track: usize) -> Result<Option<f64>> {
    let mut bands: Vec<(String, f64)> = Vec::new();
    for base in [50.0, 60.0] {
        for k in 1..=3 {
            let f = base * k as f64;
            for (tag, g) in [("p", 1.0), ("l", 0.88), ("h", 1.13)] {
                bands.push((format!("b{}{}{tag}", base as u32, k), f * g));
            }
        }
    }
    let n = bands.len();
    let mut graph = format!("[0:a:{track}]aresample=8000,pan=mono|c0=c0,asplit={n}");
    for i in 0..n {
        graph.push_str(&format!("[s{i}]"));
    }
    for (i, (name, f)) in bands.iter().enumerate() {
        graph.push_str(&format!(";[s{i}]bandpass=f={f:.1}:width_type=q:w=30,astats@{name}=measure_perchannel=none:measure_overall=RMS_level"));
        graph.push_str(if i + 1 == n { "[out]" } else { ",anullsink" });
    }
    let args: Vec<String> = vec![
        "-hide_banner".into(), "-nostats".into(), "-t".into(), "120".into(),
        "-i".into(), ffmpeg::path_arg(input)?,
        "-filter_complex".into(), graph, "-map".into(), "[out]".into(), "-f".into(), "null".into(), "-".into(),
    ];
    let stderr = ffmpeg::run_with_progress(&args, None, 120.0, &mut |_| {})?;
    Ok(hum_from_stats(&stderr))
}

fn hum_from_stats(stderr: &str) -> Option<f64> {
    let level = |name: &str| -> Option<f64> {
        let tag = format!("[astats@{name} ");
        stderr.lines().filter(|l| l.contains(&tag)).find_map(|l| l.split("RMS level dB:").nth(1)).and_then(|v| v.trim().parse::<f64>().ok())
    };
    // How far the strongest harmonic stands above the frequencies beside it (hum is a narrow,
    // steady peak; voice and music spread out). Measured: 7.9 dB on a humming USB mic,
    // under 2 dB on a clean one.
    let score = |base: u32| -> f64 {
        (1..=3)
            .filter_map(|k| {
                let p = level(&format!("b{base}{k}p"))?;
                let side = (level(&format!("b{base}{k}l"))? + level(&format!("b{base}{k}h"))?) / 2.0;
                Some(p - side)
            })
            .fold(f64::NEG_INFINITY, f64::max)
    };
    let (s50, s60) = (score(50), score(60));
    let (base, best) = if s50 >= s60 { (50.0, s50) } else { (60.0, s60) };
    (best > 6.0).then_some(base)
}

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
/// `source` is a graph ending in `[src]` (see `source_graph`).
pub fn measure(input: &Path, source: &str, workdir: Option<&Path>, duration_s: f64, on_progress: &mut dyn FnMut(f64)) -> Result<AudioLevel> {
    let filter = format!("{source};[src]{}:print_format=json[out]", loudnorm_base());

    let args: Vec<String> = vec![
        "-hide_banner".into(), "-nostats".into(), "-progress".into(), "pipe:1".into(),
        "-i".into(), ffmpeg::path_arg(input)?,
        "-filter_complex".into(), filter, "-map".into(), "[out]".into(),
        "-f".into(), "null".into(), "-".into(),
    ];
    let stderr = ffmpeg::run_with_progress(&args, workdir, duration_s, on_progress)?;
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

/// Loudness for the final encode (after `source_graph` and the cuts).
pub fn filter_chain(level: &AudioLevel) -> String {
    let mut parts: Vec<String> = Vec::new();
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
        let c = filter_chain(&AudioLevel::Measured(l));
        assert!(c.starts_with("loudnorm=I=-14:TP=-1.5:LRA=11:measured_I=-27.61"));
        assert!(c.ends_with("linear=true,aresample=48000"));
        assert_eq!(filter_chain(&AudioLevel::Silent), "aresample=48000");
    }

    #[test]
    fn hum_notches_and_split_voice() {
        assert_eq!(cleanup_chain(&Cleanup::default()), "highpass=f=80,afftdn=nr=18:nf=-40:tn=1");
        let c = cleanup_chain(&Cleanup { hum_hz: Some(50.0), ..Cleanup::default() });
        assert!(c.contains("bandreject=f=100:") && c.contains("bandreject=f=200:"));
        let g = source_graph(1, Voice::Split { mic: 1, system: 2 }, &Cleanup::default(), 0.5, "[src]");
        assert!(g.starts_with("[1:a:1]highpass") && g.contains("[1:a:2]volume=0.500[vsys]") && g.ends_with("normalize=0[src]"));
        let off = Cleanup { noise: Noise::Off, ..Cleanup::default() };
        assert_eq!(source_graph(0, Voice::Track { track: 0 }, &off, 0.5, "[src]"), "[0:a:0]anull[src]");
        assert_eq!(cleanup_chain(&off.for_speech()), cleanup_chain(&Cleanup::default()));
    }

    #[test]
    fn processed_voice_replaces_the_microphone() {
        // DeepFilterNet did the denoising: no afftdn on top, and the WAV is read instead of the track.
        let ai = Cleanup { noise: Noise::Ai, voice_file: true, hum_hz: None };
        let g = source_graph(0, Voice::Split { mic: 1, system: 2 }, &ai, 0.5, "[src]");
        assert!(g.starts_with("amovie=voice.wav,aresample=48000,highpass=f=80[vmic];[0:a:2]"), "{g}");
        // AI chosen but the processing failed: the standard filters still run.
        assert!(cleanup_chain(&Cleanup { voice_file: false, ..ai }).contains("afftdn"));
    }

    #[test]
    fn split_tracks_are_found_by_title() {
        let info = crate::probe::parse_ffprobe_json(
            r#"{"streams":[{"codec_type":"video","width":1920,"height":1080,"r_frame_rate":"30/1"},
            {"codec_type":"audio","tags":{"title":"Mix"}},{"codec_type":"audio","tags":{"title":"Microphone"}},
            {"codec_type":"audio","tags":{"TITLE":"System sound"}}],"format":{"duration":"10"}}"#,
        )
        .unwrap();
        assert_eq!(Voice::detect(&info, 0), Voice::Split { mic: 1, system: 2 });
        assert_eq!(Voice::detect(&info, 2), Voice::Track { track: 2 });
        assert_eq!(Voice::detect(&info, 0).speech_track(), 1);
    }

    /// `SCALER_HUM_FILE=<video> cargo test -p scaler-core hum_on_file -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn hum_on_file() {
        let f = std::env::var("SCALER_HUM_FILE").expect("SCALER_HUM_FILE");
        println!("hum: {:?}", detect_hum(Path::new(&f), 0).unwrap());
    }

    #[test]
    fn hum_is_a_peak_above_its_neighbours() {
        let mut log = String::new();
        for base in [50u32, 60] {
            for k in 1..=3 {
                let peak = if base == 50 && k > 1 { -30.0 } else { -45.0 };
                log += &format!("[astats@b{base}{k}p @ 0x1] RMS level dB: {peak}
[astats@b{base}{k}l @ 0x1] RMS level dB: -44
[astats@b{base}{k}h @ 0x1] RMS level dB: -46
");
            }
        }
        assert_eq!(hum_from_stats(&log), Some(50.0));
        assert_eq!(hum_from_stats(&log.replace("-30", "-45")), None);
    }
}

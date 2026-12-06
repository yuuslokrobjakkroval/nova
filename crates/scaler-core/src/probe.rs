//! Read resolution, frame rate, duration and audio layout with ffprobe.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::ffmpeg;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MediaInfo {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration_s: f64,
    pub video_codec: String,
    pub bitrate_kbps: Option<u64>,
    /// Number of audio tracks. OBS can record the mic on its own track.
    pub audio_tracks: usize,
    pub audio_codec: Option<String>,
    /// Each audio track's title ("" when untitled). Scaler recordings name theirs.
    pub audio_titles: Vec<String>,
    /// e.g. "bt709", "smpte170m"; None when untagged.
    pub color_space: Option<String>,
    /// "tv" (limited) or "pc" (full); None when untagged.
    pub color_range: Option<String>,
}

impl MediaInfo {
    pub fn has_audio(&self) -> bool {
        self.audio_tracks > 0
    }

    /// Already BT.709 limited range (OBS's default), or untagged and treated as such.
    pub fn is_bt709_tv(&self) -> bool {
        let ok = |v: &Option<String>, good: &str| v.as_deref().is_none_or(|s| s == good || s == "unknown");
        ok(&self.color_space, "bt709") && ok(&self.color_range, "tv")
    }
}

pub fn probe(path: &Path) -> Result<MediaInfo> {
    if !path.is_file() {
        return Err(Error::Invalid(format!("input file not found: {}", path.display())));
    }
    let args: Vec<String> = ["-v", "error", "-print_format", "json", "-show_format", "-show_streams"]
        .into_iter()
        .map(String::from)
        .chain([ffmpeg::path_arg(path)?])
        .collect();
    let out = ffmpeg::output("ffprobe", &args)?;
    if !out.status.success() {
        return Err(Error::ToolFailed {
            tool: "ffprobe",
            status: out.status,
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        });
    }
    parse_ffprobe_json(&String::from_utf8_lossy(&out.stdout))
}

#[derive(Deserialize)]
struct FfprobeOut {
    #[serde(default)]
    streams: Vec<Stream>,
    format: Format,
}

#[derive(Deserialize)]
struct Stream {
    codec_type: String,
    codec_name: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    avg_frame_rate: Option<String>,
    r_frame_rate: Option<String>,
    duration: Option<String>,
    disposition: Option<Disposition>,
    color_space: Option<String>,
    color_range: Option<String>,
    #[serde(default)]
    tags: std::collections::HashMap<String, String>,
}

#[derive(Deserialize)]
struct Disposition {
    #[serde(default)]
    attached_pic: u8,
}

#[derive(Deserialize)]
struct Format {
    duration: Option<String>,
    bit_rate: Option<String>,
}

pub fn parse_ffprobe_json(json: &str) -> Result<MediaInfo> {
    let out: FfprobeOut = serde_json::from_str(json).map_err(|e| Error::Parse {
        what: "ffprobe output",
        detail: e.to_string(),
    })?;

    let is_cover_art = |s: &Stream| s.disposition.as_ref().is_some_and(|d| d.attached_pic == 1);
    let video = out
        .streams
        .iter()
        .find(|s| s.codec_type == "video" && !is_cover_art(s))
        .ok_or(Error::NoVideo)?;
    let audio: Vec<&Stream> = out.streams.iter().filter(|s| s.codec_type == "audio").collect();

    let (width, height) = match (video.width, video.height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => (w, h),
        _ => return Err(Error::Parse { what: "video size", detail: "missing width/height".into() }),
    };

    let fps = parse_rate(video.avg_frame_rate.as_deref())
        .or_else(|| parse_rate(video.r_frame_rate.as_deref()))
        .unwrap_or(30.0);

    let duration_s = out
        .format
        .duration
        .as_deref()
        .or(video.duration.as_deref())
        .and_then(|d| d.parse::<f64>().ok())
        .filter(|d| *d > 0.0)
        .ok_or_else(|| Error::Invalid("could not determine the video's duration".into()))?;

    Ok(MediaInfo {
        width,
        height,
        fps,
        duration_s,
        video_codec: video.codec_name.clone().unwrap_or_else(|| "unknown".into()),
        bitrate_kbps: out.format.bit_rate.as_deref().and_then(|b| b.parse::<u64>().ok()).map(|b| b / 1000),
        audio_tracks: audio.len(),
        audio_codec: audio.first().and_then(|a| a.codec_name.clone()),
        audio_titles: audio
            .iter()
            .map(|a| a.tags.iter().find(|(k, _)| k.eq_ignore_ascii_case("title")).map(|(_, v)| v.clone()).unwrap_or_default())
            .collect(),
        color_space: video.color_space.clone(),
        color_range: video.color_range.clone(),
    })
}

/// Parse an ffprobe rate such as "60/1" or "30000/1001".
fn parse_rate(r: Option<&str>) -> Option<f64> {
    let (n, d) = r?.split_once('/')?;
    let (n, d) = (n.parse::<f64>().ok()?, d.parse::<f64>().ok()?);
    (d > 0.0 && n > 0.0).then(|| n / d)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OBS_MKV: &str = r#"{
      "streams": [
        {"codec_type":"video","codec_name":"hevc","width":2560,"height":1440,
         "avg_frame_rate":"0/0","r_frame_rate":"60/1"},
        {"codec_type":"audio","codec_name":"aac"},
        {"codec_type":"audio","codec_name":"aac","tags":{"title":"Microphone"}}
      ],
      "format": {"duration":"754.120000","bit_rate":"21000000"}
    }"#;

    #[test]
    fn parses_obs_recording() {
        let info = parse_ffprobe_json(OBS_MKV).unwrap();
        assert_eq!((info.width, info.height), (2560, 1440));
        assert_eq!(info.fps, 60.0);
        assert_eq!(info.audio_tracks, 2);
        assert_eq!(info.audio_titles, vec!["".to_string(), "Microphone".to_string()]);
        assert_eq!(info.bitrate_kbps, Some(21000));
        assert!((info.duration_s - 754.12).abs() < 1e-6);
    }

    #[test]
    fn ntsc_rate() {
        let fps = parse_rate(Some("30000/1001")).unwrap();
        assert!((fps - 29.97).abs() < 0.01);
        assert_eq!(parse_rate(Some("0/0")), None);
    }

    #[test]
    fn skips_cover_art_and_requires_video() {
        let json = r#"{"streams":[{"codec_type":"video","width":500,"height":500,
            "disposition":{"attached_pic":1}}],"format":{"duration":"3"}}"#;
        assert!(matches!(parse_ffprobe_json(json), Err(Error::NoVideo)));
    }
}

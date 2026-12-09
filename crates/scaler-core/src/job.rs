//! One recording from start to finish, shared by every front-end (CLI, desktop app,
//! web server): pick output paths, prepare once, write captions and chapters,
//! encode each preset. Also the folder scanning behind "watch my OBS folder".

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::cancel;
use crate::clips::{Clip, ClipSettings};
use crate::cursor::CursorLog;
use crate::cuts::CutSettings;
use crate::error::{Error, Result};
use crate::pipeline::{self, Event, Options, Output, clip_path, part_path};
use crate::preset::{Platform, Reframe};
use crate::edit::Edit;
use crate::style::Style;
use crate::zoom::ZoomSettings;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReframeMode {
    /// Follow the cursor log, zooming in on clicks and typing.
    Auto,
    /// The screen (or a fixed zoomed part of it) over a blurred background.
    Fit,
    /// A full-height slice of the screen.
    Crop,
}

/// Everything a user can choose for a job. Serde names match the CLI flags
/// (snake_case); missing fields take the defaults.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct JobSpec {
    pub presets: Vec<Platform>,
    /// Default: next to the recording.
    pub out_dir: Option<PathBuf>,
    /// Default: auto when a cursor log exists, else fit.
    pub reframe: Option<ReframeMode>,
    /// Auto: how far to zoom in (default 1.8). Fit: fixed zoom (default 1).
    pub zoom: Option<f32>,
    /// Auto: width / height of the screen window in the vertical video.
    pub window_aspect: f64,
    pub cursor: Option<PathBuf>,
    pub cursor_offset: f64,
    /// Auto: zoom out after this many seconds without a click or key press.
    pub zoom_out_after: f64,
    pub focus_x: f32,
    pub focus_y: f32,
    pub cut_silence: bool,
    pub min_pause: f64,
    pub silence_db: f64,
    pub captions: bool,
    pub caption_prompt: Option<String>,
    pub whisper_model: Option<PathBuf>,
    pub split: bool,
    pub part_max: f64,
    pub chapters: bool,
    pub chapter_min: f64,
    /// Export the best moments as vertical clips (`<name>.tiktok.clipN.mp4`).
    pub clips: bool,
    /// At most this many clips picked by Claude (marked moments come on top).
    pub clip_count: usize,
    pub clip_min: f64,
    pub clip_max: f64,
    /// A moment marked with the clip hotkey: this many seconds before the press.
    pub clip_replay: f64,
    pub sharpen: f32,
    pub clean_audio: bool,
    /// Noise suppression; `None`: standard when `clean_audio`, else off.
    pub noise: Option<crate::audio::Noise>,
    /// Remove speaker echo from the microphone (Scaler recordings with the system sound apart).
    pub echo_cancel: bool,
    pub audio_track: usize,
    /// System sound volume under the voice (0-1), for recordings that keep it apart.
    pub system_volume: f64,
    pub discord_mb: f64,
    pub cpu: bool,
    /// Overwrite outputs that already exist.
    pub force: bool,
    /// Backdrop, padding, corners, shadow, click rings; whether YouTube and Discord get them too.
    #[serde(default)]
    pub style: Style,
    /// Zooms and cuts from the editor. `None`: whatever is saved next to the recording.
    #[serde(default)]
    pub edit: Option<Edit>,
}

impl Default for JobSpec {
    fn default() -> Self {
        JobSpec {
            presets: vec![Platform::TikTok],
            out_dir: None,
            reframe: None,
            zoom: None,
            window_aspect: 1.0,
            cursor: None,
            cursor_offset: 0.0,
            zoom_out_after: crate::zoom::ZOOM_OUT_AFTER_S,
            focus_x: 0.5,
            focus_y: 0.5,
            cut_silence: false,
            min_pause: 1.2,
            silence_db: -38.0,
            captions: false,
            caption_prompt: None,
            whisper_model: None,
            split: false,
            part_max: 180.0,
            chapters: false,
            chapter_min: 60.0,
            clips: false,
            clip_count: ClipSettings::default().count,
            clip_min: ClipSettings::default().min_s,
            clip_max: ClipSettings::default().max_s,
            clip_replay: ClipSettings::default().replay_s,
            sharpen: 0.4,
            clean_audio: true,
            noise: None,
            echo_cancel: true,
            audio_track: 0,
            system_volume: 0.5,
            discord_mb: 10.0,
            cpu: false,
            force: false,
            style: Style::default(),
            edit: None,
        }
    }
}

impl JobSpec {
    /// Requested presets, without duplicates, in the given order.
    pub fn platforms(&self) -> Vec<Platform> {
        let mut out: Vec<Platform> = Vec::new();
        for &p in &self.presets {
            if !out.contains(&p) {
                out.push(p);
            }
        }
        out
    }

    pub fn reframe_mode(&self, input: &Path) -> ReframeMode {
        let edited_zooms = self.edit(input).is_some_and(|e| e.zooms.is_some());
        let has_cursor = self.cursor.is_some() || CursorLog::find_for(input).is_some() || edited_zooms;
        self.reframe.unwrap_or(if has_cursor { ReframeMode::Auto } else { ReframeMode::Fit })
    }

    pub fn options(&self, input: &Path) -> Options {
        let reframe = match self.reframe_mode(input) {
            ReframeMode::Auto => Reframe::Auto,
            ReframeMode::Fit => Reframe::Fit { zoom: self.zoom.unwrap_or(1.0), focus_x: self.focus_x, focus_y: self.focus_y },
            ReframeMode::Crop => Reframe::Crop { focus_x: self.focus_x },
        };
        Options {
            reframe,
            zoom: ZoomSettings {
                window_aspect: self.window_aspect,
                zoom_in: self.zoom.map(f64::from).unwrap_or(ZoomSettings::default().zoom_in),
                offset_s: self.cursor_offset,
                ..ZoomSettings::default()
            }
            .zoom_out_after(self.zoom_out_after),
            cursor_log: self.cursor.clone(),
            sharpen: self.sharpen,
            noise: self.noise.unwrap_or(if self.clean_audio { crate::audio::Noise::Standard } else { crate::audio::Noise::Off }),
            echo_cancel: self.echo_cancel,
            audio_track: self.audio_track,
            system_volume: self.system_volume.clamp(0.0, 1.0),
            discord_target_mb: self.discord_mb,
            force_cpu: self.cpu,
            cut_silence: self.cut_silence,
            cut: CutSettings { silence_db: self.silence_db, min_pause_s: self.min_pause, ..CutSettings::default() },
            captions: self.captions,
            caption_prompt: self.caption_prompt.clone().filter(|p| !p.trim().is_empty()),
            whisper_model: self.whisper_model.clone(),
            split: self.split,
            part_max_s: self.part_max,
            chapters: self.chapters,
            chapter_min_s: self.chapter_min,
            clips: self.clips,
            clip: ClipSettings { count: self.clip_count, min_s: self.clip_min, max_s: self.clip_max, replay_s: self.clip_replay },
            style: self.style.clone(),
            edit: self.edit(input).unwrap_or_default(),
        }
    }

    /// The editor's changes for `input`: sent with the job, or saved next to the recording.
    pub fn edit(&self, input: &Path) -> Option<Edit> {
        self.edit.clone().or_else(|| Edit::load_for(input))
    }

    pub fn out_dir(&self, input: &Path) -> PathBuf {
        match &self.out_dir {
            Some(d) => d.clone(),
            None => input.parent().map(Path::to_path_buf).unwrap_or_default(),
        }
    }

    pub fn output_path(&self, input: &Path, p: Platform) -> Result<PathBuf> {
        Ok(self.out_dir(input).join(format!("{}.{}.mp4", stem(input)?, p.name())))
    }

    /// The file whose presence means this preset was already made.
    fn done_marker(&self, out: &Path, p: Platform) -> PathBuf {
        if self.split && p != Platform::YouTube && !out.exists() { part_path(out, 1) } else { out.to_path_buf() }
    }

    /// Every requested preset of `input` already exists (and `force` is off).
    pub fn is_done(&self, input: &Path) -> bool {
        !self.force && self.platforms().into_iter().all(|p| self.output_path(input, p).is_ok_and(|out| self.done_marker(&out, p).exists()))
    }
}

fn stem(input: &Path) -> Result<String> {
    input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .ok_or_else(|| Error::Invalid(format!("{} has no file name", input.display())))
}

/// What to do when outputs already exist (and `force` is off).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Existing {
    /// Refuse, so nothing is overwritten by surprise.
    Refuse,
    /// Make only the outputs that are missing.
    Skip,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Failure {
    pub platform: Platform,
    pub error: String,
}

/// The result of one recording.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub input: PathBuf,
    pub summary: pipeline::Summary,
    pub outputs: Vec<Output>,
    pub failed: Vec<Failure>,
    pub captions_file: Option<PathBuf>,
    pub chapters_file: Option<PathBuf>,
    /// Ready to paste into the YouTube description.
    pub chapters: Option<String>,
    /// The clips, with times in the full-length exports; `clip_output` has their files, in the same order.
    #[serde(default)]
    pub clips: Vec<Clip>,
    #[serde(default)]
    pub clip_output: Option<Output>,
}

#[derive(Debug)]
pub enum Outcome {
    Done(Report),
    /// Every output already existed.
    Skipped,
}

/// Process one recording. `output` overrides the path (only with a single preset).
/// A preset that fails is reported in `Report::failed` and the others still run;
/// a cancel stops everything and removes the half-written file.
pub fn run(input: &Path, spec: &JobSpec, output: Option<&Path>, existing: Existing, on_event: &mut dyn FnMut(Event)) -> Result<Outcome> {
    let all = spec.platforms();
    if all.is_empty() && !spec.clips {
        return Err(Error::Invalid("choose at least one preset, or clips".into()));
    }
    if output.is_some() && all.len() > 1 {
        return Err(Error::Invalid("an explicit output path works with one preset; use an output folder for several".into()));
    }
    let mut opts = spec.options(input);

    // Decide every output path up front so minutes of work never end in a refusal to write.
    let mut jobs: Vec<(Platform, PathBuf)> = all
        .iter()
        .map(|&p| Ok((p, output.map_or_else(|| spec.output_path(input, p), |o| Ok(o.to_path_buf()))?)))
        .collect::<Result<_>>()?;
    // Clips are vertical: `x.tiktok.clip1.mp4`, `x.tiktok.clip2.mp4`, ...
    let clip_base = output.map_or_else(|| spec.output_path(input, Platform::TikTok), |o| Ok(o.to_path_buf()))?;
    if !spec.force {
        let exists = |(p, out): &(Platform, PathBuf)| spec.done_marker(out, *p).exists();
        let clips_exist = spec.clips && clip_path(&clip_base, 1).exists();
        match existing {
            Existing::Refuse => {
                if let Some((p, out)) = jobs.iter().find(|j| exists(j)) {
                    return Err(Error::Invalid(format!("{} already exists (overwrite it with force)", spec.done_marker(out, *p).display())));
                }
                if clips_exist {
                    return Err(Error::Invalid(format!("{} already exists (overwrite it with force)", clip_path(&clip_base, 1).display())));
                }
            }
            Existing::Skip => {
                jobs.retain(|j| !exists(j));
                if clips_exist {
                    opts.clips = false;
                }
                if jobs.is_empty() && !opts.clips {
                    return Ok(Outcome::Skipped);
                }
            }
        }
    }
    if let Some(dir) = &spec.out_dir {
        std::fs::create_dir_all(dir)?;
    }

    let prep = pipeline::prepare(input, &opts, false, on_event)?;
    cancel::check()?;
    let summary = prep.summary(&opts);
    on_event(Event::Prepared(summary.clone()));

    let base = match output {
        Some(o) => o.with_extension(""),
        None => spec.out_dir(input).join(stem(input)?),
    };
    let mut report = Report {
        input: input.to_path_buf(),
        summary,
        outputs: Vec::new(),
        failed: Vec::new(),
        captions_file: None,
        chapters_file: None,
        chapters: prep.chapters_text(),
        clips: Vec::new(),
        clip_output: None,
    };
    // With clips alone the transcript is only for picking them.
    if opts.captions && let Some(srt) = prep.srt() {
        let path = base.with_extension("srt");
        std::fs::write(&path, srt)?;
        report.captions_file = Some(path);
    }
    if let Some(ch) = &report.chapters {
        let path = PathBuf::from(format!("{}.chapters.txt", base.display()));
        std::fs::write(&path, ch)?;
        report.chapters_file = Some(path);
    }

    for (p, out) in &jobs {
        cancel::check()?;
        if spec.split {
            remove_outputs(out); // parts left by an earlier run with more parts
        }
        match pipeline::encode(out, *p, &opts, &prep, on_event) {
            Ok(o) => report.outputs.push(o),
            Err(e) => {
                remove_outputs(out);
                if matches!(e, Error::Cancelled) {
                    return Err(e);
                }
                report.failed.push(Failure { platform: *p, error: e.to_string() });
            }
        }
    }

    if !prep.clips.is_empty() {
        cancel::check()?;
        remove_clips(&clip_base); // clips left by an earlier run with more clips
        report.clips = prep.clips.clone();
        let prep = prep.into_clips();
        match pipeline::encode(&clip_base, Platform::TikTok, &opts, &prep, on_event) {
            Ok(o) => report.clip_output = Some(o),
            Err(e) => {
                remove_clips(&clip_base);
                if matches!(e, Error::Cancelled) {
                    return Err(e);
                }
                report.failed.push(Failure { platform: Platform::TikTok, error: format!("clips: {e}") });
            }
        }
    }
    Ok(Outcome::Done(report))
}

/// Remove `out` and its `.partN` files.
fn remove_outputs(out: &Path) {
    let _ = std::fs::remove_file(out);
    let mut k = 1;
    while std::fs::remove_file(part_path(out, k)).is_ok() {
        k += 1;
    }
}

/// Remove the `.clipN` files of `out`.
fn remove_clips(out: &Path) {
    let mut k = 1;
    while std::fs::remove_file(clip_path(out, k)).is_ok() {
        k += 1;
    }
}

// ---- folders -------------------------------------------------------------------

pub const VIDEO_EXTS: [&str; 5] = ["mkv", "mp4", "mov", "flv", "ts"];

pub fn is_video(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| VIDEO_EXTS.iter().any(|v| v.eq_ignore_ascii_case(e)))
}

/// Our own exports (`x.tiktok.mp4`, `x.discord.part2.mp4`) must never be re-processed.
pub fn is_our_output(p: &Path) -> bool {
    let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else { return false };
    let numbered = |label: &str| match stem.rsplit_once(label) {
        Some((head, n)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => Some(head),
        _ => None,
    };
    let stem = numbered(".part").or_else(|| numbered(".clip")).unwrap_or(stem);
    [Platform::TikTok, Platform::YouTube, Platform::Discord].iter().any(|p| stem.ends_with(&format!(".{}", p.name())))
}

/// Recordings among `inputs` (files, or folders scanned non-recursively).
pub fn scan(inputs: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for i in inputs {
        if i.is_dir() {
            let mut files: Vec<PathBuf> = std::fs::read_dir(i)?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file() && is_video(p) && !is_our_output(p)).collect();
            files.sort();
            found.extend(files);
        } else if i.is_file() {
            found.push(i.clone());
        } else {
            return Err(Error::Invalid(format!("not found: {}", i.display())));
        }
    }
    // OBS can remux rec.mkv to rec.mp4: same recording, same outputs. Keep the first.
    let mut seen = HashSet::new();
    found.retain(|p| seen.insert(p.with_extension("")));
    Ok(found)
}

/// Tells when OBS has finished writing a file: its size stopped changing between
/// two checks and it can be opened for writing (OBS holds it open while recording).
#[derive(Debug, Default)]
pub struct Settle(HashMap<PathBuf, u64>);

impl Settle {
    pub fn is_finished(&mut self, p: &Path) -> bool {
        let Ok(size) = std::fs::metadata(p).map(|m| m.len()) else { return false };
        let stable = self.0.insert(p.to_path_buf(), size) == Some(size) && size > 0;
        stable && std::fs::OpenOptions::new().append(true).open(p).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_our_outputs() {
        for p in ["a.tiktok.mp4", "a b.youtube.mp4", "x.discord.part12.mp4", "x.tiktok.part1.mp4", "x.tiktok.clip3.mp4"] {
            assert!(is_our_output(Path::new(p)), "{p}");
        }
        for p in ["2026-12-06 10-00-00.mkv", "my.part1.mp4", "my.clip2.mkv", "tiktok.mp4", "a.tiktok.partx.mp4"] {
            assert!(!is_our_output(Path::new(p)), "{p}");
        }
    }

    #[test]
    fn video_extensions() {
        assert!(is_video(Path::new("a.MKV")) && is_video(Path::new("a.mp4")));
        assert!(!is_video(Path::new("a.cursor.json")) && !is_video(Path::new("a.srt")));
    }

    #[test]
    fn spec_json_fills_defaults() {
        let s: JobSpec = serde_json::from_str(r#"{"presets":["tiktok","youtube","tiktok"],"captions":true,"reframe":"crop"}"#).unwrap();
        assert_eq!(s.platforms(), vec![Platform::TikTok, Platform::YouTube]);
        assert!(s.captions && s.clean_audio && s.part_max == 180.0);
        assert_eq!(s.reframe, Some(ReframeMode::Crop));
        let o = s.options(Path::new("rec.mkv"));
        assert!(matches!(o.reframe, Reframe::Crop { .. }));
        o.validate().unwrap();
    }

    #[test]
    fn outputs_go_next_to_the_input_or_out_dir() {
        let mut s = JobSpec::default();
        let p = s.output_path(Path::new("D:/rec/a b.mkv"), Platform::Discord).unwrap();
        assert!(p.ends_with("a b.discord.mp4") && p.starts_with("D:/rec"));
        s.out_dir = Some("E:/out".into());
        assert!(s.output_path(Path::new("D:/rec/a.mkv"), Platform::TikTok).unwrap().starts_with("E:/out"));
    }
}

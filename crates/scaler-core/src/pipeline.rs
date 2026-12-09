//! The end-to-end job: `prepare` once (probe, encoder, dead-air, loudness, captions),
//! then `encode` per platform.
//!
//! Front-ends (CLI, server, Tauri) pass an `on_event` callback to receive stages and progress.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::audio::{self, AudioLevel};
use crate::captions::{self, AssStyle, Grouping, Line, Word};
use crate::clips::{self, Clip, ClipSettings};
use crate::cursor::CursorLog;
use crate::cuts::{self, Analysis, CutPlan, CutSettings, Span};
use crate::encoder::{self, Encoder};
use crate::error::{Error, Result};
use crate::ffmpeg::{self, WorkDir};
use crate::filters::{self, Look};
use crate::parts::{self, Boundary, Chapter};
use crate::preset::{self, Platform, Reframe};
use crate::probe::{self, MediaInfo};
use crate::render::{self, Layout, RenderJob};
use crate::edit::Edit;
use crate::pointer::{self, CursorMark};
use crate::style::{CursorSize, Style, ZoomLook};
use crate::voice;
use crate::zoom::{self, CameraRect, ZoomSettings};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Options {
    pub reframe: Reframe,
    /// Used when `reframe` is `Auto`.
    pub zoom: ZoomSettings,
    /// Backdrop, padding, corners, shadow, click rings (see style.rs).
    #[serde(default)]
    pub style: Style,
    /// Zooms and cuts from the editor (see edit.rs).
    #[serde(default)]
    pub edit: Edit,
    /// Cursor log for `Auto`; default `<input stem>.cursor.json` next to the video.
    pub cursor_log: Option<PathBuf>,
    /// Unsharp strength after scaling (0 = off, 0.4 = subtle, 1.0 = strong).
    pub sharpen: f32,
    /// Noise suppression on the voice before loudness normalisation.
    #[serde(default)]
    pub noise: audio::Noise,
    /// Scaler recordings: remove the system sound the microphone picked up from the speakers.
    #[serde(default)]
    pub echo_cancel: bool,
    /// Which audio track to use (OBS can put the mic on its own track).
    pub audio_track: usize,
    /// Scaler recordings with the microphone and system sound on tracks of their own: how
    /// loud the system sound (app sounds, music, videos) is under the voice, 0 to 1.
    #[serde(default = "default_system_volume")]
    pub system_volume: f64,
    /// Discord upload limit in MiB (10 free, 50 / 500 with Nitro tiers).
    pub discord_target_mb: f64,
    pub force_cpu: bool,
    /// Shorten pauses where the audio is silent and the screen is frozen.
    pub cut_silence: bool,
    pub cut: CutSettings,
    /// Transcribe and burn captions into TikTok and Discord exports (YouTube gets an .srt).
    pub captions: bool,
    /// Words whisper should expect, e.g. "Rust, Cargo, Kubernetes".
    pub caption_prompt: Option<String>,
    pub whisper_model: Option<PathBuf>,
    /// Split TikTok and Discord exports into parts no longer than `part_max_s`,
    /// cut at natural breaks. YouTube is never split (it gets chapters instead).
    pub split: bool,
    pub part_max_s: f64,
    /// Draft YouTube chapters from clear breaks, titled from the captions.
    pub chapters: bool,
    pub chapter_min_s: f64,
    /// Export the best moments as short vertical clips: Claude's picks from the
    /// transcript (with an API key) and the moments marked with the clip hotkey.
    #[serde(default)]
    pub clips: bool,
    #[serde(default)]
    pub clip: ClipSettings,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            reframe: Reframe::default(),
            zoom: ZoomSettings::default(),
            style: Style::default(),
            edit: Edit::default(),
            cursor_log: None,
            sharpen: 0.4,
            noise: audio::Noise::Standard,
            echo_cancel: true,
            audio_track: 0,
            system_volume: default_system_volume(),
            discord_target_mb: 10.0,
            force_cpu: false,
            cut_silence: false,
            cut: CutSettings::default(),
            captions: false,
            caption_prompt: None,
            whisper_model: None,
            split: false,
            part_max_s: 180.0,
            chapters: false,
            chapter_min_s: 60.0,
            clips: false,
            clip: ClipSettings::default(),
        }
    }
}

impl Options {
    pub fn validate(&self) -> Result<()> {
        self.reframe.validate()?;
        self.style.validate()?;
        let bad = |m: String| Err(Error::Invalid(m));
        if !(0.0..=1.5).contains(&self.sharpen) {
            return bad(format!("sharpen must be between 0 and 1.5, got {}", self.sharpen));
        }
        if self.discord_target_mb <= 0.0 {
            return bad("discord-mb must be positive".into());
        }
        // The app sends the shapes rounded to 4 decimals (16:9 is 1.7778, a hair over 16/9).
        if !(9.0 / 16.0 - 1e-3..=16.0 / 9.0 + 1e-3).contains(&self.zoom.window_aspect) {
            return bad("the zoom window must be between 9:16 and 16:9".into());
        }
        if !(1.0..=4.0).contains(&self.zoom.zoom_in) {
            return bad(format!("zoom must be between 1 and 4, got {}", self.zoom.zoom_in));
        }
        if self.cut.min_pause_s < 0.3 || self.cut.keep_pad_s < 0.0 || self.cut.keep_pad_s * 2.0 >= self.cut.min_pause_s {
            return bad("min pause must be at least 0.3 s and more than twice the kept padding".into());
        }
        if self.part_max_s < 30.0 {
            return bad("parts must be allowed at least 30 s".into());
        }
        if self.chapter_min_s < 10.0 {
            return bad("YouTube chapters must be at least 10 s long".into());
        }
        if self.clips {
            self.clip.validate()?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Stage {
    Probe,
    DetectEncoder,
    FindCuts,
    CleanVoice,
    MeasureAudio,
    PrepareSpeech,
    Transcribe,
    PickClips,
    Encode(Platform),
    EncodeClips,
}

impl Stage {
    pub fn label(&self) -> String {
        match self {
            Stage::Probe => "Reading video".into(),
            Stage::DetectEncoder => "Checking GPU encoder".into(),
            Stage::FindCuts => "Finding pauses and scene changes".into(),
            Stage::CleanVoice => "Cleaning the voice".into(),
            Stage::MeasureAudio => "Measuring audio loudness".into(),
            Stage::PrepareSpeech => "Preparing speech".into(),
            Stage::Transcribe => "Transcribing captions".into(),
            Stage::PickClips => "Picking the best moments".into(),
            Stage::Encode(p) => format!("Encoding {p}"),
            Stage::EncodeClips => "Encoding clips".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub enum Event {
    StageStarted(Stage),
    /// Fraction (0..=1) of the current stage.
    Progress(f64),
    StageFinished(Stage),
    Info(String),
    Warning(String),
    /// Preparation is done; encoding starts next.
    Prepared(Summary),
}

/// What `prepare` found, for front-ends to show before encoding starts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Summary {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration_s: f64,
    /// After dead-air cuts.
    pub output_duration_s: f64,
    pub encoder: String,
    pub reframe: String,
    pub parts: usize,
    pub chapters: usize,
    pub captions: bool,
    #[serde(default)]
    pub clips: usize,
}

/// Everything learned about the input that every preset shares.
#[derive(Debug)]
pub struct Prepared {
    pub input: PathBuf,
    pub info: MediaInfo,
    pub encoder: Encoder,
    pub voice: audio::Voice,
    pub cleanup: audio::Cleanup,
    pub audio: AudioLevel,
    pub cuts: CutPlan,
    pub cursor: Option<CursorLog>,
    pub captions: Option<Vec<Line>>,
    pub analysis: Option<Analysis>,
    /// Output times at which TikTok/Discord exports are split (empty: one file).
    pub split: Vec<f64>,
    pub chapters: Vec<Chapter>,
    /// The moments to export as clips (sorted, apart).
    pub clips: Vec<Clip>,
    /// Set by `into_clips`: the timeline is the clips back to back, `split` between them.
    pub clip_mode: bool,
    pub workdir: WorkDir,
}

impl Prepared {
    pub fn output_duration(&self) -> f64 {
        self.cuts.output_duration()
    }

    pub fn srt(&self) -> Option<String> {
        self.captions.as_deref().map(captions::to_srt)
    }

    /// The parts a split export will have, on the output timeline.
    pub fn parts(&self) -> Vec<Span> {
        let mut edges = vec![0.0];
        edges.extend(&self.split);
        edges.push(self.output_duration());
        edges.windows(2).map(|w| Span { start: w[0], end: w[1] }).collect()
    }

    pub fn chapters_text(&self) -> Option<String> {
        (!self.chapters.is_empty()).then(|| parts::youtube_description(&self.chapters))
    }

    pub fn summary(&self, opts: &Options) -> Summary {
        Summary {
            width: self.info.width,
            height: self.info.height,
            fps: self.info.fps,
            duration_s: self.info.duration_s,
            output_duration_s: self.output_duration(),
            encoder: self.encoder.name().into(),
            reframe: match opts.reframe {
                Reframe::Auto => "auto-zoom",
                Reframe::Fit { .. } => "fit",
                Reframe::Crop { .. } => "crop",
            }
            .into(),
            parts: self.split.len() + 1,
            chapters: self.chapters.len(),
            captions: opts.captions && self.captions.is_some(),
            clips: self.clips.len(),
        }
    }

    /// The same recording cut down to its clips, back to back: one encode makes every
    /// clip, and the segment muxer writes each to a file of its own (as with parts).
    /// Captions move with the clips; chapters go.
    pub fn into_clips(mut self) -> Prepared {
        let old = self.cuts.clone();
        let spans: Vec<Span> = self.clips.iter().map(|c| Span { start: old.to_source(c.start), end: old.to_source(c.end) }).collect();
        let mut outside = Vec::new();
        let mut at = 0.0;
        for s in &spans {
            if s.start > at {
                outside.push(Span { start: at, end: s.start });
            }
            at = f64::max(at, s.end);
        }
        if at < old.source_duration {
            outside.push(Span { start: at, end: old.source_duration });
        }
        let cuts = old.without(&outside);
        let starts: Vec<f64> = spans.iter().map(|s| cuts.from_source(s.start)).collect();
        self.split = starts.iter().skip(1).copied().collect();
        // Each clip's captions on their own, so no caption runs over into the next clip.
        self.captions = self.captions.take().map(|lines| {
            let words: Vec<&Word> = lines.iter().flat_map(|l| l.words.iter()).collect();
            let mut out = Vec::new();
            for s in &spans {
                let inside: Vec<Word> = words
                    .iter()
                    .filter_map(|w| {
                        let (a, b) = (old.to_source(w.start), old.to_source(w.end));
                        let mid = (a + b) / 2.0;
                        (mid >= s.start && mid < s.end).then(|| {
                            let start = cuts.from_source(a.max(s.start));
                            Word { start, end: cuts.from_source(b.min(s.end)).max(start), text: w.text.clone() }
                        })
                    })
                    .collect();
                out.extend(captions::group(&inside, Grouping::default()));
            }
            out
        });
        let ends: Vec<f64> = starts.iter().skip(1).copied().chain([cuts.output_duration()]).collect();
        for ((c, &start), &end) in self.clips.iter_mut().zip(&starts).zip(&ends) {
            (c.start, c.end) = (start, end);
        }
        self.cuts = cuts;
        self.chapters.clear();
        self.clip_mode = true;
        self
    }
}

/// `x.tiktok.mp4` -> `x.tiktok.part2.mp4`.
pub fn part_path(output: &Path, k: usize) -> PathBuf {
    segment_path(output, "part", k)
}

/// `x.tiktok.mp4` -> `x.tiktok.clip2.mp4`.
pub fn clip_path(output: &Path, k: usize) -> PathBuf {
    segment_path(output, "clip", k)
}

fn segment_path(output: &Path, label: &str, k: usize) -> PathBuf {
    let stem = output.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    output.with_file_name(format!("{stem}.{label}{k}.mp4"))
}

fn segment_label(prep: &Prepared) -> &'static str {
    if prep.clip_mode { "clip" } else { "part" }
}

fn segmented(platform: Platform, opts: &Options, prep: &Prepared) -> bool {
    (prep.clip_mode || (opts.split && platform != Platform::YouTube)) && !prep.split.is_empty()
}

fn chapters_meta_path(prep: &Prepared) -> PathBuf {
    prep.workdir.path().join("chapters.ffmeta")
}

fn embeds_chapters(platform: Platform, prep: &Prepared) -> bool {
    platform == Platform::YouTube && !prep.chapters.is_empty()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Output {
    pub platform: Platform,
    /// One file, or one per part when split.
    pub files: Vec<OutputFile>,
    pub elapsed: Duration,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputFile {
    pub path: PathBuf,
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
    pub duration_s: f64,
}

/// Probe the input, pick an encoder, and (unless `dry_run`) find dead air, measure
/// loudness and transcribe captions.
pub fn prepare(input: &Path, opts: &Options, dry_run: bool, on_event: &mut dyn FnMut(Event)) -> Result<Prepared> {
    opts.validate()?;
    let input = std::path::absolute(input)?;

    on_event(Event::StageStarted(Stage::Probe));
    let info = probe::probe(&input)?;
    on_event(Event::StageFinished(Stage::Probe));

    if info.has_audio() && opts.audio_track >= info.audio_tracks {
        return Err(Error::Invalid(format!(
            "audio track {} requested, but the file has {} (tracks count from 0)",
            opts.audio_track, info.audio_tracks
        )));
    }

    let voice = audio::Voice::detect(&info, opts.audio_track);
    if let audio::Voice::Split { .. } = voice {
        on_event(Event::Info("microphone and system sound are on tracks of their own: cleaning only the microphone".into()));
    }

    let cursor = if opts.reframe == Reframe::Auto {
        Some(load_cursor(&input, opts, &info, on_event)?)
    } else {
        // Fit and crop need no log, unless the recording's cursor is drawn from it.
        opts.cursor_log.clone().or_else(|| CursorLog::find_for(&input)).and_then(|p| CursorLog::load(&p).ok()).filter(|l| l.drawn)
    };

    let encoder = if opts.force_cpu {
        Encoder::X264
    } else {
        on_event(Event::StageStarted(Stage::DetectEncoder));
        let e = encoder::detect();
        if e == Encoder::X264 {
            on_event(Event::Warning("NVENC is unavailable; using the CPU encoder (slower)".into()));
        }
        on_event(Event::StageFinished(Stage::DetectEncoder));
        e
    };

    let workdir = WorkDir::new()?;

    // One decoding pass serves dead-air cuts, split points and chapters.
    let analysis = if (opts.cut_silence || opts.split || opts.chapters || opts.clips) && !dry_run {
        on_event(Event::StageStarted(Stage::FindCuts));
        let track = info.has_audio().then_some(voice.speech_track());
        let a = cuts::analyze(&input, track, info.duration_s, &opts.cut, &mut |f| on_event(Event::Progress(f)))?;
        on_event(Event::StageFinished(Stage::FindCuts));
        Some(a)
    } else {
        None
    };
    let cuts = match &analysis {
        Some(a) if opts.cut_silence && info.has_audio() => {
            let plan = a.cut_plan(info.duration_s, &opts.cut);
            on_event(Event::Info(format!("dead air: {} pauses shortened, {:.1} s removed", plan.cut_count(), plan.removed())));
            plan
        }
        Some(_) if opts.cut_silence => {
            on_event(Event::Warning("no audio track, so no pauses to cut".into()));
            CutPlan::none(info.duration_s)
        }
        _ => CutPlan::none(info.duration_s),
    };
    // Parts cut out in the editor.
    let manual = opts.edit.merged_cuts(info.duration_s);
    let cuts = if manual.is_empty() {
        cuts
    } else {
        let plan = cuts.without(&manual);
        on_event(Event::Info(format!("editor: {} part(s) cut, {:.1} s left", manual.len(), plan.output_duration())));
        plan
    };

    let mut cleanup = audio::Cleanup { noise: opts.noise, ..audio::Cleanup::default() };
    if info.has_audio() && !dry_run {
        cleanup.voice_file = clean_voice(&input, opts, &info, voice, &workdir, on_event);
    }
    let audio = if !info.has_audio() || dry_run {
        AudioLevel::Unknown
    } else {
        on_event(Event::StageStarted(Stage::MeasureAudio));
        if opts.noise != audio::Noise::Off {
            match audio::detect_hum(&input, voice.speech_track()) {
                Ok(Some(hz)) => {
                    on_event(Event::Info(format!("mains hum at {hz:.0} Hz: filtering it out")));
                    cleanup.hum_hz = Some(hz);
                }
                Ok(None) => {}
                Err(e) => on_event(Event::Warning(format!("could not check for hum: {e}"))),
            }
        }
        let source = audio::source_graph(0, voice, &cleanup, opts.system_volume, "[src]");
        let level = audio::measure(&input, &source, Some(workdir.path()), info.duration_s, &mut |f| on_event(Event::Progress(f)))?;
        if level == AudioLevel::Silent {
            on_event(Event::Warning(format!("audio track {} is silent; skipping loudness normalisation", opts.audio_track)));
        }
        on_event(Event::StageFinished(Stage::MeasureAudio));
        level
    };

    // Clips need the transcript too (it is burned in only with `captions`).
    let captions = if (opts.captions || opts.clips) && !dry_run {
        if info.has_audio() {
            Some(transcribe(&input, opts, &cuts, voice, &cleanup, &workdir, on_event)?)
        } else {
            on_event(Event::Warning(if opts.captions { "no audio track, so no captions" } else { "no audio track to pick clips from" }.into()));
            None
        }
    } else {
        None
    };

    let duration = cuts.output_duration();
    let cands = if opts.split || opts.chapters || opts.clips { parts::candidates(captions.as_deref(), analysis.as_ref(), &cuts) } else { Vec::new() };
    if std::env::var_os("SCALER_DEBUG").is_some() {
        let list: Vec<String> = cands.iter().filter(|b| b.strength >= 0.8).map(|b| format!("{}={:.2}", parts::timestamp(b.t), b.strength)).collect();
        on_event(Event::Info(format!("boundaries (strength >= 0.8): {}", list.join(" "))));
        if let Some(a) = &analysis {
            on_event(Event::Info(format!("scene changes: {:?}", a.scenes)));
        }
    }
    let split = if opts.split { parts::split_points(duration, opts.part_max_s, &cands) } else { Vec::new() };
    if opts.split {
        if split.is_empty() {
            on_event(Event::Info(format!("{} long: short enough, not split", parts::timestamp(duration))));
        } else {
            let at: Vec<String> = split.iter().map(|&t| parts::timestamp(t)).collect();
            on_event(Event::Info(format!("split into {} parts at {}", split.len() + 1, at.join(", "))));
        }
    }
    let chapters = if opts.chapters && !dry_run {
        let ch = parts::chapters(duration, &cands, captions.as_deref(), opts.chapter_min_s);
        if ch.is_empty() {
            on_event(Event::Warning("not enough clear breaks for YouTube chapters (it needs at least 3)".into()));
        } else if captions.is_none() {
            on_event(Event::Info(format!("{} chapters (add --captions for real titles)", ch.len())));
        } else {
            on_event(Event::Info(format!("{} chapters drafted", ch.len())));
        }
        ch
    } else {
        Vec::new()
    };

    let clips = if opts.clips && !dry_run { find_clips(&input, opts, captions.as_deref(), &cands, &cuts, on_event) } else { Vec::new() };

    Ok(Prepared { input, info, encoder, voice, cleanup, audio, cuts, cursor, captions, analysis, split, chapters, clips, clip_mode: false, workdir })
}

/// The moments worth a clip: those marked with the clip hotkey while recording, and
/// Claude's picks from the transcript. Never fails the job: problems become warnings.
fn find_clips(input: &Path, opts: &Options, lines: Option<&[Line]>, cands: &[Boundary], cuts: &CutPlan, on_event: &mut dyn FnMut(Event)) -> Vec<Clip> {
    let duration = cuts.output_duration();
    let marks: Vec<f64> = opts
        .cursor_log
        .clone()
        .or_else(|| CursorLog::find_for(input))
        .and_then(|p| CursorLog::load(&p).ok())
        .map(|log| log.marks.iter().map(|&ms| cuts.from_source(ms as f64 / 1000.0)).collect())
        .unwrap_or_default();
    let marked = clips::from_marks(&marks, lines, cands, duration, &opts.clip);
    if !marked.is_empty() {
        on_event(Event::Info(format!("{} moment(s) marked with the clip hotkey", marked.len())));
    }
    let ai = match (lines, clips::api_key()) {
        _ if opts.clip.count == 0 => Vec::new(),
        (None, _) => Vec::new(),
        (Some(_), None) => {
            on_event(Event::Warning(
                "no Claude API key, so no clips were picked (add one under System, or set ANTHROPIC_API_KEY); only marked moments are clipped".into(),
            ));
            Vec::new()
        }
        (Some(lines), Some(key)) => {
            let sents = clips::sentences(lines);
            if sents.len() < 3 {
                on_event(Event::Info("too little speech to pick clips from".into()));
                Vec::new()
            } else {
                on_event(Event::StageStarted(Stage::PickClips));
                on_event(Event::Info(format!("sending the transcript ({} sentences, words only) to {}", sents.len(), clips::MODEL)));
                let asked = clips::ask_claude(&key, &sents, &opts.clip, opts.caption_prompt.as_deref());
                on_event(Event::StageFinished(Stage::PickClips));
                match asked {
                    Ok(picks) => clips::place(&picks, &sents, cands, duration, &opts.clip),
                    Err(e) => {
                        on_event(Event::Warning(format!("could not pick clips: {e}")));
                        Vec::new()
                    }
                }
            }
        }
    };
    let all = clips::merge(marked, ai);
    if all.is_empty() {
        on_event(Event::Info("no clips: nothing stood out on its own".into()));
    } else {
        on_event(Event::Info(format!("{} clip(s):\n{}", all.len(), clips::describe(&all).trim_end())));
    }
    all
}

/// Echo cancellation and AI noise suppression, when chosen and possible: writes
/// `voice::VOICE_FILE` in the work folder. Returns whether it did; a failure falls back to
/// the plain track (with the standard filters), with a warning.
fn clean_voice(input: &Path, opts: &Options, info: &MediaInfo, voice: audio::Voice, workdir: &WorkDir, on_event: &mut dyn FnMut(Event)) -> bool {
    let (mic, system) = match voice {
        audio::Voice::Split { mic, system } => (mic, Some(system)),
        audio::Voice::Track { track } => (track, None),
    };
    let mut fx = voice::Fx { denoise: opts.noise == audio::Noise::Ai, echo_delay: None };
    if opts.echo_cancel && let Some(system) = system {
        match voice::echo_delay(input, mic, system) {
            Ok(Some(d)) => {
                on_event(Event::Info(format!("speaker echo on the microphone ({:.0} ms late): removing it", d as f64 * 1000.0 / voice::SR as f64)));
                fx.echo_delay = Some(d);
            }
            Ok(None) => on_event(Event::Info("no speaker echo on the microphone".into())),
            Err(e) => on_event(Event::Warning(format!("could not check for echo: {e}"))),
        }
    }
    if !fx.denoise && fx.echo_delay.is_none() {
        return false;
    }
    on_event(Event::StageStarted(Stage::CleanVoice));
    let out = workdir.path().join(voice::VOICE_FILE);
    let done = match voice::process(input, mic, system, fx, info.duration_s, &out, &mut |f| on_event(Event::Progress(f))) {
        Ok(()) => {
            if fx.denoise {
                on_event(Event::Info("AI noise suppression (DeepFilterNet) on the voice".into()));
            }
            true
        }
        Err(e) => {
            on_event(Event::Warning(format!("could not clean the voice ({e}); using the standard cleanup")));
            false
        }
    };
    on_event(Event::StageFinished(Stage::CleanVoice));
    done
}

fn load_cursor(input: &Path, opts: &Options, info: &MediaInfo, on_event: &mut dyn FnMut(Event)) -> Result<CursorLog> {
    let found = opts.cursor_log.clone().or_else(|| CursorLog::find_for(input));
    if found.is_none() && opts.edit.zooms.is_some() {
        // Zooms placed by hand need no cursor log (they hold where they were aimed).
        return Ok(CursorLog::new(crate::cursor::Rect { left: 0, top: 0, width: info.width, height: info.height }));
    }
    let path = match found {
        Some(p) => p,
        None => CursorLog::find_for(input).ok_or_else(|| {
            Error::Invalid(format!(
                "auto-zoom needs a cursor log ({}). Record with `scaler track` running, or use --reframe fit",
                CursorLog::sidecar_path(input).display()
            ))
        })?,
    };
    let log = CursorLog::load(&path)?;
    let (la, va) = (log.monitor.width as f64 / log.monitor.height as f64, info.width as f64 / info.height as f64);
    if (la / va - 1.0).abs() > 0.02 {
        on_event(Event::Warning(format!(
            "cursor log monitor is {}x{} but the video is {}x{}; the zoom may aim off. Was another monitor captured?",
            log.monitor.width, log.monitor.height, info.width, info.height
        )));
    }
    if log.duration_s() + 5.0 < info.duration_s * 0.5 {
        on_event(Event::Warning("the cursor log is much shorter than the video; is it from this recording?".into()));
    }
    on_event(Event::Info(format!("cursor log: {} ({} clicks)", path.display(), log.clicks.len())));
    Ok(log)
}

#[allow(clippy::too_many_arguments)]
fn transcribe(
    input: &Path,
    opts: &Options,
    cuts: &CutPlan,
    voice: audio::Voice,
    cleanup: &audio::Cleanup,
    workdir: &WorkDir,
    on_event: &mut dyn FnMut(Event),
) -> Result<Vec<Line>> {
    let whisper = captions::locate(opts.whisper_model.as_deref())?;

    on_event(Event::StageStarted(Stage::PrepareSpeech));
    // Only the voice: music and app sounds confuse speech recognition.
    let speech = audio::Voice::Track { track: voice.speech_track() };
    let graph = format!(
        "{};{};[asrc]aresample=16000[a]",
        audio::source_graph(0, speech, &cleanup.for_speech(), 0.0, "[sp]"),
        cuts.audio_graph("[sp]", "[asrc]"),
    );
    let script = workdir.script("speech.txt", &graph)?;
    let wav = workdir.path().join("speech.wav");
    let args: Vec<String> = vec![
        "-hide_banner".into(), "-nostats".into(), "-loglevel".into(), "error".into(), "-progress".into(), "pipe:1".into(), "-y".into(),
        "-i".into(), ffmpeg::path_arg(input)?,
        "-/filter_complex".into(), ffmpeg::path_arg(&script)?,
        "-map".into(), "[a]".into(), "-ac".into(), "1".into(), "-c:a".into(), "pcm_s16le".into(), ffmpeg::path_arg(&wav)?,
    ];
    // In the work folder: the processed voice is read from there.
    ffmpeg::run_with_progress(&args, Some(workdir.path()), cuts.output_duration(), &mut |f| on_event(Event::Progress(f)))?;
    on_event(Event::StageFinished(Stage::PrepareSpeech));

    on_event(Event::StageStarted(Stage::Transcribe));
    let mut warnings = Vec::new();
    let words = captions::transcribe(
        &whisper,
        &wav,
        workdir.path(),
        opts.caption_prompt.as_deref(),
        &mut |f| on_event(Event::Progress(f)),
        &mut |w| warnings.push(w),
    )?;
    for w in warnings {
        on_event(Event::Warning(w));
    }
    on_event(Event::StageFinished(Stage::Transcribe));
    let lines = captions::group(&words, Grouping::default());
    on_event(Event::Info(format!("captions: {} words in {} lines", words.len(), lines.len())));
    Ok(lines)
}

/// Caption size and position: in the blurred band under the screen when there is
/// room, otherwise in the lower part of the picture.
fn caption_style(w: u32, h: u32, fg_h: Option<u32>) -> AssStyle {
    if h > w {
        let font_size = 74;
        let band = (h - fg_h.unwrap_or(h)) / 2;
        let text_h = font_size * 13 / 10;
        let margin_v = if band >= text_h + 60 { (band - text_h) / 2 } else { h * 18 / 100 };
        // "Part 1/3" goes in the top band, mirroring the captions below.
        let label_size = 56;
        let label_h = label_size * 13 / 10;
        let label_margin_v = if band >= label_h + 40 { (band - label_h) / 2 } else { h * 6 / 100 };
        AssStyle { play_w: w, play_h: h, font_size, margin_v, label_size, label_margin_v, label_align: 8 }
    } else {
        let label_size = (h * 4 / 100).max(16);
        AssStyle { play_w: w, play_h: h, font_size: (h * 6 / 100).max(20), margin_v: h * 6 / 100, label_size, label_margin_v: h * 4 / 100, label_align: 9 }
    }
}

/// The ffmpeg run for one platform on the plain (non auto-zoom) path.
#[derive(Debug, Clone)]
pub struct EncodePlan {
    pub graph: String,
    pub audio_graph: Option<String>,
    pub args: Vec<String>,
    pub width: u32,
    pub height: u32,
}

/// Build the filter graph and ffmpeg arguments. Pure: nothing is run or written.
/// `script` is where the graph will be saved; `subs` an optional subtitle filter.
pub fn build_args(output: &Path, platform: Platform, opts: &Options, prep: &Prepared, script: &Path, subs: Option<&str>) -> Result<EncodePlan> {
    let info = &prep.info;
    let discord_kbps = discord_kbps(platform, opts, prep)?;

    let mut graph = String::new();
    let vsrc = if prep.cuts.is_trivial() {
        "[0:v]"
    } else {
        graph.push_str(&prep.cuts.video_graph("[0:v]", "[vsrc]"));
        graph.push(';');
        "[vsrc]"
    };
    let video = filters::plan(info, platform, Look { reframe: opts.reframe, sharpen: opts.sharpen }, discord_kbps, vsrc, subs);
    graph.push_str(&video.graph);
    // Audio in its own graph: ffmpeg runs each graph on its own thread.
    let audio_graph = info.has_audio().then(|| audio_graph(opts, prep, 0));

    let mut a: Vec<String> = vec![
        "-hide_banner".into(), "-y".into(), "-nostats".into(), "-loglevel".into(), "error".into(),
        "-progress".into(), "pipe:1".into(),
        "-i".into(), ffmpeg::path_arg(&prep.input)?,
    ];
    let chapters_input = if embeds_chapters(platform, prep) {
        a.extend(["-f".into(), "ffmetadata".into(), "-i".into(), ffmpeg::path_arg(&chapters_meta_path(prep))?]);
        Some(1)
    } else {
        None
    };
    a.extend(["-/filter_complex".into(), ffmpeg::path_arg(script)?]);
    if audio_graph.is_some() {
        a.extend(["-/filter_complex".into(), ffmpeg::path_arg(&audio_script(script))?]);
    }
    a.extend(["-map".into(), "[v]".into()]);
    a.extend(encoder::video_args(prep.encoder, video.rate, video.fps));
    a.extend(audio_args(platform, info));
    let segments = if segmented(platform, opts, prep) { prep.split.as_slice() } else { &[] };
    a.extend(container_args(output, segments, segment_label(prep), chapters_input, prep.encoder)?);
    Ok(EncodePlan { graph, audio_graph, args: a, width: video.width, height: video.height })
}

/// Discord's video bitrate: each part must fit on its own, so size for the longest one.
fn discord_kbps(platform: Platform, opts: &Options, prep: &Prepared) -> Result<Option<u32>> {
    if platform != Platform::Discord {
        return Ok(None);
    }
    let longest = if segmented(platform, opts, prep) { prep.parts().iter().map(Span::len).fold(0.0, f64::max) } else { prep.output_duration() };
    Ok(Some(preset::size_target_kbps(longest, opts.discord_target_mb, platform.audio_kbps())?))
}

/// `graph-x.txt` -> `graph-x.audio.txt`.
pub(crate) fn audio_script(video_script: &Path) -> PathBuf {
    video_script.with_extension("audio.txt")
}

/// `[<input>:a:N]` -> cuts -> cleanup + loudness -> `[a]`.
fn audio_graph(opts: &Options, prep: &Prepared, input: usize) -> String {
    let source = audio::source_graph(input, prep.voice, &prep.cleanup, opts.system_volume, "[asrc0]");
    let chain = audio::filter_chain(&prep.audio);
    if prep.cuts.is_trivial() {
        format!("{source};[asrc0]{chain}[a]")
    } else {
        format!("{source};{};[asrc]{chain}[a]", prep.cuts.audio_graph("[asrc0]", "[asrc]"))
    }
}

fn default_system_volume() -> f64 {
    0.5
}

fn audio_args(platform: Platform, info: &MediaInfo) -> Vec<String> {
    if !info.has_audio() {
        return Vec::new();
    }
    vec!["-map".into(), "[a]".into(), "-c:a".into(), "aac".into(), "-b:a".into(), format!("{}k", platform.audio_kbps()), "-ar".into(), "48000".into()]
}

/// Output file options. With `segments`, one encode writes every part: keyframes are
/// forced at the split times and the segment muxer starts a new file at each.
fn container_args(output: &Path, segments: &[f64], label: &str, chapters_input: Option<usize>, encoder: Encoder) -> Result<Vec<String>> {
    let mut a: Vec<String> = Vec::new();
    // Drop the recording's own tags. With chapters, take metadata from the ffmetadata
    // input instead (it has no global tags): `-map_metadata -1` would also blank the titles.
    let (chapters, meta) = match chapters_input {
        Some(i) => (i.to_string(), i.to_string()),
        None => ("-1".to_owned(), "-1".to_owned()),
    };
    a.extend(["-map_chapters".into(), chapters, "-map_metadata".into(), meta]);
    if segments.is_empty() {
        // faststart: the player can begin before the whole file downloads.
        a.extend(["-movflags".into(), "+faststart".into(), ffmpeg::path_arg(output)?]);
        return Ok(a);
    }
    let times = segments.iter().map(|t| format!("{t:.3}")).collect::<Vec<_>>().join(",");
    a.extend(["-force_key_frames".into(), times.clone()]);
    if encoder == Encoder::Nvenc {
        a.extend(["-forced-idr".into(), "1".into()]);
    }
    // The pattern is printf-style: escape any % already in the path.
    let pattern = ffmpeg::path_arg(&segment_path(output, label, 0))?.replace('%', "%%").replace(&format!(".{label}0.mp4"), &format!(".{label}%d.mp4"));
    a.extend([
        "-f".into(), "segment".into(), "-segment_times".into(), times,
        "-segment_start_number".into(), "1".into(), "-reset_timestamps".into(), "1".into(),
        "-segment_format".into(), "mp4".into(), "-segment_format_options".into(), "movflags=+faststart".into(),
        pattern,
    ]);
    Ok(a)
}

/// The size, frame rate and bitrate of one platform's export, and where the recording sits in it.
fn render_frame(platform: Platform, opts: &Options, prep: &Prepared) -> Result<(Layout, filters::VideoPlan)> {
    let info = &prep.info;
    let plan = filters::plan(info, platform, Look { reframe: opts.reframe, sharpen: opts.sharpen }, discord_kbps(platform, opts, prep)?, "[0:v]", None);
    let aspect = if platform == Platform::TikTok {
        match opts.reframe {
            // Zoom off: the whole screen, not a window into it.
            Reframe::Auto if opts.style.zoom == ZoomLook::Off => info.width as f64 / info.height as f64,
            Reframe::Auto => opts.zoom.window_aspect,
            Reframe::Fit { .. } => info.width as f64 / info.height as f64,
            Reframe::Crop { .. } => 9.0 / 16.0,
        }
        .clamp(9.0 / 16.0, 16.0 / 9.0)
    } else {
        (info.width & !1) as f64 / (info.height & !1) as f64
    };
    Ok((Layout::new(plan.width, plan.height, aspect, opts.style.padding), plan))
}

/// The decode -> composite -> encode job for the Rust renderer.
#[allow(clippy::too_many_arguments)]
fn render_job<'a>(
    output: &Path,
    platform: Platform,
    opts: &'a Options,
    prep: &'a Prepared,
    (layout, plan): (Layout, filters::VideoPlan),
    cams: &'a [CameraRect],
    rings: &'a [Vec<zoom::Ring>],
    cursors: &'a [Option<CursorMark>],
    subs: Option<&str>,
) -> Result<RenderJob<'a>> {
    let info = &prep.info;
    let fps = plan.fps;
    let (sw, sh) = (info.width & !1, info.height & !1);
    let even_crop = if (sw, sh) != (info.width, info.height) { format!("crop={sw}:{sh}:0:0,") } else { String::new() };
    // Converting colours costs more than decoding; skip it when the source is already BT.709 limited.
    let colour = if info.is_bt709_tv() { "" } else { "scale=out_color_matrix=bt709:out_range=tv," };
    let chain = format!("{even_crop}fps={fps:.6},{colour}format=yuv420p[v]");
    let decode_graph = if prep.cuts.is_trivial() {
        format!("[0:v]{chain}")
    } else {
        format!("{};[vsrc]{chain}", prep.cuts.video_graph("[0:v]", "[vsrc]"))
    };

    let mut post: Vec<String> = Vec::new();
    // Nothing was resampled (same size, no zoom): nothing to sharpen.
    let resampled = opts.reframe == Reframe::Auto || (layout.fg_w, layout.fg_h) != (sw, sh) || platform == Platform::TikTok;
    if opts.sharpen > 0.0 && resampled {
        post.push(format!("unsharp=5:5:{:.2}:5:5:0", opts.sharpen));
    }
    if let Some(s) = subs {
        post.push(s.to_owned());
    }
    post.push("format=yuv420p".into());
    let encode_graph = format!("[0:v]{}[v]", post.join(","));
    let encode_audio_graph = info.has_audio().then(|| audio_graph(opts, prep, 1));

    let mut tail: Vec<String> = vec!["-map".into(), "[v]".into()];
    tail.extend(encoder::video_args(prep.encoder, plan.rate, fps));
    // Frames were converted to BT.709 limited range in the decoder; say so in the file.
    for (k, v) in [("-colorspace", "bt709"), ("-color_primaries", "bt709"), ("-color_trc", "bt709"), ("-color_range", "tv")] {
        tail.extend([k.to_owned(), v.to_owned()]);
    }
    tail.extend(audio_args(platform, info));
    let segments = if segmented(platform, opts, prep) { prep.split.as_slice() } else { &[] };
    let chapters = embeds_chapters(platform, prep).then(|| chapters_meta_path(prep));
    tail.extend(container_args(output, segments, segment_label(prep), chapters.as_ref().map(|_| 2), prep.encoder)?);

    Ok(RenderJob {
        input: &prep.input,
        workdir: prep.workdir.path(),
        src_w: sw,
        src_h: sh,
        fps,
        decode_graph,
        encode_graph,
        encode_audio_graph,
        encode_tail: tail,
        layout,
        style: &opts.style,
        cams,
        rings,
        cursors,
        chapters,
    })
}

/// Vertical exports always go through the Rust compositor (fit and crop are just a fixed
/// camera): several times faster than the equivalent ffmpeg graph, whose scaler runs
/// single-threaded. YouTube and Discord do when the look applies to them too, or when
/// the recording has no cursor in its picture and one is drawn.
fn uses_render(platform: Platform, opts: &Options, prep: &Prepared) -> bool {
    platform == Platform::TikTok || opts.style.landscape || draws_cursor(opts, prep)
}

/// The recording was made without its cursor, and the look draws one.
fn draws_cursor(opts: &Options, prep: &Prepared) -> bool {
    opts.style.cursor != CursorSize::Off && prep.cursor.as_ref().is_some_and(|l| l.drawn)
}

/// The options the compositor renders `platform` with: YouTube and Discord without the
/// look (here only to draw the cursor) are the plain recording.
fn render_options(platform: Platform, opts: &Options) -> std::borrow::Cow<'_, Options> {
    if platform == Platform::TikTok || opts.style.landscape {
        return std::borrow::Cow::Borrowed(opts);
    }
    let style = Style { padding: 0.0, corners: 0.0, shadow: 0.0, click_rings: false, zoom: ZoomLook::Off, ..opts.style.clone() };
    std::borrow::Cow::Owned(Options { style, ..opts.clone() })
}

/// A fixed camera for fit and crop.
fn fixed_camera(reframe: Reframe, sw: f64, sh: f64) -> CameraRect {
    let place = |w: f64, h: f64, fx: f32, fy: f32| CameraRect {
        x: (fx as f64 * sw - w / 2.0).clamp(0.0, sw - w),
        y: (fy as f64 * sh - h / 2.0).clamp(0.0, sh - h),
        w,
        h,
    };
    match reframe {
        Reframe::Fit { zoom, focus_x, focus_y } => place(sw / zoom as f64, sh / zoom as f64, focus_x, focus_y),
        Reframe::Crop { focus_x } => {
            let target = 9.0 / 16.0;
            let (w, h) = if sw / sh > target { (sh * target, sh) } else { (sw, sw / target) };
            place(w, h, focus_x, 0.5)
        }
        Reframe::Auto => CameraRect { x: 0.0, y: 0.0, w: sw, h: sh },
    }
}

/// Captions and part labels for one platform: write the .ass file and return the filter that draws it.
fn subtitle_filter(platform: Platform, opts: &Options, prep: &Prepared, w: u32, h: u32) -> Result<Option<String>> {
    if platform == Platform::YouTube {
        return Ok(None); // upload the .srt instead: viewers can turn it off
    }
    let labels: Vec<captions::Label> = if prep.clip_mode {
        // Each clip's title in the top band.
        prep.clips.iter().map(|c| captions::Label { start: c.start, end: c.end, text: c.title.clone() }).collect()
    } else if segmented(platform, opts, prep) {
        let parts = prep.parts();
        let n = parts.len();
        parts.iter().enumerate().map(|(i, p)| captions::Label { start: p.start, end: p.end, text: format!("Part {}/{n}", i + 1) }).collect()
    } else {
        Vec::new()
    };
    // The transcript is also there for clips; it is burned in only when captions are on.
    let lines = if opts.captions { prep.captions.as_deref().unwrap_or(&[]) } else { &[] };
    if lines.is_empty() && labels.is_empty() {
        return Ok(None);
    }
    let fg_h = if h > w {
        Some(if uses_render(platform, opts, prep) {
            render_frame(platform, &render_options(platform, opts), prep)?.0.fg_h
        } else {
            filters::vertical_fg_height(&prep.info, opts.reframe)
        })
    } else {
        None
    };
    let name = format!("captions-{platform}.ass");
    std::fs::write(prep.workdir.path().join(&name), captions::to_ass(lines, caption_style(w, h, fg_h), &labels))?;
    // ffmpeg runs inside the work folder, so a bare file name avoids Windows path escaping.
    Ok(Some(format!("subtitles=f={name}")))
}

/// Per output frame: the camera (one rect when it never moves), the click rings and the drawn cursor.
type CameraPath = (Vec<CameraRect>, Vec<Vec<zoom::Ring>>, Vec<Option<CursorMark>>);

/// The camera for every output frame, the click rings, and the cursor when it is drawn.
fn camera_path(platform: Platform, opts: &Options, prep: &Prepared, layout: &Layout) -> CameraPath {
    let info = &prep.info;
    let (sw, sh) = ((info.width & !1) as f64, (info.height & !1) as f64);
    let fps = filters::out_fps(info);
    let frames = (prep.output_duration() * fps).ceil() as usize + 2;
    let to_source = |t: f64| prep.cuts.to_source(t);
    let fg = (layout.fg_x as f64, layout.fg_y as f64, layout.fg_w as f64, layout.fg_h as f64);
    let cursors = |cams: &[CameraRect]| -> Vec<Option<CursorMark>> {
        match (prep.cursor.as_ref(), pointer::unit_for(opts.style.cursor, sh)) {
            (Some(log), Some(unit)) if draws_cursor(opts, prep) => zoom::cursor_path(log, cams, frames, sw, sh, fg, fps, &to_source, opts.zoom.offset_s, unit),
            _ => Vec::new(),
        }
    };
    if opts.reframe != Reframe::Auto {
        // The renderer reuses the last rect. YouTube and Discord show the whole recording.
        let cam = if platform == Platform::TikTok { fixed_camera(opts.reframe, sw, sh) } else { CameraRect { x: 0.0, y: 0.0, w: sw, h: sh } };
        let marks = cursors(&[cam]);
        return (vec![cam], Vec::new(), marks);
    }
    let log = prep.cursor.as_ref().expect("auto reframe always loads a cursor log");
    let segs = if opts.style.zoom == ZoomLook::Off { Vec::new() } else { opts.edit.segments().unwrap_or_else(|| zoom::plan(log, &opts.zoom)) };
    let cams = zoom::camera_path(log, sw, sh, layout.aspect(), fps, frames, &to_source, &segs, &opts.zoom);
    let rings = if opts.style.click_rings {
        zoom::click_rings(log, &cams, sw, sh, fg, fps, &to_source, opts.zoom.offset_s, opts.style.click_effect)
    } else {
        Vec::new()
    };
    let marks = cursors(&cams);
    (cams, rings, marks)
}

/// What `encode` would run, for `--dry-run`.
pub fn describe(output: &Path, platform: Platform, opts: &Options, prep: &Prepared) -> Result<String> {
    if uses_render(platform, opts, prep) {
        let ro = render_options(platform, opts);
        let opts = &*ro;
        let frame = render_frame(platform, opts, prep)?;
        let (cams, rings, marks) = camera_path(platform, opts, prep, &frame.0);
        let job = render_job(output, platform, opts, prep, frame, &cams, &rings, &marks, None)?;
        Ok(format!(
            "Rust compositor render ({:?}, {:?}, first camera {:?})\ndecode graph: {}\nencode graph: {}\naudio graph: {}\nencoder: ffmpeg {}",
            opts.reframe,
            job.layout,
            cams[0],
            job.decode_graph,
            job.encode_graph,
            job.encode_audio_graph.as_deref().unwrap_or("-"),
            render::encode_args(&job, Path::new("encode.txt"), "tcp://127.0.0.1:PORT")?.join(" ")
        ))
    } else {
        let plan = build_args(output, platform, opts, prep, Path::new("graph.txt"), None)?;
        Ok(format!("graph: {}\naudio graph: {}\nffmpeg {}", plan.graph, plan.audio_graph.as_deref().unwrap_or("-"), plan.args.join(" ")))
    }
}

pub fn encode(output: &Path, platform: Platform, opts: &Options, prep: &Prepared, on_event: &mut dyn FnMut(Event)) -> Result<Output> {
    let mut output = std::path::absolute(output)?;
    if prep.clip_mode && prep.split.is_empty() {
        output = clip_path(&output, 1); // one clip: no segments, but the same name
    }
    if same_file(&prep.input, &output) {
        return Err(Error::Invalid("output would overwrite the input".into()));
    }
    let stage = if prep.clip_mode { Stage::EncodeClips } else { Stage::Encode(platform) };
    let started = Instant::now();

    if embeds_chapters(platform, prep) {
        std::fs::write(chapters_meta_path(prep), parts::ffmetadata(&prep.chapters, prep.output_duration()))?;
    }

    on_event(Event::StageStarted(stage));
    if uses_render(platform, opts, prep) {
        let subs_opts = opts;
        let ro = render_options(platform, opts);
        let opts = &*ro;
        let frame = render_frame(platform, opts, prep)?;
        let subs = subtitle_filter(platform, subs_opts, prep, frame.0.out_w, frame.0.out_h)?;
        let (cams, rings, marks) = camera_path(platform, opts, prep, &frame.0);
        let job = render_job(&output, platform, opts, prep, frame, &cams, &rings, &marks, subs.as_deref())?;
        render::render(&job, &mut |f| on_event(Event::Progress(f)))?;
    } else {
        // Size first (no subtitles), so the captions can be laid out for it.
        let script = prep.workdir.path().join(format!("graph-{platform}.txt"));
        let probe_plan = build_args(&output, platform, opts, prep, &script, None)?;
        let subs = subtitle_filter(platform, opts, prep, probe_plan.width, probe_plan.height)?;
        let plan = build_args(&output, platform, opts, prep, &script, subs.as_deref())?;
        std::fs::write(&script, &plan.graph)?;
        if let Some(ag) = &plan.audio_graph {
            std::fs::write(audio_script(&script), ag)?;
        }
        ffmpeg::run_with_progress(&plan.args, Some(prep.workdir.path()), prep.output_duration(), &mut |f| on_event(Event::Progress(f)))?;
    }
    on_event(Event::StageFinished(stage));

    let paths: Vec<PathBuf> = if segmented(platform, opts, prep) {
        (1..=prep.split.len() + 1).map(|k| segment_path(&output, segment_label(prep), k)).collect()
    } else {
        vec![output.clone()]
    };
    let mut files = Vec::with_capacity(paths.len());
    for path in paths {
        let bytes = std::fs::metadata(&path).map_err(|e| Error::Invalid(format!("expected output {} is missing: {e}", path.display())))?.len();
        if platform == Platform::Discord {
            let limit = (opts.discord_target_mb * 1024.0 * 1024.0) as u64;
            if bytes > limit {
                on_event(Event::Warning(format!(
                    "{} is {:.1} MB, above the {} MB Discord limit; try a lower --discord-mb",
                    path.display(),
                    bytes as f64 / 1_048_576.0,
                    opts.discord_target_mb
                )));
            }
        }
        let info = probe::probe(&path)?;
        files.push(OutputFile { path, bytes, width: info.width, height: info.height, duration_s: info.duration_s });
    }
    Ok(Output { platform, files, elapsed: started.elapsed() })
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cuts::Span;

    fn prep(audio_tracks: usize, duration_s: f64) -> Prepared {
        Prepared {
            input: PathBuf::from("in.mkv"),
            info: MediaInfo {
                width: 2560, height: 1440, fps: 60.0, duration_s,
                video_codec: "hevc".into(), bitrate_kbps: None, audio_tracks, audio_codec: None, audio_titles: Vec::new(),
                color_space: None, color_range: None,
            },
            encoder: Encoder::Nvenc,
            voice: audio::Voice::Track { track: 0 },
            cleanup: audio::Cleanup::default(),
            audio: AudioLevel::Unknown,
            cuts: CutPlan::none(duration_s),
            cursor: None,
            captions: None,
            analysis: None,
            split: Vec::new(),
            chapters: Vec::new(),
            clips: Vec::new(),
            clip_mode: false,
            workdir: WorkDir::new().unwrap(),
        }
    }

    fn build(platform: Platform, p: &Prepared, subs: Option<&str>) -> Result<EncodePlan> {
        build_args(Path::new("out.mp4"), platform, &Options::default(), p, Path::new("g.txt"), subs)
    }

    #[test]
    fn tiktok_plan_has_video_audio_and_faststart() {
        let plan = build(Platform::TikTok, &prep(1, 600.0), None).unwrap();
        let s = plan.args.join(" ");
        assert!(s.contains("-map [a]"));
        assert!(plan.audio_graph.as_deref().unwrap().starts_with("[0:a:0]highpass"));
        assert!(plan.audio_graph.as_deref().unwrap().contains("[asrc0];[asrc0]loudnorm"));
        assert!(s.contains("-/filter_complex g.txt -/filter_complex g.audio.txt -map [v]"), "{s}");
        assert!(s.contains("-b:a 320k"));
        assert_eq!(plan.args.last().unwrap(), "out.mp4");
        assert_eq!((plan.width, plan.height), (1080, 1920));
    }

    #[test]
    fn no_audio_means_no_audio_map() {
        let plan = build(Platform::YouTube, &prep(0, 60.0), None).unwrap();
        assert!(!plan.args.join(" ").contains("[a]") && plan.audio_graph.is_none());
    }

    #[test]
    fn discord_long_video_errors() {
        assert!(build(Platform::Discord, &prep(1, 1200.0), None).is_err());
    }

    #[test]
    fn cuts_feed_both_streams_and_subtitles_come_last() {
        let mut p = prep(1, 10.0);
        p.cuts = CutPlan::from_removable(&[Span { start: 3.0, end: 6.0 }], 10.0, &CutSettings::default());
        let plan = build(Platform::Discord, &p, Some("subtitles=f=c.ass")).unwrap();
        assert!(plan.graph.starts_with("[0:v]split=2"));
        assert!(plan.graph.contains("[vsrc]scale="));
        assert!(plan.graph.contains("subtitles=f=c.ass,format=yuv420p[v]"));
        let ag = plan.audio_graph.unwrap();
        assert!(ag.starts_with("[0:a:0]highpass=f=80,afftdn=nr=18:nf=-40:tn=1[asrc0];[asrc0]asplit=2"), "{ag}");
        assert!(ag.ends_with("[asrc]loudnorm=I=-14:TP=-1.5:LRA=11,aresample=48000[a]"));
    }

    #[test]
    fn split_exports_are_one_encode_with_segments() {
        let mut p = prep(1, 400.0);
        p.split = vec![150.0, 290.5];
        let opts = Options { split: true, ..Options::default() };
        let plan = build_args(Path::new("C:/v/50% done.tiktok.mp4"), Platform::TikTok, &opts, &p, Path::new("g.txt"), None).unwrap();
        let s = plan.args.join(" ");
        assert!(s.contains("-force_key_frames 150.000,290.500 -forced-idr 1 -f segment -segment_times 150.000,290.500"), "{s}");
        assert!(s.contains("-segment_start_number 1 -reset_timestamps 1"));
        assert!(s.ends_with("50%% done.tiktok.part%d.mp4"), "{s}");
        assert!(!s.contains("-movflags"), "segments carry faststart via -segment_format_options");

        // YouTube is never split.
        let yt = build_args(Path::new("o.youtube.mp4"), Platform::YouTube, &opts, &p, Path::new("g.txt"), None).unwrap();
        assert!(!yt.args.join(" ").contains("segment"));

        // Discord sizes each part on its own: 400 s would not fit 10 MB, 150 s parts do.
        assert!(build(Platform::Discord, &prep(1, 400.0), None).is_err());
        assert!(build_args(Path::new("o.mp4"), Platform::Discord, &opts, &p, Path::new("g.txt"), None).is_ok());
        assert_eq!(part_path(Path::new("C:/v/x.discord.mp4"), 3), PathBuf::from("C:/v/x.discord.part3.mp4"));
    }

    #[test]
    fn clips_are_one_encode_cut_into_files() {
        let mut p = prep(1, 300.0);
        // Dead air at 100-110 s: keeps 0-100.3 and 109.7-300 (9.4 s removed).
        p.cuts = CutPlan::from_removable(&[Span { start: 100.0, end: 110.0 }], 300.0, &CutSettings::default());
        let w = |start: f64, text: &str| Word { start, end: start + 0.5, text: text.into() };
        p.captions = Some(captions::group(&[w(60.0, "Hello"), w(60.5, "there."), w(170.0, "Inside."), w(250.0, "Outside.")], Grouping::default()));
        p.chapters = vec![Chapter { start: 0.0, title: "Intro".into() }];
        let clip = |start: f64, end: f64, title: &str| Clip { start, end, title: title.into(), score: 8, reason: String::new(), source: clips::ClipSource::Ai };
        // On the output timeline: 50-80 s, and 150-190 s (source 159.4-199.4).
        p.clips = vec![clip(50.0, 80.0, "First"), clip(150.0, 190.0, "Second")];
        let p = p.into_clips();
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        assert_eq!(p.cuts.keep.len(), 2);
        assert!(near(p.cuts.keep[0].start, 50.0) && near(p.cuts.keep[0].end, 80.0), "{:?}", p.cuts.keep);
        assert!(near(p.cuts.keep[1].start, 159.4) && near(p.cuts.keep[1].end, 199.4), "{:?}", p.cuts.keep);
        assert!(near(p.output_duration(), 70.0));
        assert!(p.split.len() == 1 && near(p.split[0], 30.0), "{:?}", p.split);
        assert!(near(p.clips[1].start, 30.0) && near(p.clips[1].end, 70.0) && p.clips[1].title == "Second");
        assert!(p.chapters.is_empty() && p.clip_mode);
        // Captions follow their clip; words outside every clip are gone.
        let words: Vec<(f64, String)> = p.captions.as_ref().unwrap().iter().flat_map(|l| l.words.iter().map(|w| (w.start, w.text.clone()))).collect();
        assert_eq!(words.len(), 3, "{words:?}");
        assert!(near(words[0].0, 10.0) && near(words[2].0, 50.0) && words[2].1 == "Inside.", "{words:?}");

        let plan = build_args(Path::new("C:/v/x.tiktok.mp4"), Platform::TikTok, &Options::default(), &p, Path::new("g.txt"), None).unwrap();
        let s = plan.args.join(" ");
        assert!(s.contains("-segment_times 30.000") && s.ends_with("x.tiktok.clip%d.mp4"), "{s}");
        assert!(plan.graph.contains("trim=start=50.000:end=80.000") && plan.graph.contains("concat=n=2"), "{}", plan.graph);
        assert_eq!(clip_path(Path::new("C:/v/x.tiktok.mp4"), 2), PathBuf::from("C:/v/x.tiktok.clip2.mp4"));
    }

    #[test]
    fn youtube_embeds_chapters() {
        let mut p = prep(1, 400.0);
        p.chapters = vec![Chapter { start: 0.0, title: "Intro".into() }, Chapter { start: 100.0, title: "Setup".into() }, Chapter { start: 250.0, title: "Code".into() }];
        let s = build(Platform::YouTube, &p, None).unwrap().args.join(" ");
        assert!(s.contains("-f ffmetadata -i") && s.contains("chapters.ffmeta -/filter_complex"), "{s}");
        assert!(s.contains("-map_chapters 1"));
        assert_eq!(p.chapters_text().unwrap(), "0:00 Intro\n1:40 Setup\n4:10 Code\n");
        let tt = build(Platform::TikTok, &p, None).unwrap().args.join(" ");
        assert!(tt.contains("-map_chapters -1") && !tt.contains("ffmetadata"));
    }

    #[test]
    fn caption_placement() {
        // Square window: 420 px bands, caption centred in the lower one.
        let s = caption_style(1080, 1920, Some(1080));
        assert!(s.margin_v > 100 && s.margin_v < 420, "{s:?}");
        // Full-frame crop: no band, so caption sits in the lower fifth.
        assert_eq!(caption_style(1080, 1920, Some(1920)).margin_v, 345);
        assert_eq!(caption_style(1280, 720, None).font_size, 43);
    }

    #[test]
    fn options_validation() {
        let mut o = Options::default();
        assert!(o.validate().is_ok());
        // The app's 4:3 and 16:9 buttons, rounded.
        for a in [1.3333, 1.7778, 0.5625] {
            o.zoom.window_aspect = a;
            assert!(o.validate().is_ok(), "{a}");
        }
        o.zoom.window_aspect = 3.0;
        assert!(o.validate().is_err());
    }
}

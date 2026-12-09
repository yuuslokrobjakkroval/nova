//! Options shared by `run` and `batch`, and processing of one recording.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Result;
use clap::ValueEnum;
use indicatif::{ProgressBar, ProgressStyle};
use scaler_core::job::Outcome as CoreOutcome;
use scaler_core::{Event, JobSpec, Platform, ReframeMode, Summary, pipeline};

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum PresetArg {
    Tiktok,
    Youtube,
    Discord,
}

impl From<PresetArg> for Platform {
    fn from(p: PresetArg) -> Self {
        match p {
            PresetArg::Tiktok => Platform::TikTok,
            PresetArg::Youtube => Platform::YouTube,
            PresetArg::Discord => Platform::Discord,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ReframeArg {
    /// Follow the cursor log from `scaler track`, zooming in on clicks and typing.
    Auto,
    /// Show the screen (or a fixed zoomed part of it) over a blurred background.
    Fit,
    /// Fill the vertical frame with a full-height slice of the screen.
    Crop,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum WindowArg {
    #[value(name = "16:9")]
    Wide,
    #[value(name = "4:3")]
    Classic,
    #[value(name = "1:1")]
    Square,
    #[value(name = "9:16")]
    Tall,
}

impl WindowArg {
    fn aspect(self) -> f64 {
        match self {
            WindowArg::Wide => 16.0 / 9.0,
            WindowArg::Classic => 4.0 / 3.0,
            WindowArg::Square => 1.0,
            WindowArg::Tall => 9.0 / 16.0,
        }
    }
}

#[derive(clap::Args, Clone)]
pub struct JobArgs {
    /// Comma-separated presets, e.g. tiktok,youtube,discord.
    #[arg(short, long, value_enum, value_delimiter = ',', default_value = "tiktok")]
    pub preset: Vec<PresetArg>,

    /// Folder for outputs. Default: next to the input.
    #[arg(long)]
    pub out_dir: Option<PathBuf>,

    /// How to turn 16:9 into 9:16 for TikTok. Default: auto if a cursor log exists, else fit.
    #[arg(long, value_enum)]
    pub reframe: Option<ReframeArg>,

    /// Zoom: in auto mode, how far to zoom in on activity (default 1.8);
    /// in fit mode, a fixed zoom (default 1 = whole screen).
    #[arg(long)]
    pub zoom: Option<f32>,

    /// Auto mode: shape of the screen window in the vertical video.
    #[arg(long, value_enum, default_value = "1:1")]
    pub window: WindowArg,

    /// Auto mode: cursor log to use. Default: <input name>.cursor.json next to the video.
    #[arg(long)]
    pub cursor: Option<PathBuf>,

    /// Auto mode: shift the cursor log by this many seconds if the zoom is early (+) or late (-).
    #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
    pub cursor_offset: f64,

    /// Auto mode: zoom out after this many seconds without a click or key press.
    #[arg(long, default_value_t = 1.5)]
    pub zoom_out_after: f64,

    /// Fit/crop mode: horizontal centre of the region, 0 = left edge, 1 = right edge.
    #[arg(long, default_value_t = 0.5)]
    pub focus_x: f32,

    /// Fit mode: vertical centre of the zoom region, 0 = top, 1 = bottom.
    #[arg(long, default_value_t = 0.5)]
    pub focus_y: f32,

    /// Shorten pauses where you are silent AND the screen does not change.
    #[arg(long)]
    pub cut_silence: bool,

    /// Only pauses longer than this (seconds) are shortened.
    #[arg(long, default_value_t = 1.2)]
    pub min_pause: f64,

    /// Audio quieter than this (dB) counts as silence.
    #[arg(long, default_value_t = -38.0, allow_negative_numbers = true)]
    pub silence_db: f64,

    /// Transcribe speech: burn captions into TikTok/Discord, write an .srt for YouTube.
    #[arg(long)]
    pub captions: bool,

    /// Words for whisper to expect, e.g. "Rust, Cargo, Kubernetes, kubectl".
    #[arg(long)]
    pub caption_prompt: Option<String>,

    /// whisper.cpp model file. Default: ggml-medium.en.bin in the scaler data folder.
    #[arg(long)]
    pub whisper_model: Option<PathBuf>,

    /// Split TikTok/Discord exports into parts at natural breaks ("Part 1/3" label on each).
    #[arg(long)]
    pub split: bool,

    /// Longest allowed part, in seconds.
    #[arg(long, default_value_t = 180.0)]
    pub part_max: f64,

    /// Draft YouTube chapters (<name>.chapters.txt, also embedded in the YouTube file).
    /// Titles come from the captions, so combine with --captions.
    #[arg(long)]
    pub chapters: bool,

    /// Shortest chapter, in seconds.
    #[arg(long, default_value_t = 60.0)]
    pub chapter_min: f64,

    /// Export the best moments as vertical clips (<name>.tiktok.clipN.mp4), titled at the top.
    /// Claude picks them from the transcript (words only; needs ANTHROPIC_API_KEY); moments
    /// marked with the clip hotkey while recording are always clipped.
    #[arg(long)]
    pub clips: bool,

    /// Most clips Claude may pick (0: only marked moments).
    #[arg(long, default_value_t = 3)]
    pub clip_count: usize,

    /// Shortest and longest clip Claude may pick, in seconds.
    #[arg(long, default_value_t = 20.0)]
    pub clip_min: f64,
    #[arg(long, default_value_t = 60.0)]
    pub clip_max: f64,

    /// A marked moment: this many seconds before the clip hotkey press.
    #[arg(long, default_value_t = 30.0)]
    pub clip_replay: f64,

    /// Sharpening after scaling: 0 off, 0.4 subtle, 1.0 strong.
    #[arg(long, default_value_t = 0.4)]
    pub sharpen: f32,

    /// Skip voice cleanup (high-pass + denoise). Loudness is still normalised.
    #[arg(long)]
    pub no_audio_clean: bool,

    /// Noise suppression on the voice: off, standard (FFmpeg filters) or ai (DeepFilterNet).
    #[arg(long, value_parser = ["off", "standard", "ai"])]
    pub noise: Option<String>,

    /// Keep speaker echo on the microphone (Scaler recordings remove it by default).
    #[arg(long)]
    pub no_echo_cancel: bool,

    /// Audio track to use, counting from 0.
    #[arg(long, default_value_t = 0)]
    pub audio_track: usize,

    /// Scaler recordings: system sound volume under the voice, 0 to 1.
    #[arg(long, default_value_t = 0.5)]
    pub system_volume: f64,

    /// Discord upload limit in MB (10 free; 50 or 500 with Nitro).
    #[arg(long, default_value_t = 10.0)]
    pub discord_mb: f64,

    /// Use the CPU encoder even if an NVIDIA GPU is available.
    #[arg(long)]
    pub cpu: bool,

    /// Overwrite existing output files.
    #[arg(short, long)]
    pub force: bool,

    /// What is behind the recording: blur (the screen, blurred), a gradient
    /// (harbor, ember, slate, moss, rose, sand) or a colour like #3E4A4F.
    #[arg(long, default_value = "blur")]
    pub background: String,

    /// Space around the recording, as a fraction of the short side (0 to 0.15).
    #[arg(long, default_value_t = 0.0)]
    pub padding: f64,

    /// Rounded corners, as a fraction of the recording's short side (0 to 0.1).
    #[arg(long, default_value_t = 0.0)]
    pub corners: f64,

    /// Drop shadow strength under the recording (0 to 1; needs padding).
    #[arg(long, default_value_t = 0.0)]
    pub shadow: f64,

    /// Show every click (auto-zoom only).
    #[arg(long)]
    pub click_rings: bool,

    /// How a click looks: ring, ripple (two rings) or dot.
    #[arg(long, default_value = "ring", value_parser = ["ring", "ripple", "dot"])]
    pub click_effect: String,

    /// The click effect's colour: white, yellow, teal or pink.
    #[arg(long, default_value = "white", value_parser = ["white", "yellow", "teal", "pink"])]
    pub click_color: String,

    /// The cursor drawn on recordings made without it in the picture (Scaler's recorder
    /// with "Scaler draws the cursor"): off, normal, large or xl. Others keep their own.
    #[arg(long, default_value = "normal", value_parser = ["off", "normal", "large", "xl"])]
    pub cursor_size: String,

    /// Give YouTube and Discord exports the same look and auto-zoom (otherwise they are the plain recording, scaled).
    #[arg(long)]
    pub style_all: bool,

    /// How the auto-zoom looks: off (never zoom), 2d (straight in) or 3d (leans toward the action).
    #[arg(long, default_value = "2d", value_parser = ["off", "2d", "3d"])]
    pub zoom_style: String,

    /// Print the ffmpeg commands without running them.
    #[arg(long)]
    pub dry_run: bool,
}

/// What happened to one recording.
pub enum Outcome {
    Done { failed: usize },
    Skipped,
}

pub use scaler_core::Existing;

impl JobArgs {
    pub fn spec(&self) -> JobSpec {
        JobSpec {
            presets: self.preset.iter().map(|&p| p.into()).collect(),
            out_dir: self.out_dir.clone(),
            reframe: self.reframe.map(|r| match r {
                ReframeArg::Auto => ReframeMode::Auto,
                ReframeArg::Fit => ReframeMode::Fit,
                ReframeArg::Crop => ReframeMode::Crop,
            }),
            zoom: self.zoom,
            window_aspect: self.window.aspect(),
            cursor: self.cursor.clone(),
            cursor_offset: self.cursor_offset,
            zoom_out_after: self.zoom_out_after,
            focus_x: self.focus_x,
            focus_y: self.focus_y,
            cut_silence: self.cut_silence,
            min_pause: self.min_pause,
            silence_db: self.silence_db,
            captions: self.captions,
            caption_prompt: self.caption_prompt.clone(),
            whisper_model: self.whisper_model.clone(),
            split: self.split,
            part_max: self.part_max,
            chapters: self.chapters,
            chapter_min: self.chapter_min,
            clips: self.clips,
            clip_count: self.clip_count,
            clip_min: self.clip_min,
            clip_max: self.clip_max,
            clip_replay: self.clip_replay,
            sharpen: self.sharpen,
            clean_audio: !self.no_audio_clean,
            noise: self.noise.as_deref().map(|n| match n {
                "off" => scaler_core::audio::Noise::Off,
                "ai" => scaler_core::audio::Noise::Ai,
                _ => scaler_core::audio::Noise::Standard,
            }),
            echo_cancel: !self.no_echo_cancel,
            audio_track: self.audio_track,
            system_volume: self.system_volume,
            discord_mb: self.discord_mb,
            cpu: self.cpu,
            force: self.force,
            edit: None,
            style: scaler_core::style::Style {
                backdrop: self.background.clone(),
                padding: self.padding,
                corners: self.corners,
                shadow: self.shadow,
                click_rings: self.click_rings,
                click_effect: match self.click_effect.as_str() {
                    "ripple" => scaler_core::style::ClickEffect::Ripple,
                    "dot" => scaler_core::style::ClickEffect::Dot,
                    _ => scaler_core::style::ClickEffect::Ring,
                },
                click_color: match self.click_color.as_str() {
                    "yellow" => scaler_core::style::ClickColor::Yellow,
                    "teal" => scaler_core::style::ClickColor::Teal,
                    "pink" => scaler_core::style::ClickColor::Pink,
                    _ => scaler_core::style::ClickColor::White,
                },
                cursor: match self.cursor_size.as_str() {
                    "off" => scaler_core::style::CursorSize::Off,
                    "large" => scaler_core::style::CursorSize::Large,
                    "xl" => scaler_core::style::CursorSize::ExtraLarge,
                    _ => scaler_core::style::CursorSize::Normal,
                },
                landscape: self.style_all,
                zoom: match self.zoom_style.as_str() {
                    "off" => scaler_core::style::ZoomLook::Off,
                    "3d" => scaler_core::style::ZoomLook::Tilt,
                    _ => scaler_core::style::ZoomLook::Flat,
                },
            },
        }
    }
}

/// Every requested preset of `input` already exists (and --force is off).
pub fn is_done(input: &Path, job: &JobArgs) -> bool {
    !job.dry_run && job.spec().is_done(input)
}

fn summary_line(s: &Summary) -> String {
    let mut line = format!(
        "Input: {}x{} @ {:.0} fps, {} | encoder: {} | reframe: {}",
        s.width, s.height, s.fps, fmt_duration(s.duration_s), s.encoder, s.reframe
    );
    if (s.output_duration_s - s.duration_s).abs() > 0.05 {
        line.push_str(&format!("\nOutput length: {} (was {})", fmt_duration(s.output_duration_s), fmt_duration(s.duration_s)));
    }
    line
}

/// Process one recording: prepare once, then encode each preset.
pub fn process(input: &Path, job: &JobArgs, output: Option<&Path>, existing: Existing) -> Result<Outcome> {
    let spec = job.spec();
    if job.dry_run {
        return dry_run(input, &spec, output);
    }

    let bar = new_bar();
    let mut on_event = |e: Event| handle_event(&bar, e);
    let outcome = scaler_core::job::run(input, &spec, output, existing, &mut on_event);
    bar.finish_and_clear();
    let report = match outcome? {
        CoreOutcome::Skipped => return Ok(Outcome::Skipped),
        CoreOutcome::Done(r) => r,
    };

    for f in &report.failed {
        eprintln!("[{}] failed: {}", f.platform, f.error);
    }
    if !report.outputs.is_empty() || report.captions_file.is_some() || report.clip_output.is_some() {
        println!("\nDone:");
        for o in &report.outputs {
            for (i, f) in o.files.iter().enumerate() {
                let elapsed = if i == 0 { fmt_duration(o.elapsed.as_secs_f64()) } else { String::new() };
                println!(
                    "  {:<8} {:>5}x{:<5} {:>7}  {:>8.1} MB  {:>6}  {}",
                    if i == 0 { o.platform.name() } else { "" },
                    f.width,
                    f.height,
                    fmt_duration(f.duration_s),
                    f.bytes as f64 / 1_048_576.0,
                    elapsed,
                    f.path.display()
                );
            }
        }
        if let Some(p) = &report.captions_file {
            println!("  captions {}", p.display());
        }
        if let Some(p) = &report.chapters_file {
            println!("  chapters {} (paste into the YouTube description; edit titles as you like)", p.display());
        }
        if let Some(ch) = &report.chapters {
            println!("\nYouTube chapters:\n{ch}");
        }
        if let Some(o) = &report.clip_output {
            println!("\nClips ({}):", fmt_duration(o.elapsed.as_secs_f64()));
            for (f, c) in o.files.iter().zip(&report.clips) {
                println!("  {:>7}  {:>6.1} MB  {}  \"{}\"", fmt_duration(f.duration_s), f.bytes as f64 / 1_048_576.0, f.path.display(), c.title);
                if !c.reason.is_empty() {
                    println!("           {} (score {}/10)", c.reason, c.score);
                }
            }
        }
    }
    Ok(Outcome::Done { failed: report.failed.len() })
}

fn dry_run(input: &Path, spec: &JobSpec, output: Option<&Path>) -> Result<Outcome> {
    let opts = spec.options(input);
    let bar = new_bar();
    let mut on_event = |e: Event| handle_event(&bar, e);
    let prep = pipeline::prepare(input, &opts, true, &mut on_event)?;
    bar.finish_and_clear();
    println!("{}", summary_line(&prep.summary(&opts)));
    for p in spec.platforms() {
        let out = match output {
            Some(o) => o.to_path_buf(),
            None => spec.output_path(input, p)?,
        };
        match pipeline::describe(&out, p, &opts, &prep) {
            Ok(d) => println!("\n[{p}]\n{d}"),
            Err(e) => println!("\n[{p}] skipped: {e}"),
        }
    }
    Ok(Outcome::Done { failed: 0 })
}
fn new_bar() -> ProgressBar {
    let bar = ProgressBar::new(1000);
    bar.set_style(
        ProgressStyle::with_template("{spinner:.cyan} {msg:<32} [{bar:36.cyan/blue}] {percent:>3}%  eta {eta}")
            .expect("valid template")
            .progress_chars("=> "),
    );
    bar.enable_steady_tick(Duration::from_millis(120));
    bar
}

fn handle_event(bar: &ProgressBar, e: Event) {
    // A hidden bar (output redirected to a log, e.g. batch --watch) drops println: print directly.
    let say = |line: String| if bar.is_hidden() { println!("{line}") } else { bar.println(line) };
    match e {
        Event::StageStarted(s) => {
            bar.reset();
            bar.set_message(s.label());
        }
        Event::Progress(f) => bar.set_position((f * 1000.0) as u64),
        Event::StageFinished(s) => say(format!("  ok  {}", s.label())),
        Event::Info(i) => say(format!("  {i}")),
        Event::Warning(w) => say(format!("  warning: {w}")),
        Event::Prepared(s) => say(summary_line(&s)),
    }
}

pub fn fmt_duration(s: f64) -> String {
    let s = s.round() as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::Result;
use clap::{Parser, Subcommand};
use job::fmt_duration;
use scaler_core::{CursorLog, captions};

mod batch;
mod job;
#[cfg(windows)]
mod track;

#[derive(Parser)]
#[command(name = "scaler", version, about = "Make screen-recorded tutorials look sharp on TikTok, YouTube and Discord")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show resolution, frame rate, audio tracks and recording tips for a video.
    Probe {
        input: PathBuf,
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Enhance a recording and export it for one or more platforms.
    Run(Box<RunArgs>),
    /// Process many recordings (files or folders) with the same options; --watch for new OBS recordings.
    Batch(Box<batch::BatchArgs>),
    /// Log the cursor while OBS records, for auto-zoom. Leave it running in the background.
    #[cfg(windows)]
    Track(track::TrackArgs),
    /// Check that ffmpeg, the GPU encoder and whisper are ready.
    Doctor,
}

#[derive(clap::Args)]
struct RunArgs {
    /// The recording (mp4, mkv, mov...).
    input: PathBuf,

    /// Output file (only with a single preset). Default: <input>.<preset>.mp4
    #[arg(short, long)]
    output: Option<PathBuf>,

    #[command(flatten)]
    job: job::JobArgs,
}
fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.cmd {
        Cmd::Probe { input, json } => cmd_probe(&input, json),
        Cmd::Run(args) => cmd_run(*args),
        Cmd::Batch(args) => batch::run(*args),
        #[cfg(windows)]
        Cmd::Track(args) => track::run(args).map(|()| ExitCode::SUCCESS),
        Cmd::Doctor => cmd_doctor(),
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn cmd_probe(input: &Path, json: bool) -> Result<ExitCode> {
    let info = scaler_core::probe(input)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&info)?);
        return Ok(ExitCode::SUCCESS);
    }
    println!("{}", input.display());
    println!("  video     {}x{} @ {:.2} fps, {}", info.width, info.height, info.fps, info.video_codec);
    println!("  duration  {}", fmt_duration(info.duration_s));
    if let Some(kbps) = info.bitrate_kbps {
        println!("  bitrate   {:.1} Mbps", kbps as f64 / 1000.0);
    }
    println!("  audio     {} track(s){}", info.audio_tracks, info.audio_codec.as_deref().map(|c| format!(", {c}")).unwrap_or_default());
    match CursorLog::find_for(input) {
        Some(p) => println!("  cursor    {} (auto-zoom available)", p.display()),
        None => println!("  cursor    none (run `scaler track` while recording to enable auto-zoom)"),
    }
    for tip in scaler_core::doctor::tips(&info) {
        println!("  tip: {tip}");
    }
    Ok(ExitCode::SUCCESS)
}

fn cmd_doctor() -> Result<ExitCode> {
    let checks = scaler_core::doctor::checks();
    for c in &checks {
        let detail = c.detail.replace('\n', "\n                   ");
        println!("  {}  {:<10} {detail}", if c.ok { "ok  " } else { "MISS" }, c.name);
    }
    println!("  data folder: {}", captions::data_dir().display());
    Ok(if checks.iter().all(|c| c.ok) { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}
fn cmd_run(a: RunArgs) -> Result<ExitCode> {
    match job::process(&a.input, &a.job, a.output.as_deref(), job::Existing::Refuse)? {
        job::Outcome::Done { failed: 0 } | job::Outcome::Skipped => Ok(ExitCode::SUCCESS),
        job::Outcome::Done { .. } => Ok(ExitCode::FAILURE),
    }
}
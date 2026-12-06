//! `scaler track`: log the cursor while OBS records and save it next to each recording.

use std::path::{Path, PathBuf};
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use scaler_capture::Recorder;
use scaler_capture::input::{self, Monitor, Poller};
use scaler_capture::obs;
use scaler_capture::tracker::{Tracker, TrackerConfig, TrackerEvent};

#[derive(clap::Args)]
pub struct TrackArgs {
    /// obs-websocket address (OBS: Tools -> WebSocket Server Settings).
    #[arg(long, default_value = obs::DEFAULT_URL)]
    obs_url: String,

    /// obs-websocket password (or set OBS_PASSWORD).
    #[arg(long, env = "OBS_PASSWORD", hide_env_values = true)]
    obs_password: Option<String>,

    /// Monitor that OBS captures (see --list-monitors). Default: the primary monitor.
    #[arg(long)]
    monitor: Option<usize>,

    /// List monitors and exit.
    #[arg(long)]
    list_monitors: bool,

    /// Without OBS: start logging now and save to this file when you press Enter.
    #[arg(long, value_name = "OUT.json")]
    manual: Option<PathBuf>,
}

const TICK: Duration = Duration::from_millis(8);

pub fn run(a: TrackArgs) -> Result<()> {
    input::init();
    let monitors = input::monitors();
    if monitors.is_empty() {
        bail!("no monitors found");
    }
    if a.list_monitors {
        for m in &monitors {
            println!(
                "  {}  {}x{} at ({}, {}){}",
                m.index, m.rect.width, m.rect.height, m.rect.left, m.rect.top,
                if m.primary { "  primary" } else { "" }
            );
        }
        return Ok(());
    }
    let monitor = scaler_capture::tracker::pick_monitor(a.monitor).with_context(|| format!("no monitor {}; see --list-monitors", a.monitor.unwrap_or(0)))?;
    println!("Tracking monitor {} ({}x{}). Only cursor moves, clicks and the timing of key presses are logged, never which keys.", monitor.index, monitor.rect.width, monitor.rect.height);

    match &a.manual {
        Some(out) => manual(monitor, out),
        None => with_obs(monitor, a),
    }
}

fn manual(monitor: Monitor, out: &Path) -> Result<()> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        let _ = tx.send(());
    });
    println!("Logging now. Start your recording at the same moment; press Enter to stop.");
    let mut poller = Poller::new();
    let mut rec = Recorder::start(monitor.rect, Instant::now());
    while rx.try_recv() == Err(TryRecvError::Empty) {
        if let Some(s) = poller.poll() {
            rec.sample(s, Instant::now());
        }
        std::thread::sleep(TICK);
    }
    let log = rec.finish(None, false);
    log.save(out)?;
    println!("Saved {} ({} clicks). Pass it with --cursor; fix sync with --cursor-offset.", out.display(), log.clicks.len());
    Ok(())
}

fn with_obs(monitor: Monitor, a: TrackArgs) -> Result<()> {
    let cfg = TrackerConfig { monitor, obs_url: a.obs_url, obs_password: a.obs_password, fallback_dir: std::env::current_dir()? };
    let (tx, rx) = std::sync::mpsc::channel();
    let _tracker = Tracker::start(cfg, move |e| {
        let _ = tx.send(e);
    });
    println!("(Ctrl+C to quit)");
    for e in rx {
        match e {
            TrackerEvent::Waiting { url } => println!("Waiting for OBS at {url} ..."),
            TrackerEvent::Connected { obs_version } => println!("Connected to OBS {obs_version}. Press Record in OBS; the cursor log is saved when you stop."),
            TrackerEvent::RecordingStarted { already: true } => println!("  OBS is already recording; logging from now (start a new recording for an exact sync)."),
            TrackerEvent::RecordingStarted { already: false } => println!("Recording started: logging cursor."),
            TrackerEvent::Paused => println!("  paused"),
            TrackerEvent::Resumed => println!("  resumed"),
            TrackerEvent::Status { elapsed_s, clicks } => println!("  recording {}:{:02}, {clicks} clicks so far", elapsed_s / 60, elapsed_s % 60),
            TrackerEvent::Saved { path, clicks, duration_s } => println!("Recording stopped: saved {} ({clicks} clicks, {duration_s:.0} s).", path.display()),
            TrackerEvent::SaveFailed { path, error } => eprintln!("could not save {}: {error}", path.display()),
            TrackerEvent::Disconnected { reason } => eprintln!("{reason} Retrying..."),
            TrackerEvent::Stopped => break,
        }
    }
    Ok(())
}

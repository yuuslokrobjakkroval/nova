//! `scaler batch`: process many recordings with one set of options, or watch a
//! folder and process each new OBS recording once OBS has finished writing it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Result, bail};

use scaler_core::job::{Settle, scan};

use crate::job::{self, Existing, JobArgs, Outcome};

#[derive(clap::Args)]
pub struct BatchArgs {
    /// Recordings and/or folders (folders are scanned for .mkv .mp4 .mov .flv .ts, not recursively).
    #[arg(required = true)]
    inputs: Vec<PathBuf>,

    /// Keep running and process new recordings as they appear in the folders.
    #[arg(long)]
    watch: bool,

    /// Watch mode: seconds between folder scans.
    #[arg(long, default_value_t = 5)]
    interval: u64,

    #[command(flatten)]
    job: JobArgs,
}

pub fn run(a: BatchArgs) -> Result<ExitCode> {
    let mut done: HashSet<PathBuf> = HashSet::new();
    let (mut ok, mut skipped, mut failed) = (0usize, 0usize, Vec::new());
    let mut process = |file: &Path, done: &mut HashSet<PathBuf>| {
        done.insert(file.to_path_buf());
        println!("\n=== {}", file.display());
        match job::process(file, &a.job, None, Existing::Skip) {
            Ok(Outcome::Skipped) => {
                println!("  already done, skipped (use --force to redo)");
                skipped += 1;
            }
            Ok(Outcome::Done { failed: 0 }) => ok += 1,
            Ok(Outcome::Done { .. }) => failed.push(file.to_path_buf()),
            Err(e) => {
                eprintln!("  failed: {e:#}");
                failed.push(file.to_path_buf());
            }
        }
    };

    if !a.watch {
        let files = scan(&a.inputs)?;
        if files.is_empty() {
            bail!("no recordings found");
        }
        println!("{} recording(s) to process", files.len());
        for f in &files {
            process(f, &mut done);
        }
    } else {
        if a.inputs.iter().any(|i| !i.is_dir()) {
            bail!("--watch needs folders, e.g. your OBS recording folder");
        }
        println!("Watching {} every {} s (Ctrl+C to stop). Recordings are processed once OBS finishes them.", a.inputs.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", "), a.interval);
        let mut settle = Settle::default();
        // Recordings already processed by an earlier run are skipped quietly.
        let old: Vec<PathBuf> = scan(&a.inputs)?.into_iter().filter(|f| job::is_done(f, &a.job)).collect();
        if !old.is_empty() {
            println!("{} recording(s) already done; waiting for new ones.", old.len());
        }
        done.extend(old);
        loop {
            for f in scan(&a.inputs)? {
                if !done.contains(&f) && settle.is_finished(&f) {
                    // Give `scaler track` a moment to write the cursor log after OBS stops.
                    std::thread::sleep(Duration::from_secs(2));
                    process(&f, &mut done);
                    println!("\nWatching for the next recording...");
                }
            }
            std::thread::sleep(Duration::from_secs(a.interval.max(1)));
        }
    }

    println!("\nBatch finished: {ok} processed, {skipped} skipped, {} failed", failed.len());
    for f in &failed {
        println!("  failed: {}", f.display());
    }
    Ok(if failed.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

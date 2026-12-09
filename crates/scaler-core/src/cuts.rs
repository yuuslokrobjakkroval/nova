//! Dead-air removal. A stretch is cut only when the audio is silent *and* the screen
//! is frozen, so silent typing, installs and page loads are never removed.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::ffmpeg;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Span {
    pub start: f64,
    pub end: f64,
}

impl Span {
    pub fn len(&self) -> f64 {
        self.end - self.start
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CutSettings {
    /// Audio quieter than this counts as silence.
    pub silence_db: f64,
    /// Only pauses at least this long are shortened.
    pub min_pause_s: f64,
    /// Keep this much of each pause on both sides, so speech never sounds clipped.
    pub keep_pad_s: f64,
}

impl Default for CutSettings {
    fn default() -> Self {
        CutSettings { silence_db: -38.0, min_pause_s: 1.2, keep_pad_s: 0.3 }
    }
}

/// Which parts of the source end up in the output, in order.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CutPlan {
    pub keep: Vec<Span>,
    pub source_duration: f64,
    /// Output time at which each kept span starts.
    #[serde(skip)]
    out_starts: Vec<f64>,
}

impl CutPlan {
    pub fn none(duration: f64) -> Self {
        Self::from_keep(vec![Span { start: 0.0, end: duration }], duration)
    }

    fn from_keep(keep: Vec<Span>, source_duration: f64) -> Self {
        let mut acc = 0.0;
        let out_starts = keep
            .iter()
            .map(|s| {
                let start = acc;
                acc += s.len();
                start
            })
            .collect();
        CutPlan { keep, source_duration, out_starts }
    }

    /// Remove the middle of every `removable` span that is long enough.
    pub fn from_removable(removable: &[Span], duration: f64, s: &CutSettings) -> Self {
        let mut keep = Vec::new();
        let mut cursor = 0.0;
        for r in removable.iter().filter(|r| r.len() >= s.min_pause_s) {
            let (a, b) = (r.start + s.keep_pad_s, r.end - s.keep_pad_s);
            if b - a < 0.1 || a <= cursor {
                continue;
            }
            keep.push(Span { start: cursor, end: a });
            cursor = b;
        }
        if cursor < duration {
            keep.push(Span { start: cursor, end: duration });
        }
        Self::from_keep(keep, duration)
    }

    /// The same plan with `removed` (sorted, merged source spans) also left out.
    pub fn without(&self, removed: &[Span]) -> Self {
        if removed.is_empty() {
            return self.clone();
        }
        let mut keep = Vec::new();
        for k in &self.keep {
            let mut start = k.start;
            for r in removed.iter().filter(|r| r.end > k.start && r.start < k.end) {
                if r.start > start {
                    keep.push(Span { start, end: r.start });
                }
                start = start.max(r.end);
            }
            if k.end > start {
                keep.push(Span { start, end: k.end });
            }
        }
        keep.retain(|s| s.len() > 0.02);
        if keep.is_empty() {
            keep.push(Span { start: 0.0, end: self.source_duration.min(0.5) }); // never an empty video
        }
        Self::from_keep(keep, self.source_duration)
    }

    /// The whole source is kept, so no trimming is needed. One kept span that starts
    /// late or ends early (a cut at either end, or a single clip) still needs a trim.
    pub fn is_trivial(&self) -> bool {
        match self.keep.as_slice() {
            [] => true,
            [only] => only.start <= 1e-3 && only.end >= self.source_duration - 1e-3,
            _ => false,
        }
    }

    pub fn output_duration(&self) -> f64 {
        self.keep.iter().map(Span::len).sum()
    }

    pub fn removed(&self) -> f64 {
        self.source_duration - self.output_duration()
    }

    pub fn cut_count(&self) -> usize {
        self.keep.len().saturating_sub(1)
    }

    /// Source time shown at output time `t`.
    pub fn to_source(&self, t: f64) -> f64 {
        let i = self.out_starts.partition_point(|&s| s <= t).saturating_sub(1);
        match self.keep.get(i) {
            Some(span) => (span.start + (t - self.out_starts[i])).min(span.end),
            None => t,
        }
    }

    /// Output time at which source time `t` is shown; a time inside a cut maps to the cut point.
    pub fn from_source(&self, t: f64) -> f64 {
        let i = self.keep.partition_point(|s| s.end <= t);
        match self.keep.get(i) {
            Some(span) => self.out_starts[i] + (t - span.start).max(0.0),
            None => self.output_duration(),
        }
    }

    /// Filter graph taking `input` (e.g. `[0:v]`) to `output` with the cuts applied.
    pub fn video_graph(&self, input: &str, output: &str) -> String {
        self.graph(input, output, "", "v")
    }

    pub fn audio_graph(&self, input: &str, output: &str) -> String {
        self.graph(input, output, "a", "a")
    }

    fn graph(&self, input: &str, output: &str, prefix: &str, kind: &str) -> String {
        if self.is_trivial() {
            return format!("{input}{prefix}null{output}");
        }
        let n = self.keep.len();
        let mut g = format!("{input}{prefix}split={n}");
        for i in 0..n {
            g.push_str(&format!("[cut{kind}in{i}]"));
        }
        for (i, s) in self.keep.iter().enumerate() {
            g.push_str(&format!(
                ";[cut{kind}in{i}]{prefix}trim=start={:.3}:end={:.3},{prefix}setpts=PTS-STARTPTS[cut{kind}{i}]",
                s.start, s.end
            ));
        }
        g.push(';');
        for i in 0..n {
            g.push_str(&format!("[cut{kind}{i}]"));
        }
        let (v, a) = if kind == "v" { (1, 0) } else { (0, 1) };
        g.push_str(&format!("concat=n={n}:v={v}:a={a}{output}"));
        g
    }
}

/// What one decoding pass learned about the source (source timeline).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Analysis {
    pub silences: Vec<Span>,
    pub freezes: Vec<Span>,
    /// Times of hard visual changes (switching windows, opening a new page).
    pub scenes: Vec<f64>,
}

/// Shortest silence or freeze the analysis reports. Cuts use longer ones (`min_pause_s`);
/// splitting and chapters also value short breathing pauses.
const DETECT_MIN_S: f64 = 0.4;

impl Analysis {
    pub fn cut_plan(&self, duration: f64, s: &CutSettings) -> CutPlan {
        CutPlan::from_removable(&intersect(&self.silences, &self.freezes), duration, s)
    }
}

/// Decode the file once, finding silent audio, frozen video and scene changes.
pub fn analyze(
    input: &Path,
    audio_track: Option<usize>,
    duration: f64,
    s: &CutSettings,
    on_progress: &mut dyn FnMut(f64),
) -> Result<Analysis> {
    // Small frames are plenty to see whether the screen changes; a blinking caret is below the threshold.
    let mut graph = format!("[0:v]scale=480:-2,freezedetect=n=0.003:d={DETECT_MIN_S},scdet=threshold=12");
    if let Some(t) = audio_track {
        graph.push_str(&format!(";[0:a:{t}]silencedetect=n={}dB:d={DETECT_MIN_S}", s.silence_db));
    }
    let args: Vec<String> = vec![
        "-hide_banner".into(), "-nostats".into(), "-progress".into(), "pipe:1".into(),
        "-i".into(), ffmpeg::path_arg(input)?,
        "-filter_complex".into(), graph, "-f".into(), "null".into(), "-".into(),
    ];
    let log = ffmpeg::run_with_progress(&args, None, duration, on_progress)?;
    Ok(parse_analysis(&log, duration))
}

fn parse_analysis(log: &str, duration: f64) -> Analysis {
    let scenes = log
        .lines()
        .filter_map(|l| l.split("lavfi.scd.time:").nth(1)?.split_whitespace().next()?.trim_end_matches(',').parse::<f64>().ok())
        .collect();
    Analysis {
        silences: parse_spans(log, "silence_start:", "silence_end:", duration),
        freezes: parse_spans(log, "freeze_start:", "freeze_end:", duration),
        scenes,
    }
}
/// Pair up `start`/`end` markers in ffmpeg's log. A start without an end runs to the end of the file.
fn parse_spans(log: &str, start_key: &str, end_key: &str, duration: f64) -> Vec<Span> {
    let value = |line: &str, key: &str| -> Option<f64> {
        let rest = &line[line.find(key)? + key.len()..];
        rest.split_whitespace().next()?.parse().ok()
    };
    let mut spans = Vec::new();
    let mut open: Option<f64> = None;
    for line in log.lines() {
        if let Some(v) = value(line, start_key) {
            open = Some(v.max(0.0));
        } else if let (Some(v), Some(a)) = (value(line, end_key), open) {
            spans.push(Span { start: a, end: v.min(duration) });
            open = None;
        }
    }
    if let Some(a) = open {
        spans.push(Span { start: a, end: duration });
    }
    spans
}

fn intersect(a: &[Span], b: &[Span]) -> Vec<Span> {
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() && j < b.len() {
        let (s, e) = (a[i].start.max(b[j].start), a[i].end.min(b[j].end));
        if e > s {
            out.push(Span { start: s, end: e });
        }
        if a[i].end < b[j].end { i += 1 } else { j += 1 }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_cuts_come_out_of_the_kept_spans() {
        let p = CutPlan::from_removable(&[Span { start: 3.0, end: 6.0 }], 10.0, &CutSettings::default()); // keeps 0-3.3, 5.7-10
        let q = p.without(&[Span { start: 0.0, end: 1.0 }, Span { start: 8.0, end: 10.0 }]);
        assert_eq!(q.keep, vec![Span { start: 1.0, end: 3.3 }, Span { start: 5.7, end: 8.0 }]);
        assert!((q.output_duration() - 4.6).abs() < 1e-9);
        assert!((q.to_source(0.0) - 1.0).abs() < 1e-9);
    }

    fn sp(start: f64, end: f64) -> Span {
        Span { start, end }
    }

    #[test]
    fn one_span_that_is_not_the_whole_source_still_trims() {
        assert!(CutPlan::none(10.0).is_trivial());
        // Cutting the first seconds (or keeping one clip) leaves one span: it must be trimmed.
        let head = CutPlan::none(10.0).without(&[sp(0.0, 3.0)]);
        assert_eq!(head.keep, vec![sp(3.0, 10.0)]);
        assert!(!head.is_trivial());
        assert!(head.video_graph("[0:v]", "[x]").contains("trim=start=3.000:end=10.000"), "{}", head.video_graph("[0:v]", "[x]"));
        assert!(!CutPlan::none(10.0).without(&[sp(8.0, 10.0)]).is_trivial());
    }

    #[test]
    fn parses_ffmpeg_markers() {
        let log = "[silencedetect @ 0x1] silence_start: 2.5\n\
                   [silencedetect @ 0x1] silence_end: 6 | silence_duration: 3.5\n\
                   [freezedetect @ 0x2] lavfi.freezedetect.freeze_start: 3\n\
                   [freezedetect @ 0x2] lavfi.freezedetect.freeze_duration: 2\n\
                   [freezedetect @ 0x2] lavfi.freezedetect.freeze_end: 5\n\
                   [silencedetect @ 0x1] silence_start: 9\n";
        assert_eq!(parse_spans(log, "silence_start:", "silence_end:", 12.0), vec![sp(2.5, 6.0), sp(9.0, 12.0)]);
        assert_eq!(parse_spans(log, "freeze_start:", "freeze_end:", 12.0), vec![sp(3.0, 5.0)]);
    }

    #[test]
    fn parses_scene_changes() {
        let log = "[Parsed_scdet_2 @ 0x1] lavfi.scd.score: 15.625, lavfi.scd.time: 3\n[Parsed_scdet_2 @ 0x1] lavfi.scd.score: 40.1, lavfi.scd.time: 12.5\n";
        assert_eq!(parse_analysis(log, 20.0).scenes, vec![3.0, 12.5]);
    }

    #[test]
    fn only_silent_and_frozen_is_removable() {
        let silences = [sp(2.0, 6.0), sp(9.0, 12.0)];
        let freezes = [sp(3.0, 5.0), sp(5.5, 10.0)];
        assert_eq!(intersect(&silences, &freezes), vec![sp(3.0, 5.0), sp(5.5, 6.0), sp(9.0, 10.0)]);
    }

    #[test]
    fn plan_keeps_padding_and_maps_time() {
        let s = CutSettings { silence_db: -38.0, min_pause_s: 1.2, keep_pad_s: 0.3 };
        let p = CutPlan::from_removable(&[sp(3.0, 5.0), sp(5.5, 6.0), sp(8.0, 10.0)], 12.0, &s);
        assert_eq!(p.keep, vec![sp(0.0, 3.3), sp(4.7, 8.3), sp(9.7, 12.0)]);
        assert_eq!(p.cut_count(), 2);
        assert!((p.removed() - 2.8).abs() < 1e-9);
        assert!((p.to_source(1.0) - 1.0).abs() < 1e-9);
        assert!((p.to_source(3.3) - 4.7).abs() < 1e-9);
        assert!((p.to_source(6.9) - 9.7).abs() < 1e-9);
        assert!((p.to_source(7.4) - 10.2).abs() < 1e-9);
        // Back again; a time inside the first cut lands on the cut point.
        assert!((p.from_source(10.2) - 7.4).abs() < 1e-9);
        assert!((p.from_source(4.0) - 3.3).abs() < 1e-9);
        assert!((p.from_source(20.0) - p.output_duration()).abs() < 1e-9);
    }

    #[test]
    fn graphs() {
        assert_eq!(CutPlan::none(5.0).video_graph("[0:v]", "[x]"), "[0:v]null[x]");
        let p = CutPlan::from_keep(vec![sp(0.0, 1.0), sp(2.0, 3.0)], 3.0);
        let a = p.audio_graph("[0:a:0]", "[ac]");
        assert!(a.starts_with("[0:a:0]asplit=2[cutain0][cutain1];[cutain0]atrim=start=0.000:end=1.000,asetpts=PTS-STARTPTS[cuta0]"));
        assert!(a.ends_with("[cuta0][cuta1]concat=n=2:v=0:a=1[ac]"));
    }
}

//! Natural boundaries in a tutorial (ends of sentences, pauses, screen changes),
//! used to split long videos into parts and to draft YouTube chapters.
//! All times here are on the *output* timeline (after dead-air cuts).

use std::fmt::Write as _;

use serde::Serialize;

use crate::captions::{Line, Word};
use crate::cuts::{Analysis, CutPlan};

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Boundary {
    pub t: f64,
    /// Roughly 0..3: a sentence end with a long pause at a screen change scores highest.
    pub strength: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Chapter {
    pub start: f64,
    pub title: String,
}

fn words(lines: &[Line]) -> Vec<&Word> {
    lines.iter().flat_map(|l| l.words.iter()).collect()
}

fn ends_sentence(w: &Word) -> bool {
    w.text.ends_with(['.', '?', '!'])
}

/// Collect candidate boundaries from captions, silences and scene changes, merging
/// ones that coincide (a pause *at* a screen change is a stronger boundary than either).
pub fn candidates(lines: Option<&[Line]>, analysis: Option<&Analysis>, cuts: &CutPlan) -> Vec<Boundary> {
    let mut c: Vec<Boundary> = Vec::new();
    // Silences on the output timeline: (start, end, source length).
    let silences: Vec<(f64, f64, f64)> = analysis
        .map(|a| a.silences.iter().filter(|s| s.len() >= 0.4).map(|s| (cuts.from_source(s.start), cuts.from_source(s.end), s.len())).collect())
        .unwrap_or_default();
    let mut used = vec![false; silences.len()];
    if let Some(lines) = lines {
        let w = words(lines);
        for pair in w.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let mut gap = (b.start - a.end).max(0.0);
            let mut t = (a.end + b.start) / 2.0;
            if ends_sentence(a) {
                // Whisper stretches words over pauses ("automatically." ends where "Building"
                // starts, though a 2 s pause sits inside "Building"). The audio knows better:
                // move the boundary into a silence that overlaps the end of a / the next word.
                let (lo, hi) = (a.end - 1.0, b.end.max(b.start + 0.5));
                let near = silences
                    .iter()
                    .enumerate()
                    .filter(|(i, s)| !used[*i] && s.1 >= lo && s.0 <= hi)
                    .min_by(|x, y| ((x.1 .0 + x.1 .1) / 2.0 - t).abs().total_cmp(&((y.1 .0 + y.1 .1) / 2.0 - t).abs()));
                if let Some((i, s)) = near {
                    used[i] = true;
                    t = (s.0 + s.1) / 2.0;
                    gap = gap.max(s.1 - s.0);
                    c.push(Boundary { t, strength: 1.0 + gap.min(2.0) + 0.25 * (0.4 + 0.3 * s.2.min(3.0)) });
                    continue;
                }
                c.push(Boundary { t, strength: 1.0 + gap.min(2.0) });
            } else if gap >= 0.5 {
                c.push(Boundary { t, strength: 0.6 * gap.min(2.0) });
            }
        }
    }
    for (_, s) in silences.iter().enumerate().filter(|(i, _)| !used[*i]) {
        c.push(Boundary { t: (s.0 + s.1) / 2.0, strength: 0.4 + 0.3 * s.2.min(3.0) });
    }
    if let Some(a) = analysis {
        for &t in &a.scenes {
            c.push(Boundary { t: cuts.from_source(t), strength: 0.8 });
        }
    }
    merge(c)
}

fn merge(mut c: Vec<Boundary>) -> Vec<Boundary> {
    c.sort_by(|a, b| a.t.total_cmp(&b.t));
    let mut out: Vec<Boundary> = Vec::new();
    for b in c {
        match out.last_mut() {
            Some(last) if b.t - last.t <= 0.75 => {
                let (strong, weak) = if b.strength > last.strength { (b, *last) } else { (*last, b) };
                *last = Boundary { t: strong.t, strength: strong.strength + 0.25 * weak.strength };
            }
            _ => out.push(b),
        }
    }
    out
}

const MIN_PART_S: f64 = 20.0;

/// Where to cut a `duration`-long video so no part exceeds `max_part` seconds.
/// Parts come out about equal, each cut snapped to the best nearby boundary.
pub fn split_points(duration: f64, max_part: f64, cands: &[Boundary]) -> Vec<f64> {
    if duration <= max_part {
        return Vec::new();
    }
    let n = (duration / max_part).ceil() as usize;
    let target = duration / n as f64;
    let mut points = Vec::with_capacity(n - 1);
    let mut prev = 0.0;
    for k in 1..n {
        let ideal = k as f64 * target;
        let remaining_parts = (n - k) as f64;
        // Stay near the ideal, keep this part within limits, and leave the rest coverable.
        let lo = (ideal - 0.3 * target).max(prev + MIN_PART_S).max(duration - remaining_parts * max_part);
        let hi = (ideal + 0.2 * target).min(prev + max_part).min(duration - MIN_PART_S);
        let best = cands
            .iter()
            .filter(|b| b.t >= lo && b.t <= hi)
            .max_by(|a, b| score(a, ideal, target).total_cmp(&score(b, ideal, target)));
        let t = best.map_or(ideal.clamp(lo, hi.max(lo)), |b| b.t);
        points.push(t);
        prev = t;
    }
    points
}

fn score(b: &Boundary, ideal: f64, target: f64) -> f64 {
    b.strength - 1.5 * (b.t - ideal).abs() / target
}

/// Draft chapters: the strongest boundaries at least `min_gap` apart, titled with the
/// first words spoken after each. YouTube needs at least 3 chapters, so fewer gives none.
pub fn chapters(duration: f64, cands: &[Boundary], lines: Option<&[Line]>, min_gap: f64) -> Vec<Chapter> {
    let mut strong: Vec<&Boundary> = cands.iter().filter(|b| b.strength >= 1.2).collect();
    strong.sort_by(|a, b| b.strength.total_cmp(&a.strength));
    let mut starts: Vec<f64> = Vec::new();
    for b in strong {
        let fits = b.t >= min_gap && duration - b.t >= min_gap / 2.0 && starts.iter().all(|&s| (s - b.t).abs() >= min_gap);
        if fits {
            starts.push(b.t);
        }
    }
    if starts.len() < 2 {
        return Vec::new();
    }
    starts.push(0.0);
    starts.sort_by(f64::total_cmp);
    starts
        .iter()
        .enumerate()
        .map(|(i, &t)| Chapter {
            start: t,
            title: lines.and_then(|l| title_at(l, t)).unwrap_or_else(|| if i == 0 { "Intro".into() } else { format!("Chapter {}", i + 1) }),
        })
        .collect()
}

/// The first few words spoken from `t`, up to the end of that sentence.
pub(crate) fn title_at(lines: &[Line], t: f64) -> Option<String> {
    let w = words(lines);
    let mut first = w.iter().position(|w| w.start >= t - 0.1)?;
    // Whisper may start the sentence's first word before the pause the boundary sits in:
    // step back to just after the previous sentence end if that is close by.
    if let Some(prev_end) = w[..first].iter().rposition(|x| ends_sentence(x)) {
        if prev_end + 1 < first && t - w[prev_end].end <= 3.0 {
            first = prev_end + 1;
        }
    }
    let mut out: Vec<&str> = Vec::new();
    for word in &w[first..] {
        out.push(word.text.as_str());
        if out.len() >= 6 || ends_sentence(word) || word.text.ends_with([',', ':', ';']) {
            break;
        }
    }
    // Don't end on a dangling filler word: "Installing rustup on Windows is the" -> "Installing rustup on Windows".
    const FILLER: [&str; 22] = ["is", "are", "was", "the", "a", "an", "to", "of", "in", "on", "and", "with", "for", "how", "from", "we", "will", "you", "it", "that", "this", "at"];
    while out.len() > 2 && FILLER.contains(&out[out.len() - 1].trim_end_matches(|c: char| !c.is_alphanumeric()).to_lowercase().as_str()) {
        out.pop();
    }
    let mut title = out.join(" ").trim_end_matches(|c: char| !c.is_alphanumeric()).to_owned();
    if let Some(f) = title.get(..1) {
        title = f.to_uppercase() + &title[1..];
    }
    (!title.is_empty()).then_some(title)
}

pub fn timestamp(t: f64) -> String {
    let s = t.max(0.0).floor() as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// Paste-ready for a YouTube description.
pub fn youtube_description(chapters: &[Chapter]) -> String {
    chapters.iter().map(|c| format!("{} {}\n", timestamp(c.start), c.title)).collect()
}

/// FFmpeg metadata file that embeds the chapters in the MP4.
pub fn ffmetadata(chapters: &[Chapter], duration: f64) -> String {
    let mut s = String::from(";FFMETADATA1\n");
    for (i, c) in chapters.iter().enumerate() {
        let end = chapters.get(i + 1).map_or(duration, |n| n.start);
        let title = c.title.replace(['=', ';', '#', '\\', '\n'], " ");
        let _ = write!(s, "[CHAPTER]\nTIMEBASE=1/1000\nSTART={}\nEND={}\ntitle={title}\n", (c.start * 1000.0) as u64, (end * 1000.0) as u64);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::captions::{Grouping, group};
    use crate::cuts::Span;

    fn w(start: f64, end: f64, text: &str) -> Word {
        Word { start, end, text: text.into() }
    }

    fn b(t: f64, strength: f64) -> Boundary {
        Boundary { t, strength }
    }

    #[test]
    fn sentence_ends_beat_plain_gaps_and_coincidences_merge() {
        let lines = group(
            &[w(0.0, 1.0, "Install"), w(1.0, 2.0, "Rust."), w(3.5, 4.0, "Then"), w(5.0, 5.5, "open"), w(5.5, 6.0, "VS"), w(6.0, 6.5, "Code.")],
            Grouping::default(),
        );
        let analysis = Analysis { scenes: vec![2.9], ..Default::default() };
        let c = candidates(Some(&lines), Some(&analysis), &CutPlan::none(10.0));
        // "Rust." + 1.5 s pause (2.5) merged with the scene change at 2.9 (+0.2).
        assert_eq!(c.len(), 2);
        assert!((c[0].t - 2.75).abs() < 1e-9 && (c[0].strength - 2.7).abs() < 1e-9, "{c:?}");
        // Plain 1 s gap after "Then".
        assert!((c[1].t - 4.5).abs() < 1e-9 && (c[1].strength - 0.6).abs() < 1e-9);
    }

    #[test]
    fn sentence_end_snaps_to_silence_whisper_stretched_over() {
        // Whisper: "automatically." ends at 89.06 and "Building" spans the real 2 s pause.
        let lines = group(&[w(88.0, 89.06, "automatically."), w(89.06, 91.9, "Building"), w(91.9, 92.2, "a")], Grouping::default());
        let analysis = Analysis { silences: vec![Span { start: 89.8, end: 91.8 }], ..Default::default() };
        let c = candidates(Some(&lines), Some(&analysis), &CutPlan::none(100.0));
        assert_eq!(c.len(), 1, "{c:?}");
        // At the silence, scored like a sentence end with a 2 s pause (+ the silence's share).
        assert!((c[0].t - 90.8).abs() < 1e-9 && (c[0].strength - 3.25).abs() < 1e-9, "{c:?}");
        // The title still starts with "Building", which Whisper began before the pause.
        assert_eq!(title_at(&lines, c[0].t).as_deref(), Some("Building a"));
    }

    #[test]
    fn silences_map_through_cuts() {
        let cuts = CutPlan::from_removable(&[Span { start: 10.0, end: 20.0 }], 60.0, &Default::default());
        let analysis = Analysis { silences: vec![Span { start: 30.0, end: 31.0 }], ..Default::default() };
        let c = candidates(None, Some(&analysis), &cuts);
        // 9.4 s were removed before it.
        assert!((c[0].t - (30.5 - 9.4)).abs() < 1e-9, "{c:?}");
    }

    #[test]
    fn short_video_is_not_split() {
        assert!(split_points(170.0, 180.0, &[]).is_empty());
    }

    #[test]
    fn splits_snap_to_strong_boundaries_and_respect_limits() {
        // 10 minutes, 3-minute parts -> 4 parts of ~150 s. Boundaries near 150/300/450.
        let cands = [b(140.0, 2.5), b(152.0, 0.5), b(310.0, 2.0), b(420.0, 0.3)];
        let p = split_points(600.0, 180.0, &cands);
        assert_eq!(p.len(), 3);
        assert_eq!(p[0], 140.0); // strong sentence end beats a weak gap closer to the ideal
        assert_eq!(p[1], 310.0);
        // Every part within limits.
        let mut prev = 0.0;
        for &t in p.iter().chain([600.0].iter()) {
            assert!(t - prev <= 180.0 + 1e-9 && t - prev >= MIN_PART_S, "{p:?}");
            prev = t;
        }
    }

    #[test]
    fn no_candidates_means_even_split() {
        let p = split_points(500.0, 180.0, &[]);
        assert_eq!(p.len(), 2);
        assert!((p[0] - 500.0 / 3.0).abs() < 1e-6);
    }

    #[test]
    fn chapters_from_strong_boundaries_with_titles() {
        let mut ws = vec![w(0.0, 0.5, "Welcome"), w(0.5, 1.0, "back.")];
        ws.extend([w(100.0, 100.5, "Installing"), w(100.5, 101.0, "rustup"), w(101.0, 101.5, "on"), w(101.5, 102.0, "Windows.")]);
        ws.extend(["now", "we", "write", "some", "code", "together", "today."].iter().enumerate().map(|(i, t)| w(170.0 + i as f64 * 0.5, 170.4 + i as f64 * 0.5, t)));
        ws.push(w(260.0, 260.5, "Deploy."));
        let lines = group(&ws, Grouping::default());
        // 30 s is too early; 69 s is within 60 s of the stronger 100 s; the rest fit.
        let cands = [b(30.0, 3.0), b(99.5, 2.9), b(69.0, 2.5), b(169.5, 2.0), b(259.5, 1.5), b(200.0, 1.0)];
        let ch = chapters(300.0, &cands, Some(&lines), 60.0);
        let got: Vec<(f64, &str)> = ch.iter().map(|c| (c.start, c.title.as_str())).collect();
        assert_eq!(
            got,
            vec![(0.0, "Welcome back"), (99.5, "Installing rustup on Windows"), (169.5, "Now we write some code together"), (259.5, "Deploy")]
        );
    }
    #[test]
    fn chapter_titles_and_formats() {
        let lines = group(&[w(70.0, 70.5, "installing"), w(70.5, 71.0, "rustup"), w(71.0, 71.5, "on"), w(71.5, 72.0, "Windows.")], Grouping::default());
        assert_eq!(title_at(&lines, 69.0).as_deref(), Some("Installing rustup on Windows"));
        let lines = group(&[w(1.0, 1.2, "Adding"), w(1.2, 1.4, "dependencies"), w(1.4, 1.6, "from"), w(1.6, 1.8, "crates.io"), w(1.8, 2.0, "is"), w(2.0, 2.2, "how")], Grouping::default());
        assert_eq!(title_at(&lines, 0.0).as_deref(), Some("Adding dependencies from crates.io"));
        let ch = vec![Chapter { start: 0.0, title: "Intro".into() }, Chapter { start: 3725.0, title: "Deploy".into() }];
        assert_eq!(youtube_description(&ch), "0:00 Intro\n1:02:05 Deploy\n");
        let meta = ffmetadata(&ch, 4000.0);
        assert!(meta.starts_with(";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=3725000\ntitle=Intro\n"));
    }

    #[test]
    fn too_few_chapters_gives_none() {
        assert!(chapters(300.0, &[b(120.0, 2.0)], None, 60.0).is_empty());
    }
}

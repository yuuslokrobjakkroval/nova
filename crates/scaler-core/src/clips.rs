//! Auto clips: the best self-contained moments of a long recording, each exported as a
//! short vertical video of its own.
//!
//! Two sources: Claude reads the transcript (only the words, never the picture or the
//! sound) and picks the moments that stand alone; and the clip hotkey marks moments while
//! recording ("the last 30 s were good"). Both are snapped to natural breaks (parts.rs).
//! All times here are on the output timeline (after dead-air and editor cuts), like parts.rs.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::captions::Line;
use crate::error::{Error, Result};
use crate::parts::{self, Boundary};

/// The model that picks the clips.
pub const MODEL: &str = "claude-opus-5-5";
const API_URL: &str = "https://api.anthropic.com/v1/messages";
const API_VERSION: &str = "2026-10-21";
/// Lets the API re-run a declined request on another model by itself.
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClipSource {
    /// Picked by Claude from the transcript.
    Ai,
    /// Marked with the clip hotkey while recording.
    Marked,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub start: f64,
    pub end: f64,
    /// Shown at the top of the clip.
    pub title: String,
    /// 1-10: how likely a stranger watches it to the end. Marked clips get 10: you chose them.
    pub score: u8,
    /// Why it works, in a sentence (empty for marked clips).
    pub reason: String,
    pub source: ClipSource,
}

impl Clip {
    pub fn len(&self) -> f64 {
        self.end - self.start
    }

    fn overlaps(&self, o: &Clip) -> bool {
        self.start < o.end && o.start < self.end
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ClipSettings {
    /// At most this many clips picked by Claude (marked clips come on top).
    pub count: usize,
    pub min_s: f64,
    pub max_s: f64,
    /// A marked clip is the moment this many seconds before the hotkey press.
    pub replay_s: f64,
}

impl Default for ClipSettings {
    fn default() -> Self {
        ClipSettings { count: 3, min_s: 20.0, max_s: 60.0, replay_s: 30.0 }
    }
}

impl ClipSettings {
    pub fn validate(&self) -> Result<()> {
        if self.count > 10 {
            return Err(Error::Invalid("at most 10 clips".into()));
        }
        if self.min_s < 5.0 || self.max_s < self.min_s + 5.0 || self.max_s > 180.0 {
            return Err(Error::Invalid("clips must be at least 5 s, at most 180 s, and the longest 5 s more than the shortest".into()));
        }
        if !(5.0..=180.0).contains(&self.replay_s) {
            return Err(Error::Invalid("the clip hotkey keeps between 5 and 180 s".into()));
        }
        Ok(())
    }
}

// ---- transcript -------------------------------------------------------------------

/// A sentence of the transcript: the unit clips start and end on.
#[derive(Debug, Clone, PartialEq)]
pub struct Sentence {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// The transcript in sentences: split at sentence ends, at long pauses, and every 40
/// words (speech without punctuation still needs places to cut).
pub fn sentences(lines: &[Line]) -> Vec<Sentence> {
    let words: Vec<_> = lines.iter().flat_map(|l| l.words.iter()).collect();
    let mut out = Vec::new();
    let mut cur: Vec<&str> = Vec::new();
    let mut start = 0.0;
    for (i, w) in words.iter().enumerate() {
        if cur.is_empty() {
            start = w.start;
        }
        cur.push(w.text.as_str());
        let gap = words.get(i + 1).map_or(f64::INFINITY, |n| n.start - w.end);
        if w.text.ends_with(['.', '?', '!']) || gap >= 1.2 || cur.len() >= 40 {
            out.push(Sentence { start, end: w.end, text: cur.join(" ") });
            cur.clear();
        }
    }
    out
}

/// One sentence per line, numbered, with its time: `S12 [3:05-3:09] Then run cargo build.`
fn transcript(sentences: &[Sentence]) -> String {
    let mut s = String::new();
    for (i, x) in sentences.iter().enumerate() {
        let _ = writeln!(s, "S{i} [{}-{}] {}", parts::timestamp(x.start), parts::timestamp(x.end.ceil()), x.text);
    }
    s
}

// ---- asking Claude --------------------------------------------------------------------

/// The API key: `ANTHROPIC_API_KEY`, or the one saved in the app (`key_path`).
pub fn api_key() -> Option<String> {
    std::env::var("ANTHROPIC_API_KEY")
        .ok()
        .or_else(|| std::fs::read_to_string(key_path()).ok())
        .map(|k| k.trim().to_owned())
        .filter(|k| !k.is_empty())
}

/// `%LOCALAPPDATA%\scaler\anthropic-key.txt`, where the desktop app keeps the key.
pub fn key_path() -> PathBuf {
    crate::captions::data_dir().join("anthropic-key.txt")
}

/// One clip as Claude names it: sentence numbers, not times, so it cannot invent a moment.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Pick {
    pub first_sentence: usize,
    pub last_sentence: usize,
    pub title: String,
    pub score: i64,
    pub reason: String,
}

#[derive(Debug, Deserialize)]
struct Picks {
    clips: Vec<Pick>,
}

fn system_prompt(s: &ClipSettings) -> String {
    format!(
        "You pick clips from the transcript of a screen-recorded tutorial, to be posted on their own as vertical short videos \
(TikTok, YouTube Shorts, Reels).\n\n\
A good clip makes sense without the rest of the video. Its first sentence hooks a viewer who never saw the tutorial: a question, \
a problem, a surprising result or a clear promise. It delivers one complete idea, tip or result, and ends when that idea lands, \
never in the middle of an explanation. Leave out introductions, greetings, sign-offs and stretches that lean on what came before \
(\"as we saw\", \"now this one\"). The speaker is also doing things on screen that you cannot see; prefer moments where the words \
explain what is happening.\n\n\
The transcript lists numbered sentences with their times. Each clip runs from first_sentence to last_sentence, both included, and \
lasts between {min:.0} and {max:.0} seconds. Pick at most {count} clips that do not overlap, best first. Fewer is better than weak \
ones, and none is the right answer when nothing stands alone.\n\
- title: a hook for the top of the video, at most 8 words, in the language of the transcript, no emoji or hashtags.\n\
- score: 1 to 10, how likely a stranger watches the clip to the end.\n\
- reason: one short sentence on why it works.",
        min = s.min_s,
        max = s.max_s,
        count = s.count
    )
}

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "clips": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "first_sentence": { "type": "integer" },
                        "last_sentence": { "type": "integer" },
                        "title": { "type": "string" },
                        "score": { "type": "integer" },
                        "reason": { "type": "string" }
                    },
                    "required": ["first_sentence", "last_sentence", "title", "score", "reason"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["clips"],
        "additionalProperties": false
    })
}

/// The Messages API request. `topic`: words the user gave whisper (often the video's subject).
pub fn request_body(sentences: &[Sentence], s: &ClipSettings, topic: Option<&str>) -> Value {
    let mut user = String::new();
    if let Some(t) = topic.filter(|t| !t.trim().is_empty()) {
        let _ = writeln!(user, "Terms that come up in this video: {}\n", t.trim());
    }
    let _ = write!(user, "<transcript>\n{}</transcript>", transcript(sentences));
    json!({
        "model": MODEL,
        "max_tokens": 16000,
        "fallbacks": "default",
        "system": system_prompt(s),
        "output_config": {
            "effort": "high",
            "format": { "type": "json_schema", "schema": schema() }
        },
        "messages": [{ "role": "user", "content": user }]
    })
}

/// Ask Claude for clips. Sends the transcript text only.
pub fn ask_claude(key: &str, sentences: &[Sentence], s: &ClipSettings, topic: Option<&str>) -> Result<Vec<Pick>> {
    let body = request_body(sentences, s, topic);
    // ring, like the rest of the workspace: aws-lc (post-quantum key exchange) needs CMake to build.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let tls = ureq::tls::TlsConfig::builder().unversioned_rustls_crypto_provider(Arc::new(provider)).build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(600)))
        .http_status_as_error(false)
        .build()
        .into();
    let net = |e: ureq::Error| Error::Invalid(format!("could not reach the Claude API: {e}"));
    let mut resp = agent
        .post(API_URL)
        .header("x-api-key", key)
        .header("anthropic-version", API_VERSION)
        .header("anthropic-beta", FALLBACK_BETA)
        .header("content-type", "application/json")
        .send_json(&body)
        .map_err(net)?;
    let status = resp.status();
    let text = resp.body_mut().read_to_string().map_err(net)?;
    let v: Value = serde_json::from_str(&text).map_err(|e| Error::Parse { what: "Claude API response", detail: e.to_string() })?;
    if !status.is_success() {
        let msg = v["error"]["message"].as_str().unwrap_or("no details");
        return Err(Error::Invalid(match status.as_u16() {
            401 => format!("the Claude API key was refused ({msg})"),
            429 => format!("the Claude API is rate limiting this key; try again later ({msg})"),
            c => format!("the Claude API answered {c}: {msg}"),
        }));
    }
    parse_response(&v)
}

/// The clips in a Messages API response.
fn parse_response(v: &Value) -> Result<Vec<Pick>> {
    match v["stop_reason"].as_str() {
        Some("refusal") => return Err(Error::Invalid("Claude declined to pick clips from this transcript".into())),
        Some("max_tokens") => return Err(Error::Invalid("Claude's answer was cut off".into())),
        _ => {}
    }
    let text: String = v["content"]
        .as_array()
        .map(|blocks| blocks.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect())
        .unwrap_or_default();
    let picks: Picks = serde_json::from_str(&text).map_err(|e| Error::Parse { what: "Claude's clips", detail: e.to_string() })?;
    Ok(picks.clips)
}

// ---- placing clips ----------------------------------------------------------------------

/// The strongest break in `lo..=hi`, if any is worth cutting at.
fn best_break(cands: &[Boundary], lo: f64, hi: f64) -> Option<f64> {
    cands.iter().filter(|b| b.t >= lo && b.t <= hi && b.strength >= 0.4).max_by(|a, b| a.strength.total_cmp(&b.strength)).map(|b| b.t)
}

/// Start a little before the first word: in the pause before it when there is one.
fn snap_start(t: f64, cands: &[Boundary]) -> f64 {
    best_break(cands, t - 1.5, t + 0.05).unwrap_or(t - 0.25).clamp(0.0, t)
}

/// End a little after the last word: in the pause after it when there is one.
fn snap_end(t: f64, cands: &[Boundary], duration: f64) -> f64 {
    best_break(cands, t - 0.05, t + 1.5).unwrap_or(t + 0.4).clamp(t, duration)
}

/// Turn Claude's picks into clips: check the sentence numbers, keep each within the
/// longest length, cut at natural breaks, drop overlaps (the better one stays), and keep
/// the best `count`. Sorted by time.
pub fn place(picks: &[Pick], sentences: &[Sentence], cands: &[Boundary], duration: f64, s: &ClipSettings) -> Vec<Clip> {
    let mut clips: Vec<Clip> = Vec::new();
    for p in picks {
        let (first, mut last) = (p.first_sentence, p.last_sentence);
        if first > last || last >= sentences.len() {
            continue;
        }
        // Too long: drop sentences from the end (a little over is fine).
        while last > first && sentences[last].end - sentences[first].start > s.max_s * 1.15 {
            last -= 1;
        }
        let start = snap_start(sentences[first].start, cands);
        let end = snap_end(sentences[last].end, cands, duration);
        if end - start < s.min_s * 0.6 {
            continue;
        }
        let title = p.title.trim().trim_matches('"').to_owned();
        let title = if title.is_empty() { parts::timestamp(start) } else { title };
        clips.push(Clip { start, end, title, score: p.score.clamp(1, 10) as u8, reason: p.reason.trim().to_owned(), source: ClipSource::Ai });
    }
    let mut kept: Vec<Clip> = Vec::new();
    clips.sort_by(|a, b| b.score.cmp(&a.score));
    for c in clips {
        if kept.len() < s.count && kept.iter().all(|k| !k.overlaps(&c)) {
            kept.push(c);
        }
    }
    kept.sort_by(|a, b| a.start.total_cmp(&b.start));
    kept
}

/// Clips for the hotkey presses at `marks` (output times): the `replay_s` seconds before
/// each press, widened to whole sentences when there is a transcript.
pub fn from_marks(marks: &[f64], lines: Option<&[Line]>, cands: &[Boundary], duration: f64, s: &ClipSettings) -> Vec<Clip> {
    let sents = lines.map(sentences).unwrap_or_default();
    let mut out: Vec<Clip> = Vec::new();
    for &m in marks {
        let m = m.clamp(0.0, duration);
        let want = (m - s.replay_s).max(0.0);
        // Begin with the sentence that starts nearest the wanted start.
        let start = sents
            .iter()
            .filter(|x| (x.start - want).abs() <= 5.0 && x.start < m)
            .min_by(|a, b| (a.start - want).abs().total_cmp(&(b.start - want).abs()))
            .map_or(want, |x| snap_start(x.start, cands));
        // Finish the sentence that was being spoken at the press.
        let end = sents.iter().find(|x| x.start <= m && x.end >= m && x.end <= m + 6.0).map_or(m, |x| snap_end(x.end, cands, duration));
        if end - start < 3.0 {
            continue;
        }
        let title = lines.and_then(|l| parts::title_at(l, start)).unwrap_or_else(|| format!("Clip at {}", parts::timestamp(start)));
        let c = Clip { start, end, title, score: 10, reason: String::new(), source: ClipSource::Marked };
        // Two presses close together are one moment.
        match out.iter_mut().find(|o| o.overlaps(&c)) {
            Some(o) => {
                o.start = o.start.min(c.start);
                o.end = o.end.max(c.end);
            }
            None => out.push(c),
        }
    }
    out
}

/// Marked clips first; Claude's picks where they do not overlap one. Sorted by time.
pub fn merge(marked: Vec<Clip>, ai: Vec<Clip>) -> Vec<Clip> {
    let mut all = marked;
    for c in ai {
        if all.iter().all(|m| !m.overlaps(&c)) {
            all.push(c);
        }
    }
    all.sort_by(|a, b| a.start.total_cmp(&b.start));
    all
}

/// The clips as text, for the report and the CLI.
pub fn describe(clips: &[Clip]) -> String {
    let mut s = String::new();
    for (i, c) in clips.iter().enumerate() {
        let who = match c.source {
            ClipSource::Ai => format!("score {}", c.score),
            ClipSource::Marked => "marked".to_owned(),
        };
        let _ = writeln!(s, "{}. {} ({}-{}, {:.0} s, {who})", i + 1, c.title, parts::timestamp(c.start), parts::timestamp(c.end), c.len());
        if !c.reason.is_empty() {
            let _ = writeln!(s, "   {}", c.reason);
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::captions::{Grouping, Word, group};

    fn w(start: f64, end: f64, text: &str) -> Word {
        Word { start, end, text: text.into() }
    }

    /// Sentences of 5 words, one every 10 s: "Sentence k one two three end."
    fn talk(n: usize) -> Vec<Line> {
        let mut ws = Vec::new();
        for k in 0..n {
            let t = k as f64 * 10.0;
            ws.push(w(t, t + 1.0, &format!("Sentence{k}")));
            for (i, x) in ["one", "two", "three"].iter().enumerate() {
                ws.push(w(t + 1.0 + i as f64, t + 2.0 + i as f64, x));
            }
            ws.push(w(t + 4.0, t + 5.0, "end."));
        }
        group(&ws, Grouping::default())
    }

    fn pick(first: usize, last: usize, score: i64) -> Pick {
        Pick { first_sentence: first, last_sentence: last, title: format!("\"Clip {first}\""), score, reason: " because ".into() }
    }

    #[test]
    fn sentences_split_at_ends_and_pauses() {
        let lines = group(&[w(0.0, 0.5, "Hello"), w(0.5, 1.0, "there."), w(1.1, 1.5, "Now"), w(1.5, 2.0, "wait"), w(4.0, 4.5, "done")], Grouping::default());
        let s = sentences(&lines);
        let texts: Vec<&str> = s.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(texts, vec!["Hello there.", "Now wait", "done"]);
        assert_eq!((s[1].start, s[1].end), (1.1, 2.0));
        assert!(transcript(&s).starts_with("S0 [0:00-0:01] Hello there.\nS1 [0:01-0:02] Now wait\n"));
    }

    #[test]
    fn request_asks_for_structured_clips() {
        let s = sentences(&talk(3));
        let body = request_body(&s, &ClipSettings::default(), Some("Rust, Cargo"));
        assert_eq!(body["model"], MODEL);
        assert_eq!(body["fallbacks"], "default");
        assert_eq!(body["output_config"]["format"]["type"], "json_schema");
        assert_eq!(body["output_config"]["format"]["schema"]["properties"]["clips"]["items"]["additionalProperties"], false);
        let user = body["messages"][0]["content"].as_str().unwrap();
        assert!(user.starts_with("Terms that come up in this video: Rust, Cargo"));
        assert!(user.contains("S2 [0:20-0:25] Sentence2 one two three end."), "{user}");
        assert!(body["system"].as_str().unwrap().contains("between 20 and 60 seconds"));
    }

    #[test]
    fn parses_answers_refusals_and_cutoffs() {
        let ok = json!({
            "stop_reason": "end_turn",
            "content": [
                { "type": "thinking", "thinking": "" },
                { "type": "text", "text": "{\"clips\":[{\"first_sentence\":1,\"last_sentence\":4,\"title\":\"Fix it fast\",\"score\":8,\"reason\":\"Clear payoff.\"}]}" }
            ]
        });
        assert_eq!(parse_response(&ok).unwrap(), vec![Pick { first_sentence: 1, last_sentence: 4, title: "Fix it fast".into(), score: 8, reason: "Clear payoff.".into() }]);
        assert!(parse_response(&json!({ "stop_reason": "refusal", "content": [] })).unwrap_err().to_string().contains("declined"));
        assert!(parse_response(&json!({ "stop_reason": "max_tokens", "content": [] })).is_err());
    }

    #[test]
    fn picks_are_checked_trimmed_snapped_and_ranked() {
        let s = sentences(&talk(20)); // 200 s, sentences at 0, 10, 20, ...
        let cands = [Boundary { t: 19.5, strength: 2.0 }, Boundary { t: 75.5, strength: 2.0 }];
        let settings = ClipSettings { count: 2, ..ClipSettings::default() };
        let picks = [
            pick(2, 7, 6),   // 20-75 s: starts in the pause at 19.5, ends in the one at 75.5
            pick(5, 9, 9),   // overlaps the first but scores higher: it wins
            pick(12, 30, 7), // past the end of the transcript
            pick(14, 14, 9), // 5 s: too short
            pick(10, 19, 5), // 100-195 s: trimmed to fit 60 s (+15%)
            pick(16, 3, 9),  // backwards
        ];
        let clips = place(&picks, &s, &cands, 200.0, &settings);
        assert_eq!(clips.len(), 2, "{clips:?}");
        assert_eq!((clips[0].start, clips[0].end), (49.75, 95.4));
        assert_eq!(clips[0].title, "Clip 5");
        assert_eq!(clips[0].reason, "because");
        assert_eq!(clips[1].start, 99.75);
        assert!(clips[1].len() <= 60.0 * 1.15 + 1.0, "{:?}", clips[1]);
        // With room for three, the first pick still loses to the one it overlaps.
        let three = place(&picks, &s, &cands, 200.0, &ClipSettings { count: 3, ..settings });
        assert!(three.iter().all(|c| c.start != 19.5));
    }

    #[test]
    fn marks_become_whole_sentence_clips() {
        let lines = talk(10);
        let s = ClipSettings { replay_s: 30.0, ..ClipSettings::default() };
        // Pressed at 62 s, mid-sentence: from the sentence at 30 s to the end of the one at 60 s.
        let c = from_marks(&[62.0], Some(&lines), &[], 100.0, &s);
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].start, c[0].end), (29.75, 65.4));
        assert_eq!(c[0].source, ClipSource::Marked);
        assert!(c[0].title.starts_with("Sentence3"), "{}", c[0].title);
        // Two presses close together: one clip. No transcript: the raw seconds.
        let c = from_marks(&[50.0, 55.0], None, &[], 100.0, &s);
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].start, c[0].end), (20.0, 55.0));
        assert_eq!(c[0].title, "Clip at 0:20");
        // Pressed in the first seconds: from the start.
        assert_eq!(from_marks(&[10.0], None, &[], 100.0, &s)[0].start, 0.0);
    }

    #[test]
    fn marked_clips_win_over_overlapping_picks() {
        let clip = |start: f64, end: f64, source| Clip { start, end, title: String::new(), score: 5, reason: String::new(), source };
        let all = merge(vec![clip(50.0, 80.0, ClipSource::Marked)], vec![clip(10.0, 40.0, ClipSource::Ai), clip(70.0, 100.0, ClipSource::Ai)]);
        let spans: Vec<(f64, f64)> = all.iter().map(|c| (c.start, c.end)).collect();
        assert_eq!(spans, vec![(10.0, 40.0), (50.0, 80.0)]);
    }

    #[test]
    fn settings_are_checked() {
        assert!(ClipSettings::default().validate().is_ok());
        assert!(ClipSettings { max_s: 22.0, ..ClipSettings::default() }.validate().is_err());
        assert!(ClipSettings { count: 50, ..ClipSettings::default() }.validate().is_err());
    }
}

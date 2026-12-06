//! English captions with whisper.cpp (`whisper-cli`, run as a subprocess like ffmpeg),
//! grouped into short TikTok-style lines and written as SRT or styled ASS.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::ffmpeg;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Word {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// One caption on screen: a few words shown together.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Line {
    pub words: Vec<Word>,
}

impl Line {
    pub fn start(&self) -> f64 {
        self.words.first().map_or(0.0, |w| w.start)
    }
    pub fn end(&self) -> f64 {
        self.words.last().map_or(0.0, |w| w.end)
    }
    pub fn text(&self) -> String {
        self.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
    }
}

#[derive(Debug, Clone)]
pub struct Whisper {
    /// whisper-cli builds to try in order (GPU first, CPU fallback).
    pub exes: Vec<PathBuf>,
    pub model: PathBuf,
}

/// `%LOCALAPPDATA%\scaler` on Windows, `~/.local/share/scaler` elsewhere.
pub fn data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("scaler")
}

/// Find whisper-cli and a model. `SCALER_WHISPER_CLI` overrides the program.
pub fn locate(model: Option<&Path>) -> Result<Whisper> {
    let exe_name = if cfg!(windows) { "whisper-cli.exe" } else { "whisper-cli" };
    let mut exes = Vec::new();
    if let Some(p) = std::env::var_os("SCALER_WHISPER_CLI") {
        exes.push(PathBuf::from(p));
    }
    for flavour in ["whisper-cuda", "whisper-cpu"] {
        let dir = data_dir().join("tools").join(flavour);
        for candidate in [dir.join(exe_name), dir.join("Release").join(exe_name), dir.join("bin").join(exe_name)] {
            if candidate.is_file() {
                exes.push(candidate);
                break;
            }
        }
    }
    if exes.is_empty() {
        exes.push(PathBuf::from(exe_name)); // rely on PATH
    }

    let model = match model {
        Some(m) if m.is_file() => m.to_path_buf(),
        Some(m) => return Err(Error::Invalid(format!("whisper model not found: {}", m.display()))),
        None => default_model().ok_or_else(|| {
            Error::Invalid(format!(
                "no whisper model found in {}; download ggml-medium.en.bin there or pass --whisper-model",
                data_dir().join("models").display()
            ))
        })?,
    };
    Ok(Whisper { exes, model })
}

fn default_model() -> Option<PathBuf> {
    let dir = data_dir().join("models");
    let preferred = dir.join("ggml-medium.en.bin");
    if preferred.is_file() {
        return Some(preferred);
    }
    let mut found: Vec<PathBuf> = std::fs::read_dir(&dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("ggml-") && n.ends_with(".bin")))
        .collect();
    found.sort();
    found.pop()
}

/// `ggml-medium.en.bin` -> `medium.en`, the name whisper-cli's DTW alignment expects.
fn dtw_preset(model: &Path) -> Option<String> {
    let name = model.file_name()?.to_str()?;
    let preset = name.strip_prefix("ggml-")?.strip_suffix(".bin")?;
    const KNOWN: [&str; 10] = ["tiny.en", "tiny", "base.en", "base", "small.en", "small", "medium.en", "medium", "large-v2", "large-v3"];
    KNOWN.contains(&preset).then(|| preset.to_owned())
}

/// Transcribe a 16 kHz mono WAV into timed words. `prompt` can list jargon
/// ("Rust, Cargo, Kubernetes") so whisper spells it right.
pub fn transcribe(
    w: &Whisper,
    wav: &Path,
    workdir: &Path,
    prompt: Option<&str>,
    on_progress: &mut dyn FnMut(f64),
    on_warning: &mut dyn FnMut(String),
) -> Result<Vec<Word>> {
    let out_base = workdir.join("transcript");
    let mut args: Vec<String> = vec![
        "-m".into(), ffmpeg::path_arg(&w.model)?,
        "-f".into(), ffmpeg::path_arg(wav)?,
        "-l".into(), "en".into(),
        // One word per segment gives word-level timing.
        "-ml".into(), "1".into(), "-sow".into(),
        "-oj".into(), "-of".into(), ffmpeg::path_arg(&out_base)?,
        "-pp".into(), "-np".into(),
    ];
    if let Some(p) = dtw_preset(&w.model) {
        args.extend(["-dtw".into(), p]);
    }
    if let Some(p) = prompt.filter(|p| !p.trim().is_empty()) {
        args.extend(["--prompt".into(), p.to_owned()]);
    }

    let mut last_err = None;
    for (i, exe) in w.exes.iter().enumerate() {
        let result = ffmpeg::run_lines(exe, &args, Some(workdir), &mut |line| {
            if let Some(pct) = line.split("progress =").nth(1).and_then(|r| r.trim().trim_end_matches('%').trim().parse::<f64>().ok()) {
                on_progress(pct / 100.0);
            }
        });
        match result {
            Ok(_) => {
                let json = std::fs::read_to_string(out_base.with_extension("json"))?;
                return parse_whisper_json(&json);
            }
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) => {
                if i + 1 < w.exes.len() {
                    on_warning(format!("{} failed, trying the next whisper build: {}", exe.display(), first_line(&e.to_string())));
                }
                last_err = Some(e);
            }
        }
    }
    Err(last_err.unwrap_or_else(|| Error::Invalid("no whisper-cli found".into())))
}

fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or(s)
}

pub fn parse_whisper_json(json: &str) -> Result<Vec<Word>> {
    #[derive(Deserialize)]
    struct Out {
        transcription: Vec<Seg>,
    }
    #[derive(Deserialize)]
    struct Seg {
        offsets: Offsets,
        text: String,
    }
    #[derive(Deserialize)]
    struct Offsets {
        from: i64,
        to: i64,
    }
    let out: Out = serde_json::from_str(json).map_err(|e| Error::Parse { what: "whisper output", detail: e.to_string() })?;

    let mut words: Vec<Word> = Vec::new();
    for seg in out.transcription {
        let raw = seg.text.as_str();
        let text = raw.trim();
        // Skip blanks and non-speech tags like [BLANK_AUDIO] or (music).
        if text.is_empty() || (text.starts_with('[') && text.ends_with(']')) || (text.starts_with('(') && text.ends_with(')')) {
            continue;
        }
        let (start, end) = (seg.offsets.from as f64 / 1000.0, seg.offsets.to as f64 / 1000.0);
        let punctuation_only = !text.chars().any(char::is_alphanumeric);
        if punctuation_only && words.is_empty() {
            continue; // a lone "." before any speech
        }
        // A piece without a leading space ("don" + "'t"), or bare punctuation, continues the previous word.
        match words.last_mut() {
            Some(prev) if !raw.starts_with(' ') || punctuation_only => {
                prev.text.push_str(text);
                prev.end = end.max(prev.end);
            }
            _ => words.push(Word { start, end: end.max(start), text: text.to_owned() }),
        }
    }
    Ok(words)
}

#[derive(Debug, Clone, Copy)]
pub struct Grouping {
    pub max_words: usize,
    pub max_chars: usize,
    pub max_gap_s: f64,
    pub max_len_s: f64,
}

impl Default for Grouping {
    fn default() -> Self {
        Grouping { max_words: 4, max_chars: 24, max_gap_s: 0.6, max_len_s: 2.5 }
    }
}

pub fn group(words: &[Word], g: Grouping) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut cur: Vec<Word> = Vec::new();
    for w in words {
        if let Some(last) = cur.last() {
            let chars: usize = cur.iter().map(|w| w.text.len() + 1).sum::<usize>() + w.text.len();
            let sentence_end = last.text.ends_with(['.', '?', '!', ':', ';']);
            // Let a sentence's last word squeeze in rather than sit alone on the next line.
            let closes = w.text.ends_with(['.', '?', '!']) && cur.len() < g.max_words;
            let full = cur.len() >= g.max_words || chars > g.max_chars + if closes { 8 } else { 0 };
            let gap = w.start - last.end > g.max_gap_s;
            let long = w.end - cur[0].start > g.max_len_s;
            if sentence_end || full || gap || long {
                lines.push(Line { words: std::mem::take(&mut cur) });
            }
        }
        cur.push(w.clone());
    }
    if !cur.is_empty() {
        lines.push(Line { words: cur });
    }
    lines
}

pub fn to_srt(lines: &[Line]) -> String {
    let ts = |t: f64| {
        let ms = (t.max(0.0) * 1000.0).round() as u64;
        format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
    };
    let mut s = String::new();
    for (i, l) in lines.iter().enumerate() {
        let _ = write!(s, "{}\n{} --> {}\n{}\n\n", i + 1, ts(l.start()), ts(l.end()), l.text());
    }
    s
}

/// Where and how big captions are drawn, in output pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AssStyle {
    pub play_w: u32,
    pub play_h: u32,
    pub font_size: u32,
    /// Distance from the bottom edge to the caption's baseline area.
    pub margin_v: u32,
    /// "Part 1/3" labels: size, distance from the top edge, ASS alignment (8 top centre, 9 top right).
    pub label_size: u32,
    pub label_margin_v: u32,
    pub label_align: u8,
}

/// Fixed text shown for a time range, e.g. "Part 2/3".
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// Styled captions: white bold text, black outline, the spoken word highlighted; plus labels.
pub fn to_ass(lines: &[Line], st: AssStyle, labels: &[Label]) -> String {
    let ts = |t: f64| {
        let cs = (t.max(0.0) * 100.0).round() as u64;
        format!("{}:{:02}:{:02}.{:02}", cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100)
    };
    let outline = (st.font_size / 12).max(2);
    let mut s = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {w}\nPlayResY: {h}\nWrapStyle: 0\nScaledBorderAndShadow: yes\n\n\
         [V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, \
         Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
         Style: Default,Segoe UI,{fs},&H00FFFFFF,&H00FFFFFF,&H00000000,&H64000000,-1,0,0,0,100,100,0,0,1,{outline},2,2,{ml},{ml},{mv},1\n\
         Style: Label,Segoe UI,{ls},&H00FFFFFF,&H00FFFFFF,&H00000000,&H96000000,-1,0,0,0,100,100,1,0,3,{lpad},0,{la},{ml},{ml},{lmv},1\n\n\
         [Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        w = st.play_w,
        h = st.play_h,
        fs = st.font_size,
        ml = st.play_w / 12,
        mv = st.margin_v,
        ls = st.label_size,
        lpad = (st.label_size / 4).max(4),
        la = st.label_align,
        lmv = st.label_margin_v,
    );
    // Labels on a lower layer than captions; BorderStyle 3 draws a translucent box behind them.
    for l in labels.iter().filter(|l| l.end > l.start) {
        let _ = writeln!(s, "Dialogue: 0,{},{},Label,,0,0,0,,{}", ts(l.start), ts(l.end), escape_ass(&l.text));
    }
    for line in lines {
        let n = line.words.len();
        for (i, w) in line.words.iter().enumerate() {
            // Each event lasts until the next word starts, so the line never flickers.
            let end = if i + 1 < n { line.words[i + 1].start } else { line.end() };
            if end <= w.start {
                continue;
            }
            let text: Vec<String> = line
                .words
                .iter()
                .enumerate()
                .map(|(j, x)| {
                    let t = escape_ass(&x.text);
                    if j == i { format!("{{\\c&H00E5FF&}}{t}{{\\c&HFFFFFF&}}") } else { t }
                })
                .collect();
            let _ = writeln!(s, "Dialogue: 1,{},{},Default,,0,0,0,,{}", ts(w.start), ts(end), text.join(" "));
        }
    }
    s
}

fn escape_ass(t: &str) -> String {
    t.replace('\\', "/").replace('{', "(").replace('}', ")")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(start: f64, end: f64, text: &str) -> Word {
        Word { start, end, text: text.into() }
    }

    const JSON: &str = r#"{
      "systeminfo": "CUDA = 1",
      "result": {"language": "en"},
      "transcription": [
        {"timestamps": {"from": "00:00:00,000", "to": "00:00:00,200"}, "offsets": {"from": 0, "to": 200}, "text": ""},
        {"timestamps": {"from": "00:00:00,200", "to": "00:00:00,600"}, "offsets": {"from": 200, "to": 600}, "text": " Hello"},
        {"timestamps": {"from": "00:00:00,600", "to": "00:00:00,900"}, "offsets": {"from": 600, "to": 900}, "text": " don"},
        {"timestamps": {"from": "00:00:00,900", "to": "00:00:01,000"}, "offsets": {"from": 900, "to": 1000}, "text": "'t"},
        {"timestamps": {"from": "00:00:01,000", "to": "00:00:02,000"}, "offsets": {"from": 1000, "to": 2000}, "text": " [BLANK_AUDIO]"}
      ]
    }"#;

    #[test]
    fn parses_words_and_joins_pieces() {
        let words = parse_whisper_json(JSON).unwrap();
        assert_eq!(words, vec![w(0.2, 0.6, "Hello"), w(0.6, 1.0, "don't")]);
    }

    #[test]
    fn groups_on_size_gap_and_sentence() {
        let words = vec![
            w(0.0, 0.3, "First,"), w(0.3, 0.6, "open"), w(0.6, 0.9, "a"), w(0.9, 1.2, "terminal."),
            w(1.3, 1.6, "Then"), w(3.0, 3.3, "type"), w(3.3, 3.6, "cargo"),
        ];
        let lines = group(&words, Grouping::default());
        let texts: Vec<String> = lines.iter().map(Line::text).collect();
        assert_eq!(texts, vec!["First, open a terminal.", "Then", "type cargo"]);
    }

    #[test]
    fn sentence_end_is_not_orphaned() {
        let words = vec![w(0.0, 0.3, "first"), w(0.3, 0.6, "project"), w(0.6, 0.9, "with"), w(0.9, 1.2, "cargo.")];
        let texts: Vec<String> = group(&words, Grouping::default()).iter().map(Line::text).collect();
        assert_eq!(texts, vec!["first project with cargo."]);
    }

    #[test]
    fn punctuation_pieces() {
        let json = r#"{"transcription": [
            {"offsets": {"from": 0, "to": 270}, "text": " ."},
            {"offsets": {"from": 270, "to": 600}, "text": " Hello"},
            {"offsets": {"from": 600, "to": 700}, "text": " ,"}
        ]}"#;
        assert_eq!(parse_whisper_json(json).unwrap(), vec![w(0.27, 0.7, "Hello,")]);
    }

    #[test]
    fn srt_and_ass_output() {
        let lines = group(&[w(1.0, 1.5, "Hello"), w(1.5, 2.25, "world")], Grouping::default());
        assert_eq!(to_srt(&lines), "1\n00:00:01,000 --> 00:00:02,250\nHello world\n\n");
        let st = AssStyle { play_w: 1080, play_h: 1920, font_size: 72, margin_v: 300, label_size: 56, label_margin_v: 150, label_align: 8 };
        let labels = [Label { start: 0.0, end: 90.5, text: "Part 1/2".into() }];
        let ass = to_ass(&lines, st, &labels);
        assert!(ass.contains("PlayResY: 1920"));
        assert!(ass.contains("Style: Label,Segoe UI,56,"));
        assert!(ass.contains("Dialogue: 0,0:00:00.00,0:01:30.50,Label,,0,0,0,,Part 1/2"));
        assert!(ass.contains("Dialogue: 1,0:00:01.00,0:00:01.50,Default,,0,0,0,,{\\c&H00E5FF&}Hello{\\c&HFFFFFF&} world"));
        assert!(ass.contains("Dialogue: 1,0:00:01.50,0:00:02.25,Default,,0,0,0,,Hello {\\c&H00E5FF&}world{\\c&HFFFFFF&}"));
    }

    #[test]
    fn dtw_names() {
        assert_eq!(dtw_preset(Path::new("x/ggml-medium.en.bin")).as_deref(), Some("medium.en"));
        assert_eq!(dtw_preset(Path::new("x/ggml-medium.en-q5_0.bin")), None);
    }
}

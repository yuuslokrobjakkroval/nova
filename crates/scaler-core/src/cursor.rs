//! Cursor log written by `scaler track` while OBS records, read back for auto-zoom.
//!
//! Positions are physical pixels on the virtual desktop. `monitor` is the display
//! OBS captured, so a position maps onto the video frame by normalising against it.
//! Only the *moment* of a key press is stored, never which key.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

pub const FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CursorLog {
    pub version: u32,
    pub monitor: Rect,
    #[serde(default)]
    pub recording: Option<String>,
    /// `[ms, x, y]`, written when the cursor moves.
    pub moves: Vec<(u64, i32, i32)>,
    /// `[ms, x, y]` of left/right button presses.
    pub clicks: Vec<(u64, i32, i32)>,
    /// Times (ms) at which any key went down.
    pub keys: Vec<u64>,
    /// The recording was made without the cursor in the picture: exports draw it from
    /// this log (Scaler's recorder only; OBS recordings have the cursor in the picture).
    #[serde(default)]
    pub drawn: bool,
    /// `[ms, shape]` whenever the cursor's shape changes (`Shape` as a number).
    #[serde(default)]
    pub shapes: Vec<(u64, u8)>,
    /// Times (ms) at which the clip hotkey was pressed: "the last few seconds deserve a clip".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<u64>,
}

/// The cursor's shape, as far as Scaler draws it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shape {
    /// The arrow (also stands in for every shape Scaler does not draw).
    #[default]
    Arrow,
    /// The text I-beam.
    Text,
    /// The pointing hand over links.
    Hand,
    /// No cursor showing (some apps hide it while you type or watch).
    Hidden,
}

impl Shape {
    pub fn code(self) -> u8 {
        match self {
            Shape::Arrow => 0,
            Shape::Text => 1,
            Shape::Hand => 2,
            Shape::Hidden => 3,
        }
    }

    pub fn from_code(c: u8) -> Shape {
        match c {
            1 => Shape::Text,
            2 => Shape::Hand,
            3 => Shape::Hidden,
            _ => Shape::Arrow,
        }
    }
}

impl CursorLog {
    pub fn new(monitor: Rect) -> Self {
        CursorLog {
            version: FORMAT_VERSION,
            monitor,
            recording: None,
            moves: Vec::new(),
            clicks: Vec::new(),
            keys: Vec::new(),
            drawn: false,
            shapes: Vec::new(),
            marks: Vec::new(),
        }
    }

    /// `<dir>/<stem>.cursor.json`: also matches OBS's automatic remux to .mp4.
    pub fn sidecar_path(video: &Path) -> PathBuf {
        let stem = video.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        video.with_file_name(format!("{stem}.cursor.json"))
    }

    pub fn find_for(video: &Path) -> Option<PathBuf> {
        Some(Self::sidecar_path(video)).filter(|p| p.is_file())
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)?;
        let log: CursorLog = serde_json::from_str(&text).map_err(|e| Error::Parse { what: "cursor log", detail: e.to_string() })?;
        if log.version != FORMAT_VERSION {
            return Err(Error::Invalid(format!("cursor log version {} is not supported", log.version)));
        }
        if log.monitor.width == 0 || log.monitor.height == 0 {
            return Err(Error::Invalid("cursor log has an empty monitor rectangle".into()));
        }
        let mut log = log;
        log.drop_stop_clicks();
        Ok(log)
    }

    /// Recordings made before 0.3.10 logged the press on the recording bar's Stop button
    /// (top middle of the screen, at the very end) as a click, which zoomed in on it. Drop
    /// clicks there in the last 1.5 s. Newer recordings never log presses on NovaScreen itself.
    pub fn drop_stop_clicks(&mut self) {
        let end = self.moves.last().map_or(0, |m| m.0).max(self.clicks.last().map_or(0, |c| c.0));
        let m = self.monitor;
        let at_bar = |&(t, x, y): &(u64, i32, i32)| {
            let (dx, dy) = ((x - m.left) as f64 / m.width as f64 - 0.5, (y - m.top) as f64 / m.height as f64);
            t + 1500 >= end && dx.abs() < 0.1 && dy < 0.08
        };
        while self.clicks.last().is_some_and(at_bar) {
            self.clicks.pop();
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let json = serde_json::to_string(self).map_err(|e| Error::Parse { what: "cursor log", detail: e.to_string() })?;
        std::fs::write(path, json)?;
        Ok(())
    }

    pub fn normalise(&self, x: i32, y: i32) -> (f64, f64) {
        let m = &self.monitor;
        (
            ((x - m.left) as f64 / m.width as f64).clamp(0.0, 1.0),
            ((y - m.top) as f64 / m.height as f64).clamp(0.0, 1.0),
        )
    }

    /// Cursor position at `t` seconds, normalised to 0..1 on the captured monitor.
    pub fn position(&self, t: f64) -> Option<(f64, f64)> {
        let first = self.moves.first()?;
        let ms = t * 1000.0;
        let i = self.moves.partition_point(|m| (m.0 as f64) <= ms);
        let (x, y) = if i == 0 {
            (first.1 as f64, first.2 as f64)
        } else if i == self.moves.len() {
            let l = self.moves[i - 1];
            (l.1 as f64, l.2 as f64)
        } else {
            let (a, b) = (self.moves[i - 1], self.moves[i]);
            let f = ((ms - a.0 as f64) / (b.0 - a.0).max(1) as f64).clamp(0.0, 1.0);
            (a.1 as f64 + (b.1 - a.1) as f64 * f, a.2 as f64 + (b.2 - a.2) as f64 * f)
        };
        let m = &self.monitor;
        Some((
            ((x - m.left as f64) / m.width as f64).clamp(0.0, 1.0),
            ((y - m.top as f64) / m.height as f64).clamp(0.0, 1.0),
        ))
    }

    /// The cursor's shape at `t` seconds (the arrow before the first change).
    pub fn shape(&self, t: f64) -> Shape {
        let ms = t * 1000.0;
        let i = self.shapes.partition_point(|s| (s.0 as f64) <= ms);
        if i == 0 { Shape::Arrow } else { Shape::from_code(self.shapes[i - 1].1) }
    }

    /// Seconds at which the user clicked or typed, sorted.
    pub fn activity_times(&self) -> Vec<f64> {
        let mut t: Vec<f64> = self.clicks.iter().map(|c| c.0 as f64 / 1000.0).chain(self.keys.iter().map(|&k| k as f64 / 1000.0)).collect();
        t.sort_by(f64::total_cmp);
        t
    }

    /// Normalised positions of clicks (used to aim the zoom at what was clicked).
    pub fn click_at(&self, t: f64, window_s: f64) -> Option<(f64, f64)> {
        let ms = t * 1000.0;
        self.clicks
            .iter()
            .filter(|c| (c.0 as f64 - ms).abs() <= window_s * 1000.0)
            .min_by(|a, b| (a.0 as f64 - ms).abs().total_cmp(&(b.0 as f64 - ms).abs()))
            .map(|c| self.normalise(c.1, c.2))
    }

    pub fn duration_s(&self) -> f64 {
        let last = |v: Option<u64>| v.unwrap_or(0);
        last(self.moves.last().map(|m| m.0)).max(last(self.keys.last().copied())).max(last(self.clicks.last().map(|c| c.0))) as f64 / 1000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log() -> CursorLog {
        let mut l = CursorLog::new(Rect { left: -1920, top: 0, width: 1920, height: 1080 });
        l.moves = vec![(0, -1920, 0), (1000, 0, 1080)];
        l.clicks = vec![(500, -960, 540)];
        l.keys = vec![200];
        l
    }

    #[test]
    fn shapes_and_old_logs() {
        let mut l = log();
        assert_eq!(l.shape(0.3), Shape::Arrow);
        l.shapes = vec![(100, 1), (400, 2), (900, 3)];
        assert_eq!(l.shape(0.05), Shape::Arrow);
        assert_eq!(l.shape(0.2), Shape::Text);
        assert_eq!(l.shape(0.4), Shape::Hand);
        assert_eq!(l.shape(5.0), Shape::Hidden);
        // A log from before these fields: the cursor is in the picture.
        let old: CursorLog = serde_json::from_str(r#"{"version":1,"monitor":{"left":0,"top":0,"width":10,"height":10},"moves":[],"clicks":[],"keys":[]}"#).unwrap();
        assert!(!old.drawn && old.shapes.is_empty());
    }

    #[test]
    fn interpolates_on_a_left_monitor() {
        let l = log();
        assert_eq!(l.position(0.0), Some((0.0, 0.0)));
        let (x, y) = l.position(0.5).unwrap();
        assert!((x - 0.5).abs() < 1e-9 && (y - 0.5).abs() < 1e-9);
        assert_eq!(l.position(9.0), Some((1.0, 1.0)));
    }

    #[test]
    fn activity_is_sorted_and_clicks_are_found() {
        let l = log();
        assert_eq!(l.activity_times(), vec![0.2, 0.5]);
        assert_eq!(l.click_at(0.45, 0.2), Some((0.5, 0.5)));
        assert_eq!(l.click_at(2.0, 0.2), None);
    }

    #[test]
    fn sidecar_name() {
        assert_eq!(CursorLog::sidecar_path(Path::new("C:/rec/2026-12-06 10-00-00.mkv")), PathBuf::from("C:/rec/2026-12-06 10-00-00.cursor.json"));
    }

    #[test]
    fn json_round_trip() {
        let l = log();
        let s = serde_json::to_string(&l).unwrap();
        assert!(s.contains("\"moves\":[[0,-1920,0],[1000,0,1080]]"));
        assert_eq!(serde_json::from_str::<CursorLog>(&s).unwrap(), l);
    }

    #[test]
    fn the_stop_click_at_the_end_is_dropped() {
        let mut l = CursorLog::new(Rect { left: 0, top: 0, width: 2560, height: 1440 });
        l.moves = vec![(0, 100, 100), (17_830, 1390, 40)];
        // A click mid-way at the top middle stays; the last two (the bar's Stop) go.
        l.clicks = vec![(5_000, 1300, 30), (16_409, 79, 197), (17_915, 1382, 21), (18_058, 1394, 37)];
        l.drop_stop_clicks();
        assert_eq!(l.clicks, vec![(5_000, 1300, 30), (16_409, 79, 197)]);
        // A last click somewhere else stays.
        l.clicks.push((18_000, 1200, 700));
        l.drop_stop_clicks();
        assert_eq!(l.clicks.len(), 3);
    }
}

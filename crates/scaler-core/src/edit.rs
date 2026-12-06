//! Edits made in the desktop editor: the zooms (when changed by hand) and the parts cut
//! out. Saved next to the recording as `<name>.scaler.json`, so a recording exported
//! again (from the queue, the watch folder or the CLI) keeps its edits.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::cuts::Span;
use crate::error::{Error, Result};
use crate::zoom::Segment;

pub const EDIT_VERSION: u32 = 1;

/// One zoom, in source seconds and normalised source coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ZoomEdit {
    /// Starts zooming in.
    pub start: f64,
    /// Starts zooming out.
    pub end: f64,
    pub depth: f64,
    pub x: f64,
    pub y: f64,
    /// Follow the cursor instead of holding on (x, y).
    pub follow: bool,
}

impl From<&Segment> for ZoomEdit {
    fn from(s: &Segment) -> Self {
        ZoomEdit { start: s.start, end: s.end, depth: s.depth, x: s.aim.0, y: s.aim.1, follow: s.follow }
    }
}

impl From<&ZoomEdit> for Segment {
    fn from(z: &ZoomEdit) -> Self {
        Segment { start: z.start, end: z.end, depth: z.depth, aim: (z.x, z.y), follow: z.follow }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Edit {
    pub version: u32,
    /// `None`: zooms come from the clicks (automatic). `Some`: exactly these.
    pub zooms: Option<Vec<ZoomEdit>>,
    /// Parts of the recording to leave out (source seconds), trims included.
    pub cuts: Vec<Span>,
}

impl Edit {
    pub fn is_empty(&self) -> bool {
        self.zooms.is_none() && self.cuts.is_empty()
    }

    /// The zooms as camera segments, sorted, without overlaps.
    pub fn segments(&self) -> Option<Vec<Segment>> {
        let mut s: Vec<Segment> = self.zooms.as_ref()?.iter().filter(|z| z.end > z.start && z.depth >= 1.0).map(Segment::from).collect();
        s.sort_by(|a, b| a.start.total_cmp(&b.start));
        Some(s)
    }

    /// Cuts sorted and merged, inside `[0, duration]`.
    pub fn merged_cuts(&self, duration: f64) -> Vec<Span> {
        let mut c: Vec<Span> = self
            .cuts
            .iter()
            .map(|s| Span { start: s.start.max(0.0), end: s.end.min(duration) })
            .filter(|s| s.end - s.start > 0.01)
            .collect();
        c.sort_by(|a, b| a.start.total_cmp(&b.start));
        let mut out: Vec<Span> = Vec::with_capacity(c.len());
        for s in c {
            match out.last_mut() {
                Some(l) if s.start <= l.end => l.end = l.end.max(s.end),
                _ => out.push(s),
            }
        }
        out
    }

    pub fn sidecar_path(video: &Path) -> PathBuf {
        let stem = video.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        video.with_file_name(format!("{stem}.scaler.json"))
    }

    /// The saved edits of `video`, if any.
    pub fn load_for(video: &Path) -> Option<Edit> {
        let text = std::fs::read_to_string(Self::sidecar_path(video)).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Save next to `video`; an empty edit removes the file.
    pub fn save_for(&self, video: &Path) -> Result<()> {
        let path = Self::sidecar_path(video);
        if self.is_empty() {
            let _ = std::fs::remove_file(&path);
            return Ok(());
        }
        let mut e = self.clone();
        e.version = EDIT_VERSION;
        let json = serde_json::to_string_pretty(&e).map_err(|e| Error::Invalid(e.to_string()))?;
        std::fs::write(&path, json)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_merge_and_clamp() {
        let e = Edit { cuts: vec![Span { start: 5.0, end: 7.0 }, Span { start: -1.0, end: 1.0 }, Span { start: 6.0, end: 9.0 }, Span { start: 9.5, end: 20.0 }], ..Edit::default() };
        assert_eq!(e.merged_cuts(12.0), vec![Span { start: 0.0, end: 1.0 }, Span { start: 5.0, end: 9.0 }, Span { start: 9.5, end: 12.0 }]);
    }

    #[test]
    fn sidecar_round_trip() {
        let dir = std::env::temp_dir().join(format!("scaler-edit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("rec 1.mkv");
        let e = Edit { zooms: Some(vec![ZoomEdit { start: 1.0, end: 3.0, depth: 2.0, x: 0.5, y: 0.5, follow: false }]), cuts: vec![], version: 0 };
        e.save_for(&video).unwrap();
        assert_eq!(Edit::sidecar_path(&video), dir.join("rec 1.scaler.json"));
        let back = Edit::load_for(&video).unwrap();
        assert_eq!(back.zooms, e.zooms);
        Edit::default().save_for(&video).unwrap();
        assert!(Edit::load_for(&video).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}

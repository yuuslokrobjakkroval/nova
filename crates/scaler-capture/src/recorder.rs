//! Turns polled input samples into a `CursorLog`, on the recording's own clock
//! (paused time excluded, as OBS excludes it from the file).

use std::time::{Duration, Instant};

use scaler_core::cursor::{CursorLog, Rect, Shape};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sample {
    pub x: i32,
    pub y: i32,
    /// Bit 0: left button down, bit 1: right button down.
    pub buttons: u8,
    /// A key went down since the previous sample (which key is never recorded).
    pub key_pressed: bool,
    pub shape: Shape,
    /// The pointer is over one of this app's own windows (a press there is not a click).
    pub own: bool,
}

pub struct Recorder {
    log: CursorLog,
    started: Instant,
    paused_since: Option<Instant>,
    paused_total: Duration,
    last_pos: Option<(i32, i32)>,
    last_buttons: u8,
    last_shape: Option<Shape>,
}

impl Recorder {
    pub fn start(monitor: Rect, now: Instant) -> Self {
        Recorder {
            log: CursorLog::new(monitor),
            started: now,
            paused_since: None,
            paused_total: Duration::ZERO,
            last_pos: None,
            last_buttons: 0,
            last_shape: None,
        }
    }

    pub fn pause(&mut self, now: Instant) {
        self.paused_since.get_or_insert(now);
    }

    pub fn resume(&mut self, now: Instant) {
        if let Some(p) = self.paused_since.take() {
            self.paused_total += now.saturating_duration_since(p);
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused_since.is_some()
    }

    fn t_ms(&self, now: Instant) -> u64 {
        now.saturating_duration_since(self.started).saturating_sub(self.paused_total).as_millis() as u64
    }

    pub fn sample(&mut self, s: Sample, now: Instant) {
        if self.is_paused() {
            self.last_buttons = s.buttons;
            return;
        }
        let t = self.t_ms(now);
        if self.last_pos != Some((s.x, s.y)) {
            self.log.moves.push((t, s.x, s.y));
            self.last_pos = Some((s.x, s.y));
        }
        if s.buttons & !self.last_buttons != 0 && !s.own {
            self.log.clicks.push((t, s.x, s.y));
        }
        self.last_buttons = s.buttons;
        if s.key_pressed && self.log.keys.last() != Some(&t) {
            self.log.keys.push(t);
        }
        if self.last_shape != Some(s.shape) {
            self.log.shapes.push((t, s.shape.code()));
            self.last_shape = Some(s.shape);
        }
    }

    pub fn elapsed(&self, now: Instant) -> Duration {
        Duration::from_millis(self.t_ms(now))
    }

    pub fn clicks(&self) -> usize {
        self.log.clicks.len()
    }

    /// `drawn`: the video has no cursor in its picture (exports draw it from this log).
    /// The clip hotkey was pressed: the moment just before deserves a clip.
    /// Returns whether it was kept (presses while paused are not).
    pub fn mark(&mut self, now: Instant) -> bool {
        if self.is_paused() {
            return false;
        }
        let t = self.t_ms(now);
        self.log.marks.push(t);
        true
    }

    pub fn marks(&self) -> usize {
        self.log.marks.len()
    }

    pub fn finish(mut self, recording: Option<String>, drawn: bool) -> CursorLog {
        self.log.recording = recording;
        self.log.drawn = drawn;
        self.log
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_moves_clicks_keys_and_skips_pauses() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut r = Recorder::start(Rect { left: 0, top: 0, width: 1920, height: 1080 }, t0);

        r.sample(Sample { x: 10, y: 10, ..Default::default() }, at(0));
        r.sample(Sample { x: 10, y: 10, ..Default::default() }, at(16)); // no move
        r.sample(Sample { x: 20, y: 10, buttons: 1, key_pressed: false, shape: Shape::Hand, own: false }, at(100));
        r.sample(Sample { x: 20, y: 10, buttons: 1, key_pressed: true, shape: Shape::Hand, own: false }, at(200)); // held, not a new click

        r.pause(at(1000));
        r.sample(Sample { x: 99, y: 99, buttons: 0, key_pressed: true, shape: Shape::Text, own: false }, at(2000)); // ignored
        r.resume(at(3000));
        r.sample(Sample { x: 30, y: 30, buttons: 2, key_pressed: false, shape: Shape::Text, own: false }, at(3500));

        let log = r.finish(Some("rec.mkv".into()), true);
        assert_eq!(log.moves, vec![(0, 10, 10), (100, 20, 10), (1500, 30, 30)]);
        assert_eq!(log.clicks, vec![(100, 20, 10), (1500, 30, 30)]);
        assert_eq!(log.keys, vec![200]);
        assert_eq!(log.recording.as_deref(), Some("rec.mkv"));
        // Shape changes only, on the same clock.
        assert_eq!(log.shapes, vec![(0, 0), (100, 2), (1500, 1)]);
        assert!(log.drawn);
    }

    #[test]
    fn clip_marks_use_the_recording_clock() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut r = Recorder::start(Rect { left: 0, top: 0, width: 1920, height: 1080 }, t0);
        assert!(r.mark(at(500)));
        r.pause(at(1000));
        assert!(!r.mark(at(1500)), "a press while paused marks nothing");
        r.resume(at(3000));
        assert!(r.mark(at(4000)));
        assert_eq!(r.marks(), 2);
        assert_eq!(r.finish(None, false).marks, vec![500, 2000]);
    }

    #[test]
    fn presses_on_our_own_windows_are_not_clicks() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut r = Recorder::start(Rect { left: 0, top: 0, width: 1920, height: 1080 }, t0);
        r.sample(Sample { x: 50, y: 50, buttons: 1, ..Default::default() }, at(100));
        r.sample(Sample { x: 50, y: 50, ..Default::default() }, at(200));
        // The recording bar's Stop button.
        r.sample(Sample { x: 960, y: 20, buttons: 1, own: true, ..Default::default() }, at(900));
        let log = r.finish(None, true);
        assert_eq!(log.clicks, vec![(100, 50, 50)]);
        assert_eq!(log.moves.last(), Some(&(900, 960, 20))); // still moved there
    }
}

//! Short confirmation sounds for hotkey actions, so a player in a full-screen game knows a
//! recording started, stopped, or a clip was saved without the app coming to the front.

#[derive(Clone, Copy)]
pub enum Cue {
    /// Recording or instant replay started: two rising notes.
    Start,
    /// Recording stopped: two falling notes.
    Stop,
    /// A clip was saved: three quick high notes.
    Saved,
    /// Something did not work: one low note.
    Error,
}

#[cfg(windows)]
pub fn play(cue: Cue) {
    use std::sync::OnceLock;
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

    // PlaySound reads the sound while it plays: keep each one alive for the whole run.
    static SOUNDS: OnceLock<[Vec<u8>; 4]> = OnceLock::new();
    let sounds = SOUNDS.get_or_init(|| {
        [
            wav(&[(660.0, 0.07), (0.0, 0.03), (880.0, 0.09)]),
            wav(&[(880.0, 0.07), (0.0, 0.03), (587.0, 0.11)]),
            wav(&[(988.0, 0.05), (0.0, 0.02), (1319.0, 0.05), (0.0, 0.02), (1760.0, 0.08)]),
            wav(&[(220.0, 0.18)]),
        ]
    });
    let s = &sounds[cue as usize];
    unsafe { PlaySoundW(s.as_ptr() as *const u16, std::ptr::null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
}

#[cfg(not(windows))]
pub fn play(_: Cue) {}

/// A 16-bit mono WAV of (frequency, seconds) notes; frequency 0 is a pause.
fn wav(notes: &[(f64, f64)]) -> Vec<u8> {
    const RATE: u32 = 44_100;
    let mut pcm: Vec<i16> = Vec::new();
    for &(f, len) in notes {
        let n = (len * f64::from(RATE)) as usize;
        for i in 0..n {
            let t = i as f64 / f64::from(RATE);
            // Short fades in and out, so the notes do not click.
            let fade = (i.min(n - i) as f64 / (0.006 * f64::from(RATE))).min(1.0);
            let v = if f > 0.0 { (t * f * std::f64::consts::TAU).sin() * 0.28 * fade } else { 0.0 };
            pcm.push((v * f64::from(i16::MAX)) as i16);
        }
    }
    let data_len = (pcm.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for s in pcm {
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

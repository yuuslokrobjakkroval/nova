//! Voice processing FFmpeg cannot do, run once before the export:
//!
//! - **Echo cancellation.** Recordings that keep the system sound on a track of its own
//!   (Scaler's recorder does) have the exact signal the speakers played, so what of it the
//!   microphone picked up can be predicted and subtracted: a partitioned-block
//!   frequency-domain adaptive filter (overlap-save, the design used by Speex and WebRTC),
//!   after finding the delay between the two by cross-correlation. With headphones there is
//!   no echo to find, and nothing is done.
//! - **AI noise suppression** with DeepFilterNet3 (MIT/Apache-2.0, the model is built in and
//!   runs on the CPU): keyboard clicks, fans, traffic and room noise, not only steady hiss.
//!
//! The result is a WAV in the work folder that the audio graph reads in place of the
//! microphone track (`amovie`), sample for sample in step with it.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::{Child, ChildStdout, Stdio};
use std::sync::Arc;

use deep_filter_rt::tract::{DfParams, DfTract, RuntimeParams};
use ndarray::Array2;
use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

use crate::error::{Error, Result};
use crate::ffmpeg;

pub const SR: usize = 48_000;
/// File name of the processed voice, in the work folder.
pub const VOICE_FILE: &str = "voice.wav";

/// What to do to the voice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Fx {
    pub denoise: bool,
    /// Samples the echo arrives after the system sound (from `echo_delay`); `None`: no
    /// echo cancellation.
    pub echo_delay: Option<i64>,
}

/// A track decoded to mono f32 at `rate`, read as it decodes.
struct Decoder {
    child: Child,
    out: ChildStdout,
    bytes: Vec<u8>,
}

impl Decoder {
    fn open(input: &Path, track: usize, rate: usize, seconds: Option<f64>) -> Result<Self> {
        let mut args: Vec<String> = vec!["-hide_banner".into(), "-v".into(), "error".into()];
        if let Some(s) = seconds {
            args.extend(["-t".into(), format!("{s}")]);
        }
        args.extend([
            "-i".into(), ffmpeg::path_arg(input)?, "-map".into(), format!("0:a:{track}"),
            "-ac".into(), "1".into(), "-ar".into(), rate.to_string(), "-f".into(), "f32le".into(), "pipe:1".into(),
        ]);
        let mut child = ffmpeg::command("ffmpeg", &args, None)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|source| Error::Spawn { tool: "ffmpeg", source })?;
        let out = child.stdout.take().expect("piped");
        Ok(Decoder { child, out, bytes: Vec::new() })
    }

    /// Fills `buf` as far as the track goes; returns how many samples it got (fewer only at the end).
    fn read(&mut self, buf: &mut [f32]) -> usize {
        self.bytes.resize(buf.len() * 4, 0);
        let mut got = 0;
        while got < self.bytes.len() {
            match self.out.read(&mut self.bytes[got..]) {
                Ok(0) | Err(_) => break,
                Ok(n) => got += n,
            }
        }
        let n = got / 4;
        for (v, b) in buf.iter_mut().zip(self.bytes.as_chunks::<4>().0).take(n) {
            *v = f32::from_le_bytes(*b);
        }
        n
    }

    fn read_all(mut self) -> Vec<f32> {
        let mut out = Vec::new();
        let mut buf = vec![0f32; 1 << 14];
        loop {
            let n = self.read(&mut buf);
            out.extend_from_slice(&buf[..n]);
            if n < buf.len() {
                break;
            }
        }
        out
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// ---- finding the echo ----------------------------------------------------------------------

const PROBE_RATE: usize = 8_000;
const PROBE_S: f64 = 180.0;
/// Echo can arrive this early (the recorder's estimate of when the system sound started can
/// be a little off) or this late (speakers across the room, plus the recorder's offset).
const LAG_MIN_S: f64 = -0.25;
const LAG_MAX_S: f64 = 0.6;

/// Samples (at 48 kHz) the system sound reaches the microphone after it is on its own track,
/// or `None` when the microphone did not pick it up (headphones, or no system sound).
pub fn echo_delay(input: &Path, mic: usize, system: usize) -> Result<Option<i64>> {
    let m = Decoder::open(input, mic, PROBE_RATE, Some(PROBE_S))?.read_all();
    let s = Decoder::open(input, system, PROBE_RATE, Some(PROBE_S))?.read_all();
    Ok(find_delay(&m, &s, PROBE_RATE).map(|d| (d * SR as f64).round() as i64))
}

fn rms(x: &[f32]) -> f64 {
    if x.is_empty() {
        return 0.0;
    }
    (x.iter().map(|&v| (v as f64) * (v as f64)).sum::<f64>() / x.len() as f64).sqrt()
}

/// The lag (seconds) at which `mic` best matches `system`, by phase-transform cross-correlation
/// (whitened, so music's own rhythm does not fake a match); `None` without a clear peak.
fn find_delay(mic: &[f32], system: &[f32], rate: usize) -> Option<f64> {
    let n = mic.len().min(system.len());
    // Almost silent system sound: nothing to echo.
    if n < rate * 2 || rms(&system[..n]) < 1e-3 || rms(&mic[..n]) < 1e-4 {
        return None;
    }
    let size = (2 * n).next_power_of_two();
    let mut planner = RealFftPlanner::<f32>::new();
    let fwd = planner.plan_fft_forward(size);
    let inv = planner.plan_fft_inverse(size);
    let spectrum = |x: &[f32]| {
        let mut buf = vec![0f32; size];
        buf[..n].copy_from_slice(&x[..n]);
        let mut out = fwd.make_output_vec();
        fwd.process(&mut buf, &mut out).expect("fft sizes");
        out
    };
    let (a, b) = (spectrum(mic), spectrum(system));
    // Only the band speakers and voices share well (150 Hz - 3.5 kHz).
    let bin = |hz: f64| (hz / rate as f64 * size as f64) as usize;
    let (lo, hi) = (bin(150.0), bin(3500.0).min(a.len() - 1));
    let mut cross: Vec<Complex32> = vec![Complex32::new(0.0, 0.0); a.len()];
    for k in lo..=hi {
        let c = a[k] * b[k].conj();
        let mag = c.norm();
        if mag > 1e-12 {
            cross[k] = c / mag;
        }
    }
    let mut corr = vec![0f32; size];
    inv.process(&mut cross, &mut corr).expect("fft sizes");
    // corr[l] (l >= 0): the mic lags the system by l samples; negative lags wrap to the end.
    let at = |lag: i64| corr[lag.rem_euclid(size as i64) as usize];
    let (lmin, lmax) = ((LAG_MIN_S * rate as f64) as i64, (LAG_MAX_S * rate as f64) as i64);
    let (best, peak) = (lmin..=lmax).map(|l| (l, at(l))).max_by(|x, y| x.1.total_cmp(&y.1))?;
    // How far the peak stands out from the correlation around it.
    let vals: Vec<f32> = (lmin..=lmax).filter(|l| (l - best).abs() > rate as i64 / 100).map(at).collect();
    let spread = (vals.iter().map(|v| v * v).sum::<f32>() / vals.len().max(1) as f32).sqrt();
    // Measured: 12+ for speakers a metre away, under 5 with headphones.
    (peak > 8.0 * spread).then_some(best as f64 / rate as f64)
}

// ---- echo cancellation ---------------------------------------------------------------------

/// Block length (samples at 48 kHz): about 10.7 ms.
const BLOCK: usize = 512;
/// Partitions: the filter covers BLOCK × PARTS samples, about 210 ms of room.
const PARTS: usize = 20;
/// Lead kept before the strongest echo path, inside the filter.
const LEAD: i64 = (SR / 50) as i64;

/// Partitioned-block frequency-domain adaptive filter, overlap-save, with two sets of
/// weights: the background ones adapt all the time, quickly; the foreground ones make the
/// output and take the background's only when those clearly do better. Talking over the
/// system sound throws the background filter off for a moment, never the output.
struct Canceller {
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
    /// Weights per partition, BLOCK + 1 bins each: adapting, and in use.
    w: Vec<Vec<Complex32>>,
    wf: Vec<Vec<Complex32>>,
    /// Spectra of the last PARTS reference blocks, newest at `head`.
    xs: Vec<Vec<Complex32>>,
    head: usize,
    x_prev: Vec<f32>,
    /// Smoothed reference power per bin.
    px: Vec<f32>,
    /// Smoothed error energy of the background and foreground filters.
    sb: f64,
    sf: f64,
    blocks: usize,
    // Scratch.
    time: Vec<f32>,
    spec: Vec<Complex32>,
    scratch_f: Vec<Complex32>,
    scratch_i: Vec<Complex32>,
}

impl Canceller {
    fn new() -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let fwd = planner.plan_fft_forward(2 * BLOCK);
        let inv = planner.plan_fft_inverse(2 * BLOCK);
        let bins = BLOCK + 1;
        let zero = Complex32::new(0.0, 0.0);
        Canceller {
            scratch_f: fwd.make_scratch_vec(),
            scratch_i: inv.make_scratch_vec(),
            fwd,
            inv,
            w: vec![vec![zero; bins]; PARTS],
            wf: vec![vec![zero; bins]; PARTS],
            xs: vec![vec![zero; bins]; PARTS],
            head: 0,
            x_prev: vec![0.0; BLOCK],
            px: vec![0.0; bins],
            sb: 0.0,
            sf: 0.0,
            blocks: 0,
            time: vec![0.0; 2 * BLOCK],
            spec: vec![zero; bins],
        }
    }

    fn forward(&mut self) {
        self.fwd.process_with_scratch(&mut self.time, &mut self.spec, &mut self.scratch_f).expect("fft sizes");
    }

    fn inverse(&mut self) {
        // The DC and Nyquist bins of a real signal's spectrum are real.
        self.spec[0].im = 0.0;
        self.spec[BLOCK].im = 0.0;
        self.inv.process_with_scratch(&mut self.spec, &mut self.time, &mut self.scratch_i).expect("fft sizes");
        let k = 1.0 / (2 * BLOCK) as f32;
        self.time.iter_mut().for_each(|v| *v *= k);
    }

    /// `d` minus the echo the weights `fg` (or the background ones) predict.
    fn residual(&mut self, fg: bool, d: &[f32]) -> Vec<f32> {
        let bins = BLOCK + 1;
        let mut y = vec![Complex32::new(0.0, 0.0); bins];
        let w = if fg { &self.wf } else { &self.w };
        for (p, wp) in w.iter().enumerate() {
            let xp = &self.xs[(self.head + p) % PARTS];
            for k in 0..bins {
                y[k] += wp[k] * xp[k];
            }
        }
        self.spec.copy_from_slice(&y);
        self.inverse();
        (0..BLOCK).map(|i| d[i] - self.time[BLOCK + i]).collect()
    }

    /// One block: `x` the system sound, `d` the microphone; returns the microphone without the echo in `d`.
    fn process(&mut self, x: &[f32], d: &mut [f32]) {
        let bins = BLOCK + 1;
        // Reference spectrum of the last two blocks.
        self.time[..BLOCK].copy_from_slice(&self.x_prev);
        self.time[BLOCK..].copy_from_slice(x);
        self.x_prev.copy_from_slice(x);
        self.forward();
        self.head = (self.head + PARTS - 1) % PARTS;
        self.xs[self.head].copy_from_slice(&self.spec);
        for k in 0..bins {
            self.px[k] = 0.9 * self.px[k] + 0.1 * self.spec[k].norm_sqr();
        }

        let eb = self.residual(false, d);
        let ef = self.residual(true, d);

        // Adapt the background weights: normalised step per bin.
        self.time[..BLOCK].fill(0.0);
        self.time[BLOCK..].copy_from_slice(&eb);
        self.forward();
        let err = self.spec.clone();
        let (mu, delta) = (0.8f32, 1e-4f32 * (2 * BLOCK) as f32);
        for p in 0..PARTS {
            let xp = &self.xs[(self.head + p) % PARTS];
            let wp = &mut self.w[p];
            for k in 0..bins {
                let step = mu / (PARTS as f32 * self.px[k] + delta);
                wp[k] += xp[k].conj() * err[k] * step;
            }
        }
        // Keep one partition's weights a true linear filter per block, in turn (cheaper than
        // all of them every block; MDF in Speex does the same).
        let p = self.blocks % PARTS;
        self.spec.copy_from_slice(&self.w[p]);
        self.inverse();
        self.time[BLOCK..].fill(0.0);
        self.forward();
        self.w[p].copy_from_slice(&self.spec);
        self.blocks += 1;

        // Which weights do better, over the last ~100 ms.
        let energy = |v: &[f32]| v.iter().map(|&x| (x as f64) * (x as f64)).sum::<f64>();
        self.sb = 0.9 * self.sb + energy(&eb);
        self.sf = 0.9 * self.sf + energy(&ef);
        let floor = 1e-7 * BLOCK as f64;
        if self.sb + floor < 0.8 * self.sf {
            // The background found a better filter: use it.
            self.wf.clone_from(&self.w);
            self.sf = self.sb;
        } else if self.sb > 4.0 * self.sf + floor {
            // The background went astray (talking over the sound): put it back.
            self.w.clone_from(&self.wf);
            self.sb = self.sf;
        }
        d.copy_from_slice(&ef);
    }
}

// ---- noise suppression ---------------------------------------------------------------------

struct Denoiser {
    df: DfTract,
    hop: usize,
    pending: Vec<f32>,
    /// Output samples still to drop: the model's delay.
    skip: usize,
    noisy: Array2<f32>,
    enh: Array2<f32>,
}

impl Denoiser {
    fn new() -> Result<Self> {
        // Limited to 40 dB: noise all but gone, the voice untouched by over-eager removal.
        let rp = RuntimeParams::default_with_ch(1).with_atten_lim(40.0);
        let df = DfTract::new(DfParams::default(), &rp).map_err(|e| Error::Invalid(format!("noise suppression model: {e}")))?;
        let hop = df.hop_size;
        Ok(Denoiser { skip: df.delay(), hop, pending: Vec::new(), noisy: Array2::zeros((1, hop)), enh: Array2::zeros((1, hop)), df })
    }

    /// Feeds samples; appends whatever comes out (in step with the input, the delay removed).
    fn push(&mut self, input: &[f32], out: &mut Vec<f32>) -> Result<()> {
        self.pending.extend_from_slice(input);
        let mut used = 0;
        while self.pending.len() - used >= self.hop {
            self.noisy.as_slice_mut().expect("contiguous").copy_from_slice(&self.pending[used..used + self.hop]);
            self.df.process(self.noisy.view(), self.enh.view_mut()).map_err(|e| Error::Invalid(format!("noise suppression: {e}")))?;
            used += self.hop;
            let frame = self.enh.as_slice().expect("contiguous");
            let drop = self.skip.min(frame.len());
            self.skip -= drop;
            out.extend_from_slice(&frame[drop..]);
        }
        self.pending.drain(..used);
        Ok(())
    }

    /// The last samples: pushes silence through the delay.
    fn finish(&mut self, out: &mut Vec<f32>) -> Result<()> {
        let tail = vec![0f32; self.df.delay() + self.hop];
        self.push(&tail, out)
    }
}

// ---- the pass ------------------------------------------------------------------------------

/// A mono 32-bit float WAV, sizes filled in at the end.
struct Wav {
    f: BufWriter<File>,
    samples: u64,
}

impl Wav {
    fn create(path: &Path) -> Result<Self> {
        let mut f = BufWriter::new(File::create(path)?);
        f.write_all(&Self::header(0))?;
        Ok(Wav { f, samples: 0 })
    }

    fn header(samples: u64) -> Vec<u8> {
        let data = (samples * 4).min(u32::MAX as u64 - 64) as u32;
        let mut h = Vec::with_capacity(44);
        h.extend_from_slice(b"RIFF");
        h.extend_from_slice(&(36 + data).to_le_bytes());
        h.extend_from_slice(b"WAVEfmt ");
        h.extend_from_slice(&16u32.to_le_bytes());
        h.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
        h.extend_from_slice(&1u16.to_le_bytes()); // mono
        h.extend_from_slice(&(SR as u32).to_le_bytes());
        h.extend_from_slice(&(SR as u32 * 4).to_le_bytes());
        h.extend_from_slice(&4u16.to_le_bytes());
        h.extend_from_slice(&32u16.to_le_bytes());
        h.extend_from_slice(b"data");
        h.extend_from_slice(&data.to_le_bytes());
        h
    }

    fn write(&mut self, x: &[f32]) -> Result<()> {
        for v in x {
            self.f.write_all(&v.to_le_bytes())?;
        }
        self.samples += x.len() as u64;
        Ok(())
    }

    fn finish(mut self) -> Result<()> {
        self.f.flush()?;
        let mut f = self.f.into_inner().map_err(|e| Error::Io(e.into_error()))?;
        f.seek(SeekFrom::Start(0))?;
        f.write_all(&Self::header(self.samples))?;
        Ok(())
    }
}

/// Processes the voice on track `mic` (echo cancelled against track `system` when
/// `fx.echo_delay` is set, then denoised when `fx.denoise`) into `out`, a WAV as long as the track.
pub fn process(input: &Path, mic: usize, system: Option<usize>, fx: Fx, duration_s: f64, out: &Path, on_progress: &mut dyn FnMut(f64)) -> Result<()> {
    let mut voice = Decoder::open(input, mic, SR, None)?;
    let mut echo = match (fx.echo_delay, system) {
        (Some(delay), Some(track)) => {
            let mut dec = Decoder::open(input, track, SR, None)?;
            // Line the reference up so the strongest echo lands just inside the filter.
            let shift = delay - LEAD;
            let mut queue: VecDeque<f32> = VecDeque::new();
            if shift > 0 {
                queue.extend(std::iter::repeat_n(0.0, shift as usize));
            } else {
                let mut skip = vec![0f32; (-shift) as usize];
                dec.read(&mut skip);
            }
            Some((dec, queue, Canceller::new()))
        }
        _ => None,
    };
    let mut denoiser = if fx.denoise { Some(Denoiser::new()?) } else { None };
    let mut wav = Wav::create(out)?;
    let total = (duration_s * SR as f64).max(1.0);

    let mut block = vec![0f32; BLOCK];
    let mut refbuf = vec![0f32; BLOCK];
    let mut cleaned: Vec<f32> = Vec::new();
    let mut done = 0usize;
    loop {
        let n = voice.read(&mut block);
        if n == 0 {
            break;
        }
        block[n..].fill(0.0);
        if let Some((dec, queue, aec)) = echo.as_mut() {
            while queue.len() < BLOCK {
                let got = dec.read(&mut refbuf);
                queue.extend(&refbuf[..got]);
                if got < BLOCK {
                    queue.extend(std::iter::repeat_n(0.0, BLOCK - got));
                }
            }
            for (r, v) in refbuf.iter_mut().zip(queue.drain(..BLOCK)) {
                *r = v;
            }
            aec.process(&refbuf, &mut block);
        }
        match denoiser.as_mut() {
            Some(dn) => {
                cleaned.clear();
                dn.push(&block[..n], &mut cleaned)?;
                wav.write(&cleaned)?;
            }
            None => wav.write(&block[..n])?,
        }
        done += n;
        if done % (SR * 2) < BLOCK {
            on_progress((done as f64 / total).min(1.0));
        }
        if n < BLOCK {
            break;
        }
    }
    if let Some(dn) = denoiser.as_mut() {
        cleaned.clear();
        dn.finish(&mut cleaned)?;
        // Exactly as long as the track.
        let missing = (done as u64).saturating_sub(wav.samples) as usize;
        wav.write(&cleaned[..missing.min(cleaned.len())])?;
    }
    wav.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fixed-seed noise source.
    fn noise(len: usize, seed: u64) -> Vec<f32> {
        let mut s = seed | 1;
        (0..len)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                (s >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
            })
            .collect()
    }

    /// "Music": chords that change every half second, plus a little noise.
    fn music(len: usize, rate: usize) -> Vec<f32> {
        let n = noise(len, 7);
        (0..len)
            .map(|i| {
                let t = i as f32 / rate as f32;
                let chord = (t * 2.0) as usize % 4;
                let base = [220.0, 261.6, 196.0, 293.7][chord];
                0.2 * ((t * base * std::f32::consts::TAU).sin() + 0.6 * (t * base * 1.5 * std::f32::consts::TAU).sin() + 0.4 * (t * base * 2.0 * std::f32::consts::TAU).sin())
                    + 0.05 * n[i]
            })
            .collect()
    }

    /// The room: the sound arrives `delay` samples later, with a few weaker reflections.
    fn room(x: &[f32], delay: usize, rate: usize) -> Vec<f32> {
        let taps = [(0usize, 0.5f32), (rate / 300, 0.25), (rate / 120, -0.15), (rate / 50, 0.08), (rate / 20, 0.04)];
        let mut y = vec![0f32; x.len()];
        for (i, v) in y.iter_mut().enumerate() {
            for &(d, g) in &taps {
                if let Some(j) = i.checked_sub(delay + d) {
                    *v += g * x[j];
                }
            }
        }
        y
    }

    #[test]
    fn finds_the_echo_delay_and_nothing_with_headphones() {
        let rate = PROBE_RATE;
        let s = music(rate * 20, rate);
        let delay = rate * 35 / 1000;
        let quiet = noise(s.len(), 3).iter().map(|v| v * 0.01).collect::<Vec<_>>();
        let mic: Vec<f32> = room(&s, delay, rate).iter().zip(&quiet).map(|(a, b)| a + b).collect();
        let got = find_delay(&mic, &s, rate).expect("an echo");
        assert!((got - 0.035).abs() < 0.002, "{got}");
        // Headphones: the microphone hears only the room noise.
        assert_eq!(find_delay(&quiet, &s, rate), None);
    }

    #[test]
    fn cancels_the_echo_and_keeps_the_voice() {
        let s = music(SR * 12, SR);
        let delay = SR * 30 / 1000;
        let echo = room(&s, delay, SR);
        // The voice: bursts of a different "speech" from 8 s on.
        let v = noise(s.len(), 11);
        let voice: Vec<f32> = (0..s.len()).map(|i| if i > SR * 8 && (i / (SR / 4)).is_multiple_of(2) { 0.2 * v[i] } else { 0.0 }).collect();
        let mic: Vec<f32> = echo.iter().zip(&voice).map(|(a, b)| a + b).collect();

        let mut aec = Canceller::new();
        let shift = delay as i64 - LEAD;
        let mut out = Vec::with_capacity(mic.len());
        let mut d = vec![0f32; BLOCK];
        for (i, chunk) in mic.as_chunks::<BLOCK>().0.iter().enumerate() {
            let x: Vec<f32> = (0..BLOCK).map(|k| (i * BLOCK + k) as i64 - shift).map(|j| if j >= 0 { s[j as usize] } else { 0.0 }).collect();
            d.copy_from_slice(chunk);
            aec.process(&x, &mut d);
            out.extend_from_slice(&d);
        }
        // Echo only (5-8 s, after it settled; the "music" changes chord every half second,
        // which a real song's broader sound makes easier): at least 17 dB quieter.
        let (a, b) = (SR * 5, SR * 8);
        let erle = 20.0 * (rms(&mic[a..b]) / rms(&out[a..b])).log10();
        assert!(erle > 17.0, "echo reduced by {erle:.1} dB");
        // With the voice: what is left is close to the voice alone.
        let (a, b) = (SR * 8, out.len());
        let resid: Vec<f32> = out[a..b].iter().zip(&voice[a..b]).map(|(o, v)| o - v).collect();
        let snr = 20.0 * (rms(&voice[a..b]) / rms(&resid)).log10();
        eprintln!("echo -{erle:.1} dB, voice {snr:.1} dB over what is left");
        assert!(snr > 12.0, "voice kept at {snr:.1} dB over what is left");
    }

    #[test]
    fn denoiser_keeps_length_and_alignment() {
        let mut dn = Denoiser::new().unwrap();
        // A click at 0.5 s in silence: it should come out at the same place.
        let mut x = vec![0f32; SR];
        for (k, v) in x[SR / 2..SR / 2 + 480].iter_mut().enumerate() {
            *v = 0.5 * (k as f32 * 0.3).sin();
        }
        let mut out = Vec::new();
        for c in x.chunks(BLOCK) {
            dn.push(c, &mut out).unwrap();
        }
        dn.finish(&mut out).unwrap();
        assert!(out.len() >= x.len());
        let peak = out[..x.len()].iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap().0;
        assert!((peak as i64 - (SR / 2 + 240) as i64).abs() < 480, "peak at {peak}");
    }
}

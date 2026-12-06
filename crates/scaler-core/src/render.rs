//! Frame-by-frame renderer for auto-zoom. FFmpeg decodes raw YUV frames into Rust,
//! Rust crops the moving camera region (sub-pixel accurate, so pans are smooth)
//! over a blurred background, and a second FFmpeg encodes the result.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};

use crate::cancel;
use crate::error::{Error, Result};
use crate::ffmpeg;
use crate::zoom::CameraRect;

pub const OUT_W: u32 = 1080;
pub const OUT_H: u32 = 1920;
const BG_W: usize = 270;
const BG_H: usize = 480;

/// Where the zoomed window sits in the vertical frame. It always spans the full width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub fg_h: u32,
    pub fg_y: u32,
}

impl Layout {
    pub fn vertical(window_aspect: f64) -> Self {
        let fg_h = (even(OUT_W as f64 / window_aspect) as u32).min(OUT_H);
        let fg_y = ((OUT_H - fg_h) / 2) & !1;
        Layout { fg_h, fg_y }
    }
}

fn even(v: f64) -> f64 {
    ((v / 2.0).round() * 2.0).max(2.0)
}

#[derive(Debug, Clone, Copy)]
struct Dims {
    w: usize,
    h: usize,
}

impl Dims {
    fn y_len(&self) -> usize {
        self.w * self.h
    }
    fn c_len(&self) -> usize {
        (self.w / 2) * (self.h / 2)
    }
    fn frame_len(&self) -> usize {
        self.y_len() + 2 * self.c_len()
    }
}

fn err<E: std::fmt::Display>(e: E) -> Error {
    Error::Invalid(format!("frame resize failed: {e}"))
}

fn resize_plane(
    rz: &mut Resizer,
    src: &[u8],
    (sw, sh): (usize, usize),
    crop: (f64, f64, f64, f64),
    dst: &mut [u8],
    (dw, dh): (usize, usize),
    alg: ResizeAlg,
) -> Result<()> {
    let src = ImageRef::new(sw as u32, sh as u32, src, PixelType::U8).map_err(err)?;
    let mut dst = Image::from_slice_u8(dw as u32, dh as u32, dst, PixelType::U8).map_err(err)?;
    let opts = ResizeOptions::new().resize_alg(alg).crop(crop.0, crop.1, crop.2, crop.3);
    rz.resize(&src, &mut dst, &opts).map_err(err)
}

/// Separable box blur, edges clamped. Two passes look close to a Gaussian.
fn box_blur(p: &mut [u8], w: usize, h: usize, r: usize, tmp: &mut Vec<u8>) {
    tmp.resize(p.len(), 0);
    let div = (2 * r + 1) as u32;
    for _ in 0..2 {
        for y in 0..h {
            let row = &p[y * w..(y + 1) * w];
            let at = |i: isize| row[i.clamp(0, w as isize - 1) as usize] as u32;
            let mut sum: u32 = (-(r as isize)..=r as isize).map(at).sum();
            for x in 0..w {
                tmp[y * w + x] = (sum / div) as u8;
                sum += at(x as isize + r as isize + 1);
                sum -= at(x as isize - r as isize);
            }
        }
        for x in 0..w {
            let at = |i: isize| tmp[i.clamp(0, h as isize - 1) as usize * w + x] as u32;
            let mut sum: u32 = (-(r as isize)..=r as isize).map(at).sum();
            for y in 0..h {
                p[y * w + x] = (sum / div) as u8;
                sum += at(y as isize + r as isize + 1);
                sum -= at(y as isize - r as isize);
            }
        }
    }
}

/// Builds one output frame from one source frame. Keeps its scratch buffers between frames.
pub struct Compositor {
    src: Dims,
    out: Dims,
    layout: Layout,
    bg_crop: (f64, f64, f64, f64),
    luma: PlaneWork,
    chroma: PlaneWork,
    /// A small private pool: using every core starves the ffmpeg decoder running
    /// alongside, and one preempted chunk stalls the whole frame (measured: 39 fps
    /// with 16 threads, 120+ fps with 4).
    pool: rayon::ThreadPool,
}

struct PlaneWork {
    rz: Resizer,
    small: Vec<u8>,
    tmp: Vec<u8>,
}

impl PlaneWork {
    fn new() -> Self {
        PlaneWork { rz: Resizer::new(), small: Vec::new(), tmp: Vec::new() }
    }
}

const BILINEAR: ResizeAlg = ResizeAlg::Convolution(FilterType::Bilinear);
const LANCZOS: ResizeAlg = ResizeAlg::Convolution(FilterType::Lanczos3);

impl Compositor {
    pub fn new(src_w: u32, src_h: u32, layout: Layout) -> Self {
        let (sw, sh) = (src_w as f64, src_h as f64);
        // Background: the 9:16 slice from the middle of the screen, blurred.
        let target = OUT_W as f64 / OUT_H as f64;
        let bg_crop = if sw / sh > target {
            let w = sh * target;
            ((sw - w) / 2.0, 0.0, w, sh)
        } else {
            let h = sw / target;
            (0.0, (sh - h) / 2.0, sw, h)
        };
        Compositor {
            src: Dims { w: src_w as usize, h: src_h as usize },
            out: Dims { w: OUT_W as usize, h: OUT_H as usize },
            layout,
            bg_crop,
            luma: PlaneWork::new(),
            chroma: PlaneWork::new(),
            pool: {
                let n = std::thread::available_parallelism().map_or(4, |n| n.get());
                rayon::ThreadPoolBuilder::new()
                    .num_threads((n / 4).clamp(2, 8))
                    .thread_name(|i| format!("scaler-compose-{i}"))
                    .build()
                    .expect("thread pool")
            },
        }
    }

    pub fn src_frame_len(&self) -> usize {
        self.src.frame_len()
    }

    pub fn out_frame_len(&self) -> usize {
        self.out.frame_len()
    }

    pub fn compose(&mut self, src: &[u8], cam: CameraRect, out: &mut [u8]) -> Result<()> {
        let (s, o, l, bg) = (self.src, self.out, self.layout, self.bg_crop);
        let (sy, sc) = src.split_at(s.y_len());
        let (su, sv) = sc.split_at(s.c_len());
        let (oy, oc) = out.split_at_mut(o.y_len());
        let (ou, ov) = oc.split_at_mut(o.c_len());
        let cam_full = (cam.x, cam.y, cam.w, cam.h);
        let half = |r: (f64, f64, f64, f64)| (r.0 / 2.0, r.1 / 2.0, r.2 / 2.0, r.3 / 2.0);
        let (luma, chroma) = (&mut self.luma, &mut self.chroma);
        let (cw, ch, ocw, och) = (s.w / 2, s.h / 2, o.w / 2, o.h / 2);
        let desat = |v: u8| (128.0 + (v as f32 - 128.0) * 0.85) as u8;

        // Luma and chroma are independent; the resizer also splits each plane across the pool.
        let (y, uv) = self.pool.install(|| {
            rayon::join(
                || Self::plane(luma, sy, (s.w, s.h), oy, (o.w, o.h), bg, cam_full, l.fg_y as usize, l.fg_h as usize, 10, |v| v.saturating_sub(20).max(16)),
                || -> Result<()> {
                    Self::plane(chroma, su, (cw, ch), ou, (ocw, och), half(bg), half(cam_full), l.fg_y as usize / 2, l.fg_h as usize / 2, 5, desat)?;
                    Self::plane(chroma, sv, (cw, ch), ov, (ocw, och), half(bg), half(cam_full), l.fg_y as usize / 2, l.fg_h as usize / 2, 5, desat)
                },
            )
        });
        y.and(uv)
    }

    #[allow(clippy::too_many_arguments)]
    fn plane(
        work: &mut PlaneWork,
        src: &[u8],
        (sw, sh): (usize, usize),
        out: &mut [u8],
        (ow, oh): (usize, usize),
        bg_crop: (f64, f64, f64, f64),
        cam: (f64, f64, f64, f64),
        fg_y: usize,
        fg_h: usize,
        blur_r: usize,
        tone: impl Fn(u8) -> u8,
    ) -> Result<()> {
        // A plane is either luma (scale 1) or chroma (half size); the bg buffer follows.
        let (bw, bh) = if ow == OUT_W as usize { (BG_W, BG_H) } else { (BG_W / 2, BG_H / 2) };
        if fg_h < oh {
            work.small.resize(bw * bh, 0);
            resize_plane(&mut work.rz, src, (sw, sh), bg_crop, &mut work.small, (bw, bh), BILINEAR)?;
            box_blur(&mut work.small, bw, bh, blur_r, &mut work.tmp);
            work.small.iter_mut().for_each(|v| *v = tone(*v));
            // Only the bands above and below the window show background: resize just those rows.
            let k = bh as f64 / oh as f64;
            let (top, rest) = out.split_at_mut(fg_y * ow);
            let bottom = &mut rest[fg_h * ow..];
            for (band, y0, rows) in [(top, 0, fg_y), (bottom, fg_y + fg_h, oh - fg_y - fg_h)] {
                if rows > 0 {
                    let crop = (0.0, y0 as f64 * k, bw as f64, rows as f64 * k);
                    resize_plane(&mut work.rz, &work.small, (bw, bh), crop, band, (ow, rows), BILINEAR)?;
                }
            }
        }
        let rows = &mut out[fg_y * ow..(fg_y + fg_h) * ow];
        resize_plane(&mut work.rz, src, (sw, sh), cam, rows, (ow, fg_h), LANCZOS)
    }
}

/// Everything needed to run the decode -> composite -> encode pipeline.
pub struct RenderJob<'a> {
    pub input: &'a Path,
    pub workdir: &'a Path,
    pub src_w: u32,
    pub src_h: u32,
    pub fps: f64,
    /// `[0:v]` -> `[v]`: cuts, constant frame rate, BT.709 limited range, yuv420p.
    pub decode_graph: String,
    /// `[0:v]` (composited frames) -> `[v]`.
    pub encode_graph: String,
    /// `[1:a:N]` -> `[a]`, in a separate graph so it runs on its own thread.
    pub encode_audio_graph: Option<String>,
    /// Codec args through to the output path.
    pub encode_tail: Vec<String>,
    pub layout: Layout,
    pub cams: &'a [CameraRect],
}

// Frames travel over loopback TCP, not stdio pipes: Windows anonymous pipes move
// 4 KB at a time, which capped the whole render at ~30 fps.

pub fn decode_args(job: &RenderJob, script: &Path, to: &str) -> Result<Vec<String>> {
    Ok(vec![
        "-hide_banner".into(), "-loglevel".into(), "error".into(), "-nostats".into(),
        "-i".into(), ffmpeg::path_arg(job.input)?,
        "-/filter_complex".into(), ffmpeg::path_arg(script)?,
        "-map".into(), "[v]".into(), "-f".into(), "rawvideo".into(), "-pix_fmt".into(), "yuv420p".into(), to.into(),
    ])
}

pub fn encode_args(job: &RenderJob, script: &Path, from: &str) -> Result<Vec<String>> {
    let mut a: Vec<String> = vec![
        "-hide_banner".into(), "-loglevel".into(), "error".into(), "-nostats".into(), "-y".into(),
        "-f".into(), "rawvideo".into(), "-pix_fmt".into(), "yuv420p".into(),
        "-video_size".into(), format!("{OUT_W}x{OUT_H}"), "-framerate".into(), format!("{:.6}", job.fps),
        "-i".into(), from.into(),
        "-i".into(), ffmpeg::path_arg(job.input)?,
        "-/filter_complex".into(), ffmpeg::path_arg(script)?,
    ];
    if job.encode_audio_graph.is_some() {
        a.extend(["-/filter_complex".into(), ffmpeg::path_arg(&script.with_extension("audio.txt"))?]);
    }
    a.extend(job.encode_tail.iter().cloned());
    Ok(a)
}

pub fn render(job: &RenderJob, on_progress: &mut dyn FnMut(f64)) -> Result<()> {
    let dec_script = job.workdir.join("decode.txt");
    let enc_script = job.workdir.join("encode.txt");
    std::fs::write(&dec_script, &job.decode_graph)?;
    std::fs::write(&enc_script, &job.encode_graph)?;
    if let Some(ag) = &job.encode_audio_graph {
        std::fs::write(enc_script.with_extension("audio.txt"), ag)?;
    }

    let dec_listen = TcpListener::bind("127.0.0.1:0")?;
    let enc_listen = TcpListener::bind("127.0.0.1:0")?;
    let url = |l: &TcpListener| -> Result<String> { Ok(format!("tcp://127.0.0.1:{}", l.local_addr()?.port())) };

    let spawn_err = |source| Error::Spawn { tool: "ffmpeg", source };
    let mut dec = ffmpeg::command("ffmpeg", &decode_args(job, &dec_script, &url(&dec_listen)?)?, Some(job.workdir))
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(spawn_err)?;
    let mut enc = match ffmpeg::command("ffmpeg", &encode_args(job, &enc_script, &url(&enc_listen)?)?, Some(job.workdir))
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            let _ = dec.kill();
            return Err(spawn_err(e));
        }
    };
    let dec_err = ffmpeg::drain(dec.stderr.take().expect("piped"));
    let enc_err = ffmpeg::drain(enc.stderr.take().expect("piped"));

    let connected = accept_from(&dec_listen, &mut dec).and_then(|d| Ok((d, accept_from(&enc_listen, &mut enc)?)));
    let (mut dec_out, mut enc_in) = match connected {
        Ok(pair) => pair,
        Err(e) => {
            let _ = (dec.kill(), enc.kill());
            let logs = format!("{}\n{}", dec_err.join().unwrap_or_default(), enc_err.join().unwrap_or_default());
            return Err(Error::Invalid(format!("{e}\n{}", ffmpeg::tail(logs.trim(), 20))));
        }
    };

    let mut comp = Compositor::new(job.src_w, job.src_h, job.layout);
    let (in_len, out_len) = (comp.src_frame_len(), comp.out_frame_len());

    // Reader -> main (composite) -> writer, with recycled buffers.
    let (in_tx, in_rx) = mpsc::sync_channel::<Vec<u8>>(3);
    let (in_free_tx, in_free_rx) = mpsc::channel::<Vec<u8>>();
    let (out_tx, out_rx) = mpsc::sync_channel::<Vec<u8>>(3);
    let (out_free_tx, out_free_rx) = mpsc::channel::<Vec<u8>>();
    for _ in 0..4 {
        in_free_tx.send(vec![0; in_len]).ok();
        out_free_tx.send(vec![0; out_len]).ok();
    }

    let reader = std::thread::spawn(move || -> std::io::Result<()> {
        while let Ok(mut buf) = in_free_rx.recv() {
            match dec_out.read_exact(&mut buf) {
                Ok(()) => {
                    if in_tx.send(buf).is_err() {
                        break;
                    }
                }
                Err(e) if e.kind() == ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    });

    let writer = std::thread::spawn(move || -> std::io::Result<()> {
        for buf in out_rx {
            enc_in.write_all(&buf)?;
            let _ = out_free_tx.send(buf);
        }
        enc_in.shutdown(std::net::Shutdown::Write)?; // end of stream for the encoder
        Ok(())
    });

    let total = job.cams.len().max(1);
    let mut result: Result<()> = Ok(());
    // SCALER_PROFILE=1 prints where the time goes: waiting on the decoder, compositing, or waiting on the encoder.
    let profile = std::env::var_os("SCALER_PROFILE").is_some();
    let (mut t_in, mut t_comp, mut t_out, mut frames) = (Duration::ZERO, Duration::ZERO, Duration::ZERO, 0usize);
    let started = Instant::now();
    loop {
        if cancel::requested() {
            result = Err(Error::Cancelled);
            break;
        }
        let t0 = Instant::now();
        let Ok(frame) = in_rx.recv() else { break };
        let t1 = Instant::now();
        let i = frames;
        let cam = job.cams[i.min(job.cams.len() - 1)];
        let Ok(mut out) = out_free_rx.recv() else { break };
        let t2 = Instant::now();
        if let Err(e) = comp.compose(&frame, cam, &mut out) {
            result = Err(e);
            break;
        }
        let t3 = Instant::now();
        let _ = in_free_tx.send(frame);
        if out_tx.send(out).is_err() {
            break; // writer stopped: the encoder failed, reported below
        }
        t_in += t1 - t0;
        t_out += (t2 - t1) + t3.elapsed();
        t_comp += t3 - t2;
        frames += 1;
        if i % 15 == 0 {
            on_progress((i as f64 / total as f64).min(1.0));
        }
    }
    if profile && frames > 0 {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0 / frames as f64;
        eprintln!(
            "render: {frames} frames, {:.0} fps | per frame: waiting for decoder {:.1} ms, compositing {:.1} ms, waiting for encoder {:.1} ms",
            frames as f64 / started.elapsed().as_secs_f64(), ms(t_in), ms(t_comp), ms(t_out)
        );
    }
    drop(out_tx);
    drop(in_free_tx);
    drop(in_rx); // a reader blocked on a full channel must not hang the join below
    if matches!(result, Err(Error::Cancelled)) {
        // Do not let the encoder finish a partial file; unblock the writer thread.
        let _ = (enc.kill(), dec.kill());
    }

    let write_res = writer.join().unwrap_or(Ok(()));
    let enc_status = enc.wait()?;
    let _ = dec.kill(); // only matters if we stopped early
    let read_res = reader.join().unwrap_or(Ok(()));
    let dec_status = dec.wait()?;
    let (dec_log, enc_log) = (dec_err.join().unwrap_or_default(), enc_err.join().unwrap_or_default());

    result?;
    if !enc_status.success() || write_res.is_err() {
        return Err(Error::ToolFailed { tool: "ffmpeg", status: enc_status, stderr: format!("encoder: {}", ffmpeg::tail(&enc_log, 30)) });
    }
    if !dec_status.success() {
        return Err(Error::ToolFailed { tool: "ffmpeg", status: dec_status, stderr: format!("decoder: {}", ffmpeg::tail(&dec_log, 30)) });
    }
    read_res?;
    on_progress(1.0);
    Ok(())
}

/// Wait for `child` to connect, failing fast if it exits first.
fn accept_from(l: &TcpListener, child: &mut Child) -> Result<TcpStream> {
    l.set_nonblocking(true)?;
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        match l.accept() {
            Ok((s, _)) => {
                s.set_nonblocking(false)?;
                s.set_nodelay(true)?;
                return Ok(s);
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                if let Some(status) = child.try_wait()? {
                    return Err(Error::Invalid(format!("ffmpeg exited ({status}) before connecting")));
                }
                if Instant::now() > deadline {
                    return Err(Error::Invalid("ffmpeg did not connect within 60 s".into()));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(e.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts() {
        assert_eq!(Layout::vertical(1.0), Layout { fg_h: 1080, fg_y: 420 });
        assert_eq!(Layout::vertical(16.0 / 9.0), Layout { fg_h: 608, fg_y: 656 });
        assert_eq!(Layout::vertical(9.0 / 16.0), Layout { fg_h: 1920, fg_y: 0 });
    }

    #[test]
    fn blur_keeps_flat_planes_flat_and_softens_edges() {
        let (w, h) = (20, 10);
        let mut p = vec![100u8; w * h];
        let mut tmp = Vec::new();
        box_blur(&mut p, w, h, 3, &mut tmp);
        assert!(p.iter().all(|&v| v == 100));

        let mut p: Vec<u8> = (0..w * h).map(|i| if i % w < w / 2 { 0 } else { 200 }).collect();
        box_blur(&mut p, w, h, 3, &mut tmp);
        let mid = p[5 * w + w / 2];
        assert!(mid > 20 && mid < 180, "{mid}");
    }

    /// `cargo test --release -p scaler-core bench_compose -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench_compose() {
        let (sw, sh) = (2560usize, 1440usize);
        let src: Vec<u8> = (0..sw * sh * 3 / 2).map(|i| (i * 7 % 251) as u8).collect();
        let n = 120;
        for (label, aspect, w) in [("square, overview", 1.0, 1440.0), ("square, zoomed  ", 1.0, 800.0), ("9:16 (no bg)    ", 9.0 / 16.0, 810.0)] {
            let mut c = Compositor::new(sw as u32, sh as u32, Layout::vertical(aspect));
            let mut out = vec![0u8; c.out_frame_len()];
            let h = w / aspect;
            let t = std::time::Instant::now();
            for i in 0..n {
                let x = 100.0 + i as f64 * 1.37;
                c.compose(&src, CameraRect { x, y: 0.0, w, h: h.min(1440.0) }, &mut out).unwrap();
            }
            let el = t.elapsed().as_secs_f64();
            println!("compose {label}: {:.2} ms/frame, {:.0} fps", el * 1000.0 / n as f64, n as f64 / el);
        }
    }

    #[test]
    fn composes_a_frame() {
        // Source: left half black, right half white (luma), neutral chroma.
        let (sw, sh) = (640usize, 360usize);
        let mut src = vec![128u8; sw * sh * 3 / 2];
        for y in 0..sh {
            for x in 0..sw {
                src[y * sw + x] = if x < sw / 2 { 16 } else { 235 };
            }
        }
        let layout = Layout::vertical(1.0);
        let mut c = Compositor::new(sw as u32, sh as u32, layout);
        let mut out = vec![0u8; c.out_frame_len()];
        // Camera on the white right-hand side.
        c.compose(&src, CameraRect { x: 400.0, y: 60.0, w: 200.0, h: 200.0 }, &mut out).unwrap();
        let ow = OUT_W as usize;
        let centre = out[(layout.fg_y as usize + 540) * ow + 540];
        assert!(centre > 225, "fg centre {centre}");
        // Background rows exist above the window and are darkened.
        let top = out[10 * ow + 1000];
        assert!(top < 235, "bg {top}");
    }
}

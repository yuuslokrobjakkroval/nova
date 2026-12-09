# NovaScreen

Record your screen, edit, and export sharp videos for TikTok, YouTube and Discord, free.

**[Download for Windows](https://github.com/yuuslokrobjakkroval/nova/releases/latest)**

Turns OBS screen recordings (tech tutorials, 4–20 min) into sharp uploads for TikTok, YouTube and Discord.

## Status

| Phase | What | State |
|---|---|---|
| 1 | Core engine + CLI: probe, voice cleanup, −14 LUFS loudness, 9:16 reframe, sharpen, NVENC export, 3 presets | ✅ done |
| 2 | Cursor tracker + auto-zoom, dead-air removal, Whisper captions (English) | ✅ done |
| 3 | Auto-split long videos into parts, YouTube chapters, batch + watch folder | ✅ done |
| 4 | Desktop app (Tauri 2): queue, drag and drop, cancel, built-in cursor tracker, watch folder | ✅ done |
| 5 | Web platform (Axum): resumable uploads, live progress, downloads, phone-friendly UI | ✅ done |
| 6 | Auto clips: Claude picks the best moments from the transcript, clip hotkey while recording | ✅ done |
| 7 | Mobile app (Tauri 2 mobile, upload client) | next |

## Requirements

- Rust (stable), FFmpeg 7.1+ (tested with 9.0) and ffprobe on PATH
- Optional: NVIDIA GPU for `h264_nvenc` (falls back to CPU `libx264` automatically)
- Captions: whisper.cpp `whisper-cli` and a model in the data folder
  (`%LOCALAPPDATA%\scaler\tools\whisper-cuda\Release\`, `...\models\ggml-medium.en.bin`).
  `scaler doctor` shows what was found. On RTX 50-series cards the first caption run takes about a minute
  while the NVIDIA driver compiles whisper's GPU code once and caches it; after that, 11 s of speech takes ~3 s.

## Desktop app

```sh
cd apps/desktop/frontend && npm install   # once
cd apps/desktop && cargo tauri dev        # development: Vite dev server with hot reload + the app
.\scripts\release.ps1 0.1.1 "what changed"   # bump, signed build, tag, push, GitHub release, verify
```

The app has three pages: **Record** (the built-in recorder, which logs the cursor itself), **Edit** and
**System**. Drop a recording on the window to open it in the editor. Exports run one at a time on the GPU
in the background; the **Exports** drawer (bottom of the sidebar) shows them, and each can be cancelled
(ffmpeg is stopped and the half-written file removed). The OBS cursor tracker and watch folder remain in
the CLI (`scaler track`, `scaler batch --watch`) and the web server, not in the desktop app.

The recorder lines the cursor log up with the video by measuring it: ffmpeg's progress reports come after
the encoder's buffering (about 0.55 s with NVENC), so after each recording `scaler-core::sync` compares
where the log moves the cursor with where the picture changes, and shifts the log and the system sound by
the lag it finds.

With **Editable cursor** (on by default) the recorder leaves the cursor out of the picture and logs
its shape too (arrow, text I-beam, hand, hidden). Exports then draw a smooth cursor from the log in the
size chosen under Look (Off / Normal / Large / XL), through the zoom and the 3D lean; YouTube and Discord
exports without the look go through the compositor for this as well. With no cursor in the picture, the
lag is measured from clicks instead (where the app reacts to each click). OBS recordings and older ones
keep the cursor they were recorded with.

**Editor.** Edit (or "Edit" on a fresh take or a queued job) opens a recording with the export look and the
camera applied, so you see the result before exporting, in 9:16 or 16:9. The timeline has a zoom lane (drag
to move, drag the edges to resize, double-click or Z to add, Delete to remove), a cut lane (drag to cut a part
out; X cuts 1 s, `[` and `]` trim to the playhead) and the audio waveform; Ctrl + wheel zooms it, Ctrl+Z undoes.
Select a zoom while paused to see the whole recording with the zoom's box: drag it to aim, scroll on it for
depth, or let it follow the cursor. Zoom can be Off, 2D or 3D (leaning toward the action, in perspective).
The inspector has the zoom details, the Look settings and the export settings, including the voice: noise
suppression (None, Standard, or AI with DeepFilterNet) and echo cancellation. Edits are saved next to the recording as `<name>.scaler.json`, and every export of that recording
(editor, queue, watch folder, CLI) uses them. Recordings the webview cannot play (HEVC) get a small H.264
preview copy in the app cache first.

The UI is React + TypeScript with shadcn/ui and Tailwind in `apps/desktop/frontend` (Vite), over the same
engine as the CLI. A plain `cargo build -p scaler-desktop` debug build loads the dev server at
`http://localhost:1420` (`npm run dev` in `frontend`); release builds embed `frontend/dist`.

**Updates.** NovaScreen checks GitHub Releases at start, every two hours and when you come back to the window
(unless turned off in System → Updates). A new version shows as a toast and a card in the sidebar; one
click downloads it, installs it over the current version (no uninstall; recordings and settings stay) and
restarts. It waits while you record or export.
Releasing is one command, `.\scripts\release.ps1 <version> "<notes>"`. It checks first (on `main`, nothing
uncommitted, up to date with GitHub, `gh` logged in, version newer, tag unused), then sets the version,
builds the installer signed with `%USERPROFILE%\.tauri\scaler.key` (back it up and never commit it: without
it no update can reach existing installs), commits and tags `v<version>`, pushes, creates the GitHub release
with the installer and `latest.json`, and checks that the update address offers it. If the build fails the
version change is undone. `-BuildOnly` makes a local signed build without touching git or GitHub. The repo is
set in `apps/desktop/tauri.conf.json` → `plugins.updater.endpoints` (currently `yuuslokrobjakkroval/nova`).
A plain `cargo tauri build` now needs
`TAURI_SIGNING_PRIVATE_KEY` set too, because the build signs its update files.

For automated UI tests, debug builds accept `SCALER_DEVTOOLS_PORT=9333` (Chrome DevTools remote debugging)
and `SCALER_HIDDEN=1`.

## Landing page

`apps/site/` is the download page: Vite + React + TypeScript + Tailwind, like the desktop UI, with HeroUI v3
components.

```sh
cd apps/site && npm install   # once
npm run dev                   # http://localhost:5180 with hot reload
npm run build                 # static files in apps/site/dist
```

The text lives in `src/content.tsx`, the sections in `src/App.tsx`, the animated hero demo in
`src/components/Demo.tsx` + `demo.css`. The download buttons ask the GitHub API for the latest release and link its `*_x64-setup.exe` directly, so
a new release shows up on the page with no edit (without JavaScript they link to the releases page).
It deploys as a Docker image (`apps/site/Dockerfile`: Node builds it, nginx serves it on port 80), for
example with Dokploy: Build Path `/`, Build Type Dockerfile, Docker File `apps/site/Dockerfile`, Docker Context
Path `.` (the repo root), Watch Paths `apps/site/**`, domain on container port 80.

## Web server

Run it on the PC with the GPU, then use NovaScreen from any browser, a phone included. Its page is the same
React app as the desktop (browser mode: uploads instead of local files, play/download instead of
open-in-folder), so build the frontend first:

```sh
cd apps/desktop/frontend && npm run build                     # the server embeds frontend/dist
cargo run --release -p scaler-server                          # this PC only
cargo run --release -p scaler-server -- --listen 0.0.0.0:8080 # also phones/PCs on your Wi-Fi
```

It prints a login link containing the access token (kept in `%LOCALAPPDATA%\scaler\server\token.txt`;
set your own with `--token` or `SCALER_TOKEN`). Uploads go in 8 MB pieces and resume after a dropped
connection (even after a page reload or a server restart). Jobs run on the same queue as the desktop app;
exports can be played in the browser or downloaded. Finished jobs are deleted after `--keep-days` (7).
Other options: `--data-dir`, `--max-upload-gb` (20).

It is plain HTTP: fine on your own network. To reach it from outside, put it behind something that adds
HTTPS and keeps it private (for example Tailscale) rather than opening a port on your router.

API (also used by the mobile app; send `Authorization: Bearer <token>`):

| Method and path | What |
|---|---|
| `POST /api/uploads` `{name, size}` | start an upload → `{id, chunk_size}` |
| `PUT /api/uploads/{id}?offset=N` | append a chunk (409 + `{received}` if N is wrong) |
| `GET /api/uploads/{id}` | how much arrived |
| `POST /api/uploads/{id}/finish` `{spec, cursor_log?}` | queue the job (`spec` = the job options, same names as the CLI flags) |
| `GET /api/jobs`, `GET /api/jobs/{id}` | job state, progress, report |
| `POST /api/jobs/{id}/cancel`, `POST /api/jobs/{id}/retry`, `DELETE /api/jobs/{id}` | manage jobs |
| `GET /api/jobs/{id}/files/{name}` | download an export (Range supported; `?inline=1` to play) |
| `GET /api/events` | server-sent events: `job`, `progress`, `removed`, `resync` |
| `GET /api/status` | GPU / captions readiness |

## Command line

```sh
cargo build --release

# 1. Before recording: leave the tracker running (OBS: Tools -> WebSocket Server Settings -> enable)
target/release/scaler track                 # add --obs-password, or --monitor N (see --list-monitors)
#    Press Record in OBS. On Stop, <recording>.cursor.json is saved next to the video.

# 2. After recording
target/release/scaler run recording.mkv -p tiktok,youtube,discord --cut-silence --captions \
    --caption-prompt "Rust, Cargo, rustup, VS Code" --split --chapters

# Or let it process every new recording in your OBS folder as soon as OBS finishes it
target/release/scaler batch "D:\Videos\OBS" --watch -p tiktok,youtube,discord --cut-silence --captions --split --chapters
```

`--reframe` defaults to `auto` when a cursor log sits next to the video, otherwise `fit`.

| Option | What it does |
|---|---|
| `--reframe auto` | Zooms in on clicks and zooms out after 1.5 s without a click or key press (`--zoom-out-after 3` to hold longer), holds on close clicks or follows the cursor across spread-out ones, eases in and out. `--zoom 1.8` (how far), `--window 1:1\|4:3\|16:9\|9:16` (shape of the screen window), `--cursor-offset 0.2` (fix sync) |
| `--reframe fit` | Whole screen (or a fixed `--zoom` region at `--focus-x/--focus-y`) over a blurred background |
| `--reframe crop` | Full-height slice of the screen at `--focus-x` |
| `--cut-silence` | Shortens pauses only where you are silent **and** the screen is frozen (`--min-pause 1.2`, `--silence-db -38`). Silent typing or installs are kept. |
| `--captions` | English captions via whisper.cpp: burned into TikTok/Discord (current word highlighted), `<name>.srt` written for YouTube |
| `--split` | Splits TikTok/Discord exports into parts of at most `--part-max 180` s, cut at the cleanest nearby sentence end / pause / screen change. Each part is labelled "Part k/N". YouTube stays whole. |
| `--clips` | Exports the best moments as vertical clips of their own (`<name>.tiktok.clip1.mp4`, ...), each titled at the top. Claude picks them from the transcript (`--clip-count 3`, `--clip-min 20`, `--clip-max 60`; needs `ANTHROPIC_API_KEY`), and every moment marked with the clip hotkey while recording becomes one (`--clip-replay 30`: the seconds before the press). See [Auto clips](#auto-clips). |
| `--chapters` | Drafts YouTube chapters (at least `--chapter-min 60` s apart) at the strongest breaks, titled from the first words spoken. Embedded in the YouTube file and written to `<name>.chapters.txt` to paste into the description. Best with `--captions`. |
| `--background harbor` | What is behind the recording: `blur` (default, the screen blurred), a gradient (`harbor ember slate moss rose sand`) or `#RRGGBB` |
| `--padding 0.05 --corners 0.025 --shadow 0.6` | Space around the recording (fraction of the short side), rounded corners, soft drop shadow |
| `--click-rings` | Mark each click (auto-zoom) |
| `--click-effect ring\|ripple\|dot` | How a click looks: one ring, two rings in a row, or a soft dot (default `ring`) |
| `--click-color white\|yellow\|teal\|pink` | The click effect's colour (default `white`) |
| `--cursor-size off\|normal\|large\|xl` | The cursor drawn on recordings made without one in the picture (default `normal`) |
| `--style-all` | Give YouTube and Discord the same look and auto-zoom; otherwise they are the plain recording, scaled |
| `--zoom-style 3d` | How the auto-zoom looks: `2d` (default, straight in), `3d` (the recording leans a little toward where you click, in perspective, and lies flat again when zoomed out) or `off` (never zoom, the whole screen) |
| `--noise ai` | Noise suppression on the voice: `standard` (default, FFmpeg filters), `ai` (DeepFilterNet3, built in, runs on the CPU: keyboard, fans, traffic, not only steady hiss) or `off` |
| `--no-echo-cancel` | Keep the speaker echo on the microphone (see below) |
| `--force` | Overwrite existing outputs (`run` refuses, `batch` skips recordings that are already done) |
| `--dry-run` | Print the ffmpeg graphs and commands |

`scaler batch <files or folders>` takes the same options as `run`. Folders are scanned for `.mkv .mp4 .mov .flv .ts`;
NovaScreen's own exports and OBS's remuxed duplicates (`rec.mkv` + `rec.mp4`) are ignored. With `--watch` it keeps
running and processes each recording once OBS has finished writing it (size stable and file no longer locked).

| Preset | Output |
|---|---|
| `tiktok` | 1080×1920, ≤60 fps, H.264 CQ 20 (≤20 Mbps), AAC 320k |
| `youtube` | Keeps aspect; sub-1440p landscape is lifted to 1440p (YouTube then uses VP9/AV1); CQ 18 |
| `discord` | Bitrate chosen to fit `--discord-mb` (default 10); resolution drops to 720p/480p at low bitrates. Refuses videos too long to look watchable. |

Audio for every preset: echo cancellation → noise suppression → high-pass 80 Hz (+ mains hum notches when
it hears hum) → two-pass loudnorm to −14 LUFS / −1.5 dBTP → 48 kHz. Disable the cleanup with
`--no-audio-clean` (or `--noise off`); choose an OBS track with `--audio-track N`.

Echo cancellation works on recordings from NovaScreen's own recorder, which keep the system sound on a track of
its own: that is exactly what the speakers played, so `voice.rs` finds how late it reaches the microphone
(phase-transform cross-correlation) and subtracts what the room did to it with a partitioned-block
frequency-domain adaptive filter (two filters, so talking over the sound never throws the output off). With
headphones there is no echo to find and nothing is done. DeepFilterNet3 comes from
[deep-filter-rt](https://crates.io/crates/deep-filter-rt) (MIT/Apache-2.0, the model built in).

### Privacy of the cursor log

`scaler track` and the recorder store cursor positions, clicks, the cursor's shape (arrow, text, hand or hidden), and the *time* of each key press. They never record which key was pressed.

## How auto-zoom renders

FFmpeg decodes raw frames → Rust crops the camera region with sub-pixel accuracy (`fast_image_resize`, Lanczos3) and places it over the background (blurred screen, gradient or colour; padding, anti-aliased rounded corners and the shadow are prepared once), draws click effects (ring, ripple or dot, in a chosen colour) and, for recordings made without the cursor, the cursor → FFmpeg encodes with NVENC. Frames travel over loopback TCP (Windows stdio pipes move only 4 KB at a time), and the compositor uses a small private thread pool so it does not starve the decoder. On an i5-14400F: about 118 fps from a 1440p60 source. Set `SCALER_PROFILE=1` to see where the time goes.
Every TikTok export goes through this compositor (also `fit` and `crop`), which is ~3× faster than the equivalent FFmpeg filter graph; YouTube and Discord do with `--style-all`.

The zoom rules and gradients come from Iitz (MIT, same author). A zoom starts at the click and is in 0.45 s
later (cubic-bezier 0.3, 0.45, 0.15, 1: moving at once, landing softly); the scale changes evenly to the eye (log
space) while the view glides to the click, and it eases back out over 0.6 s. With `3d` the compositor draws the
recording as a perspective quad (shadow and rings lean with it); it only costs time on zoomed frames.

## How parts and chapters are chosen

One analysis pass finds silences, frozen-screen stretches and scene changes; the transcript adds sentence ends.
Each candidate gets a strength (a sentence end followed by a long pause at a screen change scores highest).
Whisper tends to stretch words over pauses, so a sentence end is moved into the audio silence next to it.
Parts are cut near equal lengths at the strongest nearby candidate (one encode, split at forced keyframes);
chapters take the strongest candidates that are far enough apart. `SCALER_DEBUG=1` prints the candidates.

Example: a 1:52 lesson with section breaks at 0:20, 0:45, 1:08 and 1:30, exported to all three presets with
captions, 45 s parts and chapters, takes about 2.5 minutes on an RTX 5050 and finds all four breaks.

## Auto clips

With **Auto clips** on (`--clips`), a job also exports the moments that work on their own as short vertical clips,
with the clip's title in the top band and the captions (when on) below.

- **Picked by Claude.** The recording is transcribed (whisper, as for captions) and the transcript is sent to
  the Claude API (`claude-opus-5-5`) as numbered sentences. Only the words leave the PC, never the picture or the
  sound. Claude answers with structured JSON: which sentences each clip runs from and to, a hook title, a score
  and why. Sentence numbers rather than times mean it cannot invent a moment. Each clip is then cut in the pauses
  around its first and last sentence (the same breaks `--split` uses), kept within the length range, and
  overlapping picks lose to the better one. A request costs a few cents; the server-side fallback is on, so a
  declined request is retried on another model. Set `ANTHROPIC_API_KEY`, or in the desktop app paste a key under
  **System → Auto clips** (kept as `%LOCALAPPDATA%\scaler\anthropic-key.txt`). Without a key, only marked moments are clipped.
- **Marked while recording.** Press **Ctrl + Shift + F10** (or the star on the recording bar) right after something
  worth sharing: the moment is saved in the cursor log (`marks`), and the export clips the `--clip-replay` seconds
  before the press (30 by default), widened to whole sentences. Marked clips always win over Claude's picks.

All clips come from one encode: the recording is cut down to the clips back to back and the segment muxer writes
each to its own file, as with parts. Times in the report are on the full-length export's timeline.

## Recommended OBS settings

- Canvas and output: 2560×1440, 60 fps (extra pixels keep zoomed vertical video sharp)
- Encoder: NVENC HEVC, CQP 16–18; record to MKV
- Browser/IDE zoom 125–150%, editor font 18–22 pt, high-contrast theme

## TikTok upload checklist

- Settings → turn on **Upload HD**, turn **Data Saver** off
- Upload the exported file from tiktok.com/upload on desktop
- Don't add text or filters in TikTok's editor (it re-encodes)

## Layout

The names in the code (the `scaler-*` crates, the `scaler` command, the `%LOCALAPPDATA%\scaler` data folder,
the `SCALER_*` variables and `<name>.scaler.json`) are internal and stay as they are, so existing installs,
scripts and saved edits keep working.

```
crates/
  scaler-core/     engine library (shared by CLI, server, apps)
    probe.rs       ffprobe -> MediaInfo
    audio.rs       cleanup + two-pass loudnorm
    voice.rs       echo cancellation, DeepFilterNet noise suppression
    cuts.rs        silence ∩ freeze detection, cut plan, time mapping
    captions.rs    whisper-cli, word grouping, SRT / styled ASS
    cursor.rs      cursor log format (shared with the tracker)
    zoom.rs        clicks -> zoom segments, eased camera path, click rings
    sync.rs        measures how far a video lags its cursor log (from moves, or clicks)
    pointer.rs     the drawn cursor: arrow, text I-beam and hand sprites
    edit.rs        editor zooms and cuts, saved as <name>.scaler.json
    style.rs       backgrounds, padding, corners, shadow, layout
    render.rs      decode -> composite -> encode frame pipeline
    filters.rs     per-platform video filter graphs
    encoder.rs     NVENC detection, rate control args
    parts.rs       boundary candidates, split points, chapters
    clips.rs       auto clips: transcript -> Claude API -> clips at natural breaks; clip hotkey marks
    preset.rs      platforms, reframe modes, size targeting
    pipeline.rs    prepare once, encode per platform, progress events
    job.rs         one recording end to end (shared by every front-end), folder scanning
    queue.rs       the job queue (desktop app and web server)
    doctor.rs      machine checks, recording tips
    cancel.rs      stop the running job from another thread
  scaler-capture/  Windows input polling, obs-websocket client, cursor tracker, built-in screen recorder
  scaler-cli/      `scaler` command: probe, run, batch, track, doctor
apps/
  desktop/         Tauri 2 app: src/ (commands, recorder, editor, watch folder), frontend/ (React + shadcn/ui, also the web UI)
  server/          Axum web server: src/ (auth, uploads, jobs, web = embedded frontend/dist)
scripts/
  release.ps1      signed desktop release + latest.json for the in-app updater
```

Run the tests with `cargo test --workspace`; benchmark the compositor with
`cargo test --release -p scaler-core bench_compose -- --ignored --nocapture`.

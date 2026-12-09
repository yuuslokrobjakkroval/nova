// The built-in screen recorder (apps/desktop/src/record.rs, scaler-capture screen.rs):
// its choices (remembered), the live recording, and the calls into Rust.

import { invoke } from "@tauri-apps/api/core";
import { toast } from "sonner";
import { create } from "zustand";

import { backend, errorText, on } from "./backend";
import { basename } from "./format";
import { addPaths, useStore } from "./store";
import type { Monitor } from "./types";

export type RecMode = "screen" | "area" | "window";

export interface Area {
  monitor: number;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface WindowInfo {
  hwnd: string;
  title: string;
  exe: string;
  minimized: boolean;
}

export interface Sources {
  monitors: Monitor[];
  windows: WindowInfo[];
  devices: { microphones: string[]; cameras: string[]; speaker: string | null; speakers: string[] };
  nvenc: boolean;
  folder: string | null;
}

export type RecEvent =
  | { kind: "recording"; path: string; elapsed_s: number; bytes: number; marks: number }
  | { kind: "marked"; elapsed_s: number; marks: number }
  | { kind: "finishing" }
  | { kind: "saved"; path: string; cursor: string | null; duration_s: number; warning: string | null }
  | { kind: "failed"; error: string };

type Source = { kind: "monitor"; index: number } | ({ kind: "area" } & Area) | { kind: "window"; hwnd: string };

export interface RecPrefs {
  mode: RecMode;
  monitor: number | null;
  area: Area | null;
  window: { hwnd: string; title: string; exe: string } | null;
  microphone: string | null; // null = off
  camera: string | null;
  systemAudio: boolean;
  systemAudioDevice: string | null;
  fps: 30 | 60;
  folder: string | null; // null = Videos\Scaler
  countdown: boolean;
  minimize: boolean;
  autoQueue: boolean;
  /** Leave the cursor out of the video; exports and the editor draw it (Look: Cursor). */
  drawCursor: boolean;
  /** Instant replay: keep the last seconds, saved with the clip hotkey. */
  replay: boolean;
  replaySeconds: number;
}

const DEFAULT_PREFS: RecPrefs = {
  mode: "screen",
  monitor: null,
  area: null,
  window: null,
  microphone: null,
  camera: null,
  systemAudio: false,
  systemAudioDevice: null,
  fps: 30,
  folder: null,
  countdown: true,
  minimize: true,
  autoQueue: false,
  drawCursor: true,
  replay: false,
  replaySeconds: 30,
};

const PREFS_KEY = "scaler.rec";

function loadPrefs(): RecPrefs {
  try {
    return { ...DEFAULT_PREFS, ...JSON.parse(localStorage.getItem(PREFS_KEY) || "{}") };
  } catch {
    return { ...DEFAULT_PREFS };
  }
}

export type RecPhase = "idle" | "countdown" | "starting" | "recording" | "finishing";

export interface LastTake {
  path: string;
  cursor: string | null;
  duration_s: number;
  warning: string | null;
}

interface RecStore {
  prefs: RecPrefs;
  sources: Sources | null;
  loading: boolean;
  phase: RecPhase;
  count: number; // countdown number
  elapsed: number;
  bytes: number;
  /** Moments marked with the clip hotkey in this recording. */
  marks: number;
  path: string | null;
  last: LastTake | null;
  setPrefs: (p: Partial<RecPrefs>) => void;
}

export const useRec = create<RecStore>((set, get) => ({
  prefs: loadPrefs(),
  sources: null,
  loading: false,
  phase: "idle",
  count: 0,
  elapsed: 0,
  bytes: 0,
  marks: 0,
  path: null,
  last: null,
  setPrefs: (p) => {
    const prefs = { ...get().prefs, ...p };
    localStorage.setItem(PREFS_KEY, JSON.stringify(prefs));
    set({ prefs });
  },
}));

export const HOTKEY_LABEL = "Ctrl + Shift + F9";
/** Marks the last seconds of a recording as a clip (apps/desktop/src/record.rs CLIP_HOTKEY). */
export const CLIP_HOTKEY_LABEL = "Ctrl + Shift + F10";

export const rec = {
  sources: () => invoke<Sources>("rec_sources"),
  windows: () => invoke<WindowInfo[]>("rec_windows"),
  status: () => invoke<{ running: boolean; last: RecEvent | null }>("rec_status"),
  start: (opts: unknown, minimize: boolean, quiet: boolean) => invoke<string>("rec_start", { opts, minimize, quiet }),
  stop: () => invoke<void>("rec_stop"),
  /** Mark the moment just recorded as a clip; false when nothing is recording. */
  mark: () => invoke<boolean>("rec_mark"),
  pickRegion: (monitor: number) => invoke<void>("rec_pick_region", { monitor }),
  regionDone: (area: Area | null) => invoke<void>("rec_region_done", { area }),
};

/** Load monitors, windows and devices; forget remembered devices that are gone. */
export async function loadSources() {
  const st = useRec.getState();
  if (st.loading) return;
  useRec.setState({ loading: true });
  try {
    const s = await rec.sources();
    useRec.setState({ sources: s });
    const p = useRec.getState().prefs;
    const patch: Partial<RecPrefs> = {};
    if (p.monitor === null || !s.monitors.some((m) => m.index === p.monitor)) patch.monitor = s.monitors.find((m) => m.primary)?.index ?? 0;
    if (p.microphone && !s.devices.microphones.includes(p.microphone)) patch.microphone = null;
    if (p.camera && !s.devices.cameras.includes(p.camera)) patch.camera = null;
    if (p.systemAudioDevice && !s.devices.speakers.includes(p.systemAudioDevice)) {
      patch.systemAudio = false;
      patch.systemAudioDevice = null;
    }
    if (p.window && !s.windows.some((w) => w.hwnd === p.window!.hwnd)) {
      // Windows get new handles when reopened: find the same app and title again.
      const again = s.windows.find((w) => w.exe === p.window!.exe && w.title === p.window!.title);
      patch.window = again ? { hwnd: again.hwnd, title: again.title, exe: again.exe } : null;
    }
    if (Object.keys(patch).length) st.setPrefs(patch);
  } catch (e) {
    toast.error(`Could not list screens and devices: ${errorText(e)}`);
  } finally {
    useRec.setState({ loading: false });
  }
}

export async function refreshWindows() {
  try {
    const windows = await rec.windows();
    useRec.setState((s) => ({ sources: s.sources ? { ...s.sources, windows } : s.sources }));
  } catch (e) {
    console.error(e);
  }
}

function source(p: RecPrefs): Source | string {
  if (p.mode === "screen") return { kind: "monitor", index: p.monitor ?? 0 };
  if (p.mode === "area") return p.area ? { kind: "area", ...p.area } : "Select the area to record first.";
  return p.window ? { kind: "window", hwnd: p.window.hwnd } : "Choose the window to record first.";
}

/** What is missing before recording can start, or null. */
export function blocker(p: RecPrefs): string | null {
  const s = source(p);
  return typeof s === "string" ? s : null;
}

let countdownTimer: ReturnType<typeof setInterval> | null = null;

/** quiet: from the hotkey, maybe inside a game: start at once (no countdown), and the
 *  app does not minimize or come back; a sound confirms instead. */
export async function startRecording(quiet = false) {
  const st = useRec.getState();
  if (st.phase !== "idle") return;
  const src = source(st.prefs);
  if (typeof src === "string") return void toast.error(src);
  if (st.prefs.countdown && !quiet) {
    useRec.setState({ phase: "countdown", count: 3 });
    await new Promise<void>((done) => {
      countdownTimer = setInterval(() => {
        const n = useRec.getState().count - 1;
        if (n <= 0 || useRec.getState().phase !== "countdown") {
          clearInterval(countdownTimer!);
          countdownTimer = null;
          done();
        } else useRec.setState({ count: n });
      }, 1000);
    });
    if (useRec.getState().phase !== "countdown") return; // cancelled
  }
  await begin(src, quiet);
}

export function cancelCountdown() {
  if (useRec.getState().phase === "countdown") useRec.setState({ phase: "idle", count: 0 });
}

async function begin(src: Source, quiet: boolean) {
  const p = useRec.getState().prefs;
  const folder = p.folder ?? useRec.getState().sources?.folder;
  if (!folder) return void toast.error("Choose a folder for recordings first.");
  useRec.setState({ phase: "starting", elapsed: 0, bytes: 0, marks: 0 });
  try {
    const path = await rec.start(
      {
        source: src,
        microphone: p.microphone,
        camera: p.camera,
        system_audio: p.systemAudio,
        system_audio_device: p.systemAudioDevice,
        fps: p.fps,
        folder,
        draw_cursor: p.drawCursor,
      },
      p.minimize,
      quiet,
    );
    useRec.setState({ phase: "recording", path });
  } catch (e) {
    useRec.setState({ phase: "idle" });
    toast.error(`Recording did not start: ${errorText(e)}`);
  }
}

export async function stopRecording() {
  const phase = useRec.getState().phase;
  if (phase === "countdown") return cancelCountdown();
  if (phase !== "recording" && phase !== "starting") return;
  useRec.setState({ phase: "finishing" });
  try {
    await rec.stop();
  } catch (e) {
    toast.error(errorText(e));
  }
}

/** Start, or stop, from the hotkey or the big button. */
export function toggleRecording(quiet = false) {
  const phase = useRec.getState().phase;
  if (phase === "idle") void startRecording(quiet);
  else void stopRecording();
}

export async function pickArea() {
  const p = useRec.getState().prefs;
  useRec.getState().setPrefs({ mode: "area" });
  try {
    await rec.pickRegion(p.area?.monitor ?? p.monitor ?? 0);
  } catch (e) {
    toast.error(errorText(e));
  }
}

function onRec(ev: RecEvent) {
  if (ev.kind === "recording") {
    useRec.setState((s) => ({ phase: s.phase === "finishing" ? "finishing" : "recording", elapsed: ev.elapsed_s, bytes: ev.bytes, marks: ev.marks ?? 0, path: ev.path }));
  } else if (ev.kind === "marked") {
    useRec.setState({ marks: ev.marks });
  } else if (ev.kind === "finishing") {
    useRec.setState({ phase: "finishing" });
  } else if (ev.kind === "saved") {
    useRec.setState({ phase: "idle", last: { path: ev.path, cursor: ev.cursor, duration_s: ev.duration_s, warning: ev.warning } });
    if (ev.warning) toast.warning(`Saved ${basename(ev.path)}, but ${ev.warning}`);
    else
      toast.success(`Recording saved: ${basename(ev.path)}`, {
        action: { label: "Show", onClick: () => void backend.reveal(ev.path) },
      });
    const marks = useRec.getState().marks;
    if (marks > 0 && !useStore.getState().settings.clips)
      toast.info(`${marks} moment${marks === 1 ? "" : "s"} marked for clips. Turn on Auto clips in the export settings to export them.`, { duration: 10000 });
    if (useRec.getState().prefs.autoQueue) void addPaths([ev.path]);
  } else if (ev.kind === "failed") {
    useRec.setState({ phase: "idle" });
    toast.error(`Recording failed: ${ev.error}`, { duration: 15000 });
  }
}

// The launch bar and the main window share these preferences: follow each other's changes.
if (typeof window !== "undefined") {
  window.addEventListener("storage", (e) => {
    if (e.key === PREFS_KEY) useRec.setState({ prefs: loadPrefs() });
  });
}

/** Main window: follow the recorder's events. Returns the unsubscribe promises. */
export function subscribeRecorder() {
  void rec.status().then((s) => {
    if (s.running) useRec.setState({ phase: "recording" });
  }, () => {});
  return [
    on("rec", onRec),
    on("rec-hotkey", () => toggleRecording(true)),
    on("region-picked", (area) => {
      if (area) useRec.getState().setPrefs({ mode: "area", area, monitor: area.monitor });
    }),
    // Recorded from the launch bar: straight into the editor.
    on("bar-take", (path) => void import("./editor").then((m) => m.openInEditor(path))),
  ];
}

// App state: export settings (persisted), UI prefs (persisted), and live data from the backend.

import { create } from "zustand";

import { backend, errorText } from "./backend";
import { isDesktop } from "./platform";
import type { Check, JobSpec, JobView, Monitor, Platform, TrackerEvent } from "./types";
import { NO_UPDATE, type UpdateInfo } from "./update-state";
import type { UploadView } from "./web";
import { web } from "./web";
import { toast } from "sonner";

export type Reframe = "" | "auto" | "fit" | "crop";
/** Auto-zoom: never, straight in, or leaning in 3D (style.rs ZoomLook). */
export type ZoomLook = "off" | "2d" | "3d";
/** Noise suppression on the voice: none, the classic filters, or DeepFilterNet. */
export type Noise = "off" | "standard" | "ai";
/** How a click is shown (style.rs ClickEffect), and its colour (ClickColor). */
export type ClickEffect = "ring" | "ripple" | "dot";
export type ClickColor = "white" | "yellow" | "teal" | "pink";
/** The cursor Scaler draws on recordings made without one (style.rs CursorSize). */
export type CursorSize = "off" | "normal" | "large" | "xl";

export interface Settings {
  presets: Platform[];
  out_dir: string | null;
  reframe: Reframe; // "" = automatic
  zoom_auto: number;
  /** Auto-zoom: zoom out after this many seconds without a click (1.5 or 3). */
  zoom_out_after: number;
  zoom_fit: number;
  focus_x: number;
  window_aspect: number;
  cut_silence: boolean;
  captions: boolean;
  caption_prompt: string;
  split: boolean;
  part_max: number;
  chapters: boolean;
  chapter_min: number;
  /** Auto clips: Claude's picks from the transcript plus moments marked with the clip hotkey. */
  clips: boolean;
  clip_count: number;
  /** Clip length range as "min-max" seconds. */
  clip_len: string;
  clip_replay: number;
  sharpen: number;
  clean_audio: boolean;
  noise: Noise;
  echo_cancel: boolean;
  audio_track: number;
  system_volume: number;
  discord_mb: number;
  cursor_offset: number;
  cpu: boolean;
  force: boolean;
  // look (scaler-core style.rs)
  backdrop: string;
  padding: number;
  corners: number;
  shadow: number;
  click_rings: boolean;
  click_effect: ClickEffect;
  click_color: ClickColor;
  cursor_size: CursorSize;
  style_all: boolean;
  zoom_look: ZoomLook;
}

export const DEFAULT_SETTINGS: Settings = {
  presets: ["tiktok"],
  out_dir: null,
  reframe: "",
  zoom_auto: 1.8,
  zoom_out_after: 1.5,
  zoom_fit: 1.0,
  focus_x: 0.5,
  window_aspect: 1,
  cut_silence: true,
  captions: true,
  caption_prompt: "",
  split: false,
  part_max: 180,
  chapters: false,
  chapter_min: 60,
  clips: false,
  clip_count: 3,
  clip_len: "20-60",
  clip_replay: 30,
  sharpen: 0.4,
  clean_audio: true,
  noise: "ai",
  echo_cancel: true,
  audio_track: 0,
  system_volume: 0.5,
  discord_mb: 10,
  cursor_offset: 0,
  cpu: false,
  force: false,
  backdrop: "harbor",
  padding: 0.05,
  corners: 0.025,
  shadow: 0.6,
  click_rings: true,
  click_effect: "ring",
  click_color: "white",
  cursor_size: "normal",
  style_all: true,
  zoom_look: "2d",
};

/** Settings saved by older versions: voice cleanup off meant no noise suppression. */
function loadSettings(): Settings {
  const s = load("scaler.settings", DEFAULT_SETTINGS);
  try {
    const raw = JSON.parse(localStorage.getItem("scaler.settings") || "{}");
    if (raw.noise === undefined && raw.clean_audio === false) s.noise = "off";
  } catch {
    /* defaults */
  }
  return s;
}

export interface UiPrefs {
  trackerAuto: boolean;
  monitor: number | null;
  obsUrl: string;
  password: string; // kept on disk only when `remember` is on
  remember: boolean;
  watchFolder: string | null;
  watching: boolean;
  autoUpdate: boolean;
}

export const DEFAULT_UI: UiPrefs = {
  trackerAuto: false,
  monitor: null,
  obsUrl: "ws://127.0.0.1:4455",
  password: "",
  remember: false,
  watchFolder: null,
  watching: false,
  autoUpdate: true,
};

function load<T extends object>(key: string, defaults: T): T {
  try {
    return { ...defaults, ...JSON.parse(localStorage.getItem(key) || "{}") };
  } catch {
    return { ...defaults };
  }
}

export interface Caps {
  ready: boolean; // doctor finished
  ffmpeg: boolean;
  gpu: boolean;
  whisper: boolean;
}

export type Page = "library" | "record" | "edit" | "queue" | "tracker" | "watch" | "system";

interface Store {
  page: Page;
  settings: Settings;
  ui: UiPrefs;
  jobs: Record<number, JobView>;
  /** When each running job entered its current stage (ms), for the time-left estimate. */
  stageStart: Record<number, { stage: string; at: number }>;
  checks: Check[];
  caps: Caps;
  dataDir: string;
  monitors: Monitor[];
  tracker: { running: boolean; last: TrackerEvent | null };
  watch: { folder: string | null };
  dropHover: boolean;

  // browser mode (scaler-server)
  authed: boolean | null; // null until the first request answers
  live: boolean;
  serverVersion: string;
  maxUpload: number;
  uploads: UploadView[];
  /** The in-page video player (browser mode). */
  player: { title: string; url: string } | null;
  /** Export settings drawer on narrow screens. */
  settingsOpen: boolean;
  /** Desktop: the exports drawer. */
  exportsOpen: boolean;

  // desktop updates
  update: UpdateInfo;

  setPage: (p: Page) => void;
  setSettings: (patch: Partial<Settings>) => void;
  resetSettings: () => void;
  setUi: (patch: Partial<UiPrefs>) => void;
  spec: () => JobSpec;

  upsertJob: (j: JobView) => void;
  progress: (id: number, stage: string, progress: number) => void;
  dropJobs: (id: number | null) => void;
  forgetJob: (id: number) => void;
}

export const useStore = create<Store>((set, get) => ({
  page: isDesktop ? "library" : "queue",
  settings: loadSettings(),
  ui: load("scaler.ui", DEFAULT_UI),
  jobs: {},
  stageStart: {},
  checks: [],
  caps: { ready: false, ffmpeg: true, gpu: true, whisper: true },
  dataDir: "",
  monitors: [],
  tracker: { running: false, last: null },
  watch: { folder: null },
  dropHover: false,

  authed: null,
  live: false,
  serverVersion: "",
  maxUpload: 0,
  uploads: [],
  player: null,
  settingsOpen: false,
  exportsOpen: false,

  update: NO_UPDATE,

  setPage: (page) => set({ page }),

  setSettings: (patch) => {
    const settings = { ...get().settings, ...patch };
    if (patch.presets) settings.presets = (["tiktok", "youtube", "discord"] as Platform[]).filter((p) => settings.presets.includes(p));
    set({ settings });
    localStorage.setItem("scaler.settings", JSON.stringify(settings));
    if (get().watch.folder) backend.watchSetSpec(get().spec()).catch(() => {});
  },
  resetSettings: () => get().setSettings({ ...DEFAULT_SETTINGS }),

  setUi: (patch) => {
    const ui = { ...get().ui, ...patch };
    set({ ui });
    localStorage.setItem("scaler.ui", JSON.stringify({ ...ui, password: ui.remember ? ui.password : "" }));
  },

  spec: () => {
    const s = get().settings;
    const reframe = s.reframe || null;
    const zoom = reframe === "auto" ? s.zoom_auto : reframe === "fit" ? s.zoom_fit : null;
    return {
      presets: s.presets,
      out_dir: isDesktop ? s.out_dir : null,
      reframe,
      zoom,
      window_aspect: Number(s.window_aspect),
      cursor_offset: Number(s.cursor_offset) || 0,
      zoom_out_after: Number(s.zoom_out_after) || 1.5,
      focus_x: Number(s.focus_x),
      focus_y: 0.5,
      cut_silence: s.cut_silence,
      captions: s.captions && get().caps.whisper,
      caption_prompt: s.caption_prompt.trim() || null,
      split: s.split,
      part_max: Number(s.part_max),
      chapters: s.chapters,
      chapter_min: Number(s.chapter_min),
      clips: s.clips && get().caps.whisper,
      clip_count: Number(s.clip_count),
      clip_min: Number(s.clip_len.split("-")[0]) || 20,
      clip_max: Number(s.clip_len.split("-")[1]) || 60,
      clip_replay: Number(s.clip_replay) || 30,
      sharpen: Number(s.sharpen),
      clean_audio: s.noise !== "off",
      noise: s.noise,
      echo_cancel: s.echo_cancel,
      audio_track: Number(s.audio_track) || 0,
      system_volume: Number(s.system_volume),
      discord_mb: Number(s.discord_mb),
      cpu: isDesktop && s.cpu,
      force: isDesktop && s.force,
      style: {
        backdrop: s.backdrop,
        padding: Number(s.padding),
        corners: Number(s.corners),
        shadow: Number(s.shadow),
        click_rings: s.click_rings,
        click_effect: s.click_effect,
        click_color: s.click_color,
        cursor: s.cursor_size,
        landscape: s.style_all,
        zoom: s.zoom_look,
      },
    };
  },

  upsertJob: (j) => set((st) => ({ jobs: { ...st.jobs, [j.id]: j } })),
  progress: (id, stage, progress) =>
    set((st) => {
      const j = st.jobs[id];
      if (!j) return {};
      const prev = st.stageStart[id];
      const stageStart = prev?.stage === stage ? st.stageStart : { ...st.stageStart, [id]: { stage, at: performance.now() } };
      return { jobs: { ...st.jobs, [id]: { ...j, stage, progress } }, stageStart };
    }),
  dropJobs: (id) =>
    set((st) => {
      const jobs = { ...st.jobs };
      for (const j of Object.values(jobs)) {
        if ((id === null || j.id === id) && j.state !== "queued" && j.state !== "running") delete jobs[j.id];
      }
      return { jobs };
    }),
  forgetJob: (id) =>
    set((st) => {
      const jobs = { ...st.jobs };
      delete jobs[id];
      return { jobs };
    }),
}));

// ---- actions shared by several screens ----------------------------------------------

export function fail(e: unknown) {
  toast.error(errorText(e));
}

export async function addPaths(paths: string[] | null | undefined) {
  if (!paths?.length) return;
  const st = useStore.getState();
  if (!st.settings.presets.length) return void toast.error("Choose at least one platform first.");
  if (!st.caps.ffmpeg) return void toast.error("FFmpeg is missing. Open System for details.");
  try {
    const r = await backend.addFiles(paths, st.spec());
    r.added.forEach(st.upsertJob);
    if (r.added.length) {
      if (isDesktop)
        toast.success(`Exporting ${r.added.length > 1 ? `${r.added.length} recordings` : r.added[0].name}`, {
          action: { label: "Show", onClick: () => useStore.setState({ exportsOpen: true }) },
        });
      else {
        toast.success(`Added ${r.added.length} recording${r.added.length > 1 ? "s" : ""} to the queue`);
        st.setPage("queue");
      }
    } else if (r.ignored.length) {
      const names = r.ignored.map((p) => p.split(/[\\/]/).pop()).join(", ");
      toast.error(`Nothing added: ${names} ${r.ignored.length > 1 ? "are" : "is"} not a recording or already queued.`);
    }
  } catch (e) {
    fail(e);
  }
}

export async function startTracker() {
  const { ui } = useStore.getState();
  try {
    await backend.trackerStart(ui.obsUrl, ui.password || null, ui.monitor);
    useStore.setState({ tracker: { running: true, last: { kind: "waiting", url: ui.obsUrl } } });
  } catch (e) {
    fail(e);
  }
}

export async function stopTracker() {
  try {
    await backend.trackerStop();
  } catch (e) {
    fail(e);
  }
  useStore.setState({ tracker: { running: false, last: { kind: "stopped" } } });
}

export async function startWatch() {
  const st = useStore.getState();
  if (!st.ui.watchFolder) return;
  try {
    const r = await backend.watchStart(st.ui.watchFolder, st.spec());
    useStore.setState({ watch: { folder: r.folder } });
    st.setUi({ watching: true });
  } catch (e) {
    fail(e);
    useStore.setState({ watch: { folder: null } });
    st.setUi({ watching: false });
  }
}

export async function stopWatch() {
  try {
    await backend.watchStop();
  } catch (e) {
    fail(e);
  }
  useStore.setState({ watch: { folder: null } });
  useStore.getState().setUi({ watching: false });
}

export async function runDoctor() {
  let checks: Check[] = [];
  try {
    if (isDesktop) checks = await backend.doctor();
    else {
      const st = await web.status();
      checks = st.checks;
      useStore.setState({ authed: true, serverVersion: st.version, maxUpload: st.max_upload });
    }
  } catch (e) {
    if ((e as { status?: number }).status === 401) return; // not logged in yet: the app shows the log-in form
    console.error(e);
  }
  const get = (n: string) => checks.find((c) => c.name === n);
  useStore.setState({
    checks,
    caps: {
      ready: true,
      ffmpeg: !!get("ffmpeg")?.ok,
      gpu: !!get("encoder")?.ok,
      whisper: !!get("whisper")?.ok && !!get("model")?.ok,
    },
  });
}

export async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    toast.success("Copied");
  } catch (e) {
    fail(e);
  }
}

// ---- job actions (desktop: Tauri commands; browser: the server API) ---------------------

export async function cancelJob(id: number) {
  try {
    if (isDesktop) await backend.cancelJob(id);
    else await web.cancelJob(id);
  } catch (e) {
    fail(e);
  }
}

/** Run a finished job again with the current settings. */
export async function retryJob(id: number) {
  const st = useStore.getState();
  if (!st.settings.presets.length) return void toast.error("Choose at least one platform first.");
  try {
    if (isDesktop) await backend.retryJob(id, st.spec());
    else st.upsertJob(await web.retryJob(id, st.spec()));
  } catch (e) {
    fail(e);
  }
}

/** Desktop: drop from the list (files stay). Browser: delete the job and its exports from the server. */
export async function removeJob(id: number) {
  try {
    if (isDesktop) {
      await backend.removeJobs(id);
      useStore.getState().dropJobs(id);
    } else {
      await web.deleteJob(id);
      useStore.getState().forgetJob(id);
    }
  } catch (e) {
    fail(e);
  }
}

export async function clearFinished() {
  const st = useStore.getState();
  try {
    if (isDesktop) {
      await backend.removeJobs(null);
      st.dropJobs(null);
    } else {
      for (const j of Object.values(st.jobs)) {
        if (j.state !== "queued" && j.state !== "running") {
          await web.deleteJob(j.id);
          useStore.getState().forgetJob(j.id);
        }
      }
    }
  } catch (e) {
    fail(e);
  }
}

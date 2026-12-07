// The editor: one open recording, its zooms and cuts, the preview camera and the playhead.
// Zooms and cuts are saved next to the recording (<name>.scaler.json, scaler-core edit.rs),
// so every later export of it, from anywhere, keeps them.

import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { toast } from "sonner";
import { create } from "zustand";

import { backend, errorText, on } from "./backend";
import { basename } from "./format";
import { fail, useStore } from "./store";

export interface ZoomEdit {
  start: number;
  end: number;
  depth: number;
  x: number;
  y: number;
  follow: boolean;
}

export interface Span {
  start: number;
  end: number;
}

export interface Edit {
  version?: number;
  /** null: zooms come from the clicks. */
  zooms: ZoomEdit[] | null;
  cuts: Span[];
}

/** apps/desktop/src/editor.rs EditorData */
export interface EditorData {
  path: string;
  width: number;
  height: number;
  fps: number;
  duration: number;
  codec: string;
  has_audio: boolean;
  playable: boolean;
  has_cursor: boolean;
  clicks: [number, number, number][];
  /** No cursor in the picture: the preview draws it from these (Scaler's recorder). */
  cursor_drawn: boolean;
  moves: [number, number, number][];
  shapes: [number, number][];
  auto_zooms: ZoomEdit[];
  saved: Edit | null;
}

export type View = "9:16" | "16:9";
export type Selection = { kind: "zoom" | "cut"; i: number } | null;
type Snapshot = { zooms: ZoomEdit[]; manual: boolean; cuts: Span[] };

/** Camera samples per second (editor.rs editor_camera). */
export const CAM_FPS = 30;
export const MIN_ZOOM_S = 0.4;

interface EditorStore {
  data: EditorData | null;
  loading: string | null;
  /** The video URL for <video>: the recording, or its preview copy. */
  src: string | null;
  /** Making a preview copy: 0-1. */
  proxy: number | null;

  zooms: ZoomEdit[];
  /** The zooms were changed by hand (else they follow the clicks). */
  manual: boolean;
  cuts: Span[];
  selected: Selection;
  view: View;

  /** x, y, w, h as fractions of the frame, CAM_FPS per second of the recording. */
  cams: [number, number, number, number][];
  peaks: number[];

  time: number;
  playing: boolean;
  /** Timeline scale. */
  pxPerSec: number;
  saved: "saved" | "saving" | "unsaved" | "error";

  past: Snapshot[];
  future: Snapshot[];
}

const EMPTY: EditorStore = {
  data: null,
  loading: null,
  src: null,
  proxy: null,
  zooms: [],
  manual: false,
  cuts: [],
  selected: null,
  view: "9:16",
  cams: [],
  peaks: [],
  time: 0,
  playing: false,
  pxPerSec: 40,
  saved: "saved",
  past: [],
  future: [],
};

export const useEditor = create<EditorStore>(() => ({ ...EMPTY, view: (localStorage.getItem("scaler.editor.view") as View) || "9:16" }));

// ---- helpers ------------------------------------------------------------------------------

function zoomSettings() {
  const s = useStore.getState().settings;
  // Zoom out after this long without a click (zoom.rs ZoomSettings::zoom_out_after).
  const after = Number(s.zoom_out_after) || 1.5;
  return {
    window_aspect: Number(s.window_aspect) || 1,
    zoom_in: Number(s.zoom_auto) || 1.8,
    offset_s: Number(s.cursor_offset) || 0,
    group_gap_s: after,
    hold_s: after,
  };
}

/** The auto-zoom is turned off: the whole recording all the time. */
export function zoomOff(): boolean {
  return useStore.getState().settings.zoom_look === "off";
}

/** Width / height of the recording's box in the preview (same rule as pipeline.rs render_frame). */
export function viewAspect(view: View, d: EditorData): number {
  if (view === "16:9") return (d.width & ~1) / (d.height & ~1);
  const a = zoomOff() ? d.width / d.height : zoomSettings().window_aspect;
  return Math.min(16 / 9, Math.max(9 / 16, a));
}

/** The 3D lean for a camera rect (normalised), the same sum as zoom.rs `tilt`: degrees about
 * x (positive: the bottom comes closer) and y (positive: the right side comes closer). */
export function tiltAt(cam: [number, number, number, number], aspect: number, d: EditorData): { rx: number; ry: number; amount: number } {
  const srcAspect = d.width / d.height;
  const fullW = aspect < srcAspect ? aspect / srcAspect : 1;
  const z = fullW / Math.max(cam[2], 1e-3);
  const p = Math.min(1, Math.max(0, (z - 1) / 0.6));
  const amount = p * p * (3 - 2 * p);
  if (amount <= 0) return { rx: 0, ry: 0, amount: 0 };
  const clamp = (v: number) => Math.min(1, Math.max(-1, v));
  const nx = clamp((cam[0] + cam[2] / 2 - 0.5) / 0.3);
  const ny = clamp((cam[1] + cam[3] / 2 - 0.5) / 0.3);
  return { ry: 9 * nx * amount, rx: Math.min(9.5, Math.max(-6, 3.5 + 6 * ny)) * amount, amount };
}

export function camAt(cams: EditorStore["cams"], t: number): [number, number, number, number] {
  if (!cams.length) return [0, 0, 1, 1];
  const f = Math.max(0, Math.min(cams.length - 1, t * CAM_FPS));
  const i = Math.floor(f),
    k = f - i;
  const a = cams[i],
    b = cams[Math.min(cams.length - 1, i + 1)];
  return [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k, a[3] + (b[3] - a[3]) * k];
}

/** Cuts sorted and merged (edit.rs merged_cuts). */
export function mergedCuts(cuts: Span[], duration: number): Span[] {
  const c = cuts
    .map((s) => ({ start: Math.max(0, s.start), end: Math.min(duration, s.end) }))
    .filter((s) => s.end - s.start > 0.01)
    .sort((a, b) => a.start - b.start);
  const out: Span[] = [];
  for (const s of c) {
    const l = out[out.length - 1];
    if (l && s.start <= l.end) l.end = Math.max(l.end, s.end);
    else out.push({ ...s });
  }
  return out;
}

/** Length after the cuts. */
export function keptLength(): number {
  const { data, cuts } = useEditor.getState();
  if (!data) return 0;
  return data.duration - mergedCuts(cuts, data.duration).reduce((a, s) => a + s.end - s.start, 0);
}

export function currentEdit(): Edit {
  const { manual, zooms, cuts, data } = useEditor.getState();
  return { version: 1, zooms: manual ? zooms.map((z) => ({ ...z })) : null, cuts: data ? mergedCuts(cuts, data.duration) : cuts };
}

// ---- loading ------------------------------------------------------------------------------

let unlistenProxy: Promise<() => void> | null = null;

export async function openInEditor(path: string) {
  useStore.getState().setPage("edit");
  await flushSave();
  useEditor.setState({ ...EMPTY, view: useEditor.getState().view, pxPerSec: useEditor.getState().pxPerSec, loading: basename(path) });
  try {
    const d = await invoke<EditorData>("editor_open", { path, zoom: zoomSettings() });
    const saved = d.saved;
    // A zoom may hold past the end of the recording; show it ending there.
    const inside = (zs: ZoomEdit[]) => zs.filter((z) => z.start < d.duration).map((z) => ({ ...z, end: Math.min(z.end, d.duration) }));
    useEditor.setState({
      data: d,
      loading: null,
      zooms: inside(saved?.zooms ?? d.auto_zooms),
      manual: !!saved?.zooms,
      cuts: saved?.cuts ?? [],
      saved: "saved",
    });
    void refreshCamera(true);
    if (d.has_audio)
      invoke<number[]>("editor_peaks", { path })
        .then((peaks) => useEditor.getState().data?.path === path && useEditor.setState({ peaks }))
        .catch(() => {});
    if (d.playable) useEditor.setState({ src: convertFileSrc(path) });
    else {
      useEditor.setState({ proxy: 0 });
      unlistenProxy ??= on("editor-proxy", (p) => useEditor.setState((s) => (s.proxy === null ? {} : { proxy: p })));
      const copy = await invoke<string>("editor_proxy", { path, duration: d.duration });
      if (useEditor.getState().data?.path === path) useEditor.setState({ src: convertFileSrc(copy), proxy: null });
    }
  } catch (e) {
    useEditor.setState({ loading: null, proxy: null });
    toast.error(`Could not open ${basename(path)}: ${errorText(e)}`);
  }
}

export async function pickAndOpen() {
  try {
    const paths = await backend.pickFiles();
    if (paths[0]) await openInEditor(paths[0]);
  } catch (e) {
    fail(e);
  }
}

export function closeEditor() {
  void flushSave();
  useEditor.setState({ ...EMPTY, view: useEditor.getState().view, pxPerSec: useEditor.getState().pxPerSec });
}

// ---- camera -------------------------------------------------------------------------------

let camTimer: ReturnType<typeof setTimeout> | undefined;
let camSeq = 0;

export function refreshCamera(now = false) {
  clearTimeout(camTimer);
  const run = async () => {
    const { data, zooms, view } = useEditor.getState();
    if (!data) return;
    const seq = ++camSeq;
    try {
      const cams = await invoke<EditorStore["cams"]>("editor_camera", {
        path: data.path,
        zoom: zoomSettings(),
        zooms: zoomOff() ? [] : zooms,
        aspect: viewAspect(view, data),
        width: data.width & ~1,
        height: data.height & ~1,
        duration: data.duration,
        fps: CAM_FPS,
      });
      if (seq === camSeq) useEditor.setState({ cams });
    } catch (e) {
      console.error(e);
    }
  };
  if (now) return run();
  camTimer = setTimeout(run, 60);
}

export function setView(view: View) {
  localStorage.setItem("scaler.editor.view", view);
  useEditor.setState({ view });
  void refreshCamera(true);
}

// ---- saving -------------------------------------------------------------------------------

let saveTimer: ReturnType<typeof setTimeout> | undefined;

async function save() {
  const { data } = useEditor.getState();
  if (!data) return;
  clearTimeout(saveTimer);
  saveTimer = undefined;
  useEditor.setState({ saved: "saving" });
  try {
    await invoke("editor_save", { path: data.path, edit: currentEdit() });
    if (useEditor.getState().data?.path === data.path && useEditor.getState().saved === "saving") useEditor.setState({ saved: "saved" });
  } catch (e) {
    useEditor.setState({ saved: "error" });
    toast.error(`Edits not saved: ${errorText(e)}`);
  }
}

function scheduleSave() {
  clearTimeout(saveTimer);
  useEditor.setState({ saved: "unsaved" });
  saveTimer = setTimeout(() => void save(), 600);
}

export async function flushSave() {
  if (saveTimer !== undefined) await save();
}

// ---- changes (undoable) -------------------------------------------------------------------

function snapshot(): Snapshot {
  const { zooms, manual, cuts } = useEditor.getState();
  return { zooms: zooms.map((z) => ({ ...z })), manual, cuts: cuts.map((c) => ({ ...c })) };
}

/** Remember the state before a change (call once per drag, before the first move). */
export function checkpoint() {
  useEditor.setState((s) => ({ past: [...s.past.slice(-99), snapshot()], future: [] }));
}

function changed(zoomsChanged: boolean) {
  scheduleSave();
  if (zoomsChanged) refreshCamera();
}

/** Change the zooms; they are manual from now on. */
export function setZooms(zooms: ZoomEdit[], opts: { checkpoint?: boolean } = {}) {
  if (opts.checkpoint !== false) checkpoint();
  useEditor.setState({ zooms, manual: true });
  changed(true);
}

export function setCuts(cuts: Span[], opts: { checkpoint?: boolean } = {}) {
  if (opts.checkpoint !== false) checkpoint();
  useEditor.setState({ cuts });
  changed(false);
}

export function updateZoom(i: number, patch: Partial<ZoomEdit>, opts: { checkpoint?: boolean } = {}) {
  const zooms = useEditor.getState().zooms.map((z, j) => (j === i ? { ...z, ...patch } : z));
  setZooms(zooms, opts);
}

export function addZoomAt(t: number) {
  const { data, zooms, cams } = useEditor.getState();
  if (!data) return;
  const len = 2.5;
  let start = Math.max(0, Math.min(data.duration - len, t - 0.3));
  // Do not overlap a neighbour: fit into the gap.
  const next = zooms.filter((z) => z.start >= t).sort((a, b) => a.start - b.start)[0];
  const prev = zooms.filter((z) => z.end <= t).sort((a, b) => b.end - a.end)[0];
  if (zooms.some((z) => t >= z.start && t <= z.end)) return void toast("There is already a zoom here.");
  if (prev) start = Math.max(start, prev.end);
  const end = Math.min(next ? next.start : data.duration, start + len);
  if (end - start < MIN_ZOOM_S) return void toast("No room for a zoom here.");
  // Aim at the nearest click, else where the camera looks now.
  const click = data.clicks.filter((c) => Math.abs(c[0] - t) < 2).sort((a, b) => Math.abs(a[0] - t) - Math.abs(b[0] - t))[0];
  const c = camAt(cams, t);
  const aim = click ? [click[1], click[2]] : [c[0] + c[2] / 2, c[1] + c[3] / 2];
  const z: ZoomEdit = { start, end, depth: Number(useStore.getState().settings.zoom_auto) || 1.8, x: aim[0], y: aim[1], follow: false };
  const list = [...zooms, z].sort((a, b) => a.start - b.start);
  setZooms(list);
  useEditor.setState({ selected: { kind: "zoom", i: list.indexOf(z) } });
}

export function addCutAt(t: number, len = 1) {
  const { data, cuts } = useEditor.getState();
  if (!data) return;
  const c = { start: Math.max(0, t), end: Math.min(data.duration, t + len) };
  if (c.end - c.start < 0.05) return;
  const list = [...cuts, c];
  setCuts(list);
  useEditor.setState({ selected: { kind: "cut", i: list.length - 1 } });
}

/** Leave out everything before (start) or after (end) the playhead. */
export function trimAt(side: "start" | "end") {
  const { data, cuts, time } = useEditor.getState();
  if (!data) return;
  const rest = cuts.filter((c) => (side === "start" ? c.start > 0.01 : c.end < data.duration - 0.01));
  const span = side === "start" ? { start: 0, end: time } : { start: time, end: data.duration };
  if (span.end - span.start < 0.05) return setCuts(rest);
  setCuts([...rest, span]);
}

export function deleteSelected() {
  const { selected, zooms, cuts } = useEditor.getState();
  if (!selected) return;
  if (selected.kind === "zoom") setZooms(zooms.filter((_, j) => j !== selected.i));
  else setCuts(cuts.filter((_, j) => j !== selected.i));
  useEditor.setState({ selected: null });
}

/** Back to zooms from the clicks. */
export async function resetZooms() {
  const { data } = useEditor.getState();
  if (!data) return;
  checkpoint();
  try {
    const auto = await invoke<ZoomEdit[]>("editor_auto_zooms", { path: data.path, zoom: zoomSettings() });
    useEditor.setState({ zooms: auto.map((z) => ({ ...z, end: Math.min(z.end, data.duration) })), manual: false, selected: null });
    changed(true);
  } catch (e) {
    fail(e);
  }
}

/** The zoom settings changed (zoom depth, window shape): automatic zooms follow. */
export async function settingsChanged() {
  const { data, manual } = useEditor.getState();
  if (!data) return;
  if (!manual) {
    try {
      const auto = await invoke<ZoomEdit[]>("editor_auto_zooms", { path: data.path, zoom: zoomSettings() });
      useEditor.setState({ zooms: auto.map((z) => ({ ...z, end: Math.min(z.end, data.duration) })) });
    } catch {
      /* keep the old ones */
    }
  }
  refreshCamera();
}

function restore(s: Snapshot) {
  useEditor.setState({ zooms: s.zooms, manual: s.manual, cuts: s.cuts, selected: null });
  changed(true);
}

export function undo() {
  const { past } = useEditor.getState();
  const prev = past[past.length - 1];
  if (!prev) return;
  const now = snapshot();
  useEditor.setState((s) => ({ past: s.past.slice(0, -1), future: [...s.future, now] }));
  restore(prev);
}

export function redo() {
  const { future } = useEditor.getState();
  const next = future[future.length - 1];
  if (!next) return;
  const now = snapshot();
  useEditor.setState((s) => ({ future: s.future.slice(0, -1), past: [...s.past, now] }));
  restore(next);
}

// ---- export -------------------------------------------------------------------------------

export async function exportEdited() {
  const { data } = useEditor.getState();
  if (!data) return;
  const st = useStore.getState();
  if (!st.settings.presets.length) return void toast.error("Choose at least one platform first.");
  if (!st.caps.ffmpeg) return void toast.error("FFmpeg is missing. Open System for details.");
  await flushSave();
  const edit = currentEdit();
  const spec = st.spec();
  try {
    const r = await backend.addFiles([data.path], { ...spec, reframe: edit.zooms?.length || data.has_cursor ? "auto" : spec.reframe, edit });
    r.added.forEach(st.upsertJob);
    if (r.added.length) toast.success(`Exporting ${basename(data.path)}`, { action: { label: "Show", onClick: () => useStore.setState({ exportsOpen: true }) } });
    else toast.error("It is already in the queue.");
  } catch (e) {
    fail(e);
  }
}
